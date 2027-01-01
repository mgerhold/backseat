//! Invisible operand groups and the expression fragment of decision 0034 (§3, §4): a group is
//! a primary that acts like parentheses, calls and paths may follow it, a name or type position
//! takes a group of one name or path, the output of a transformer is parsed as one expression,
//! and every fragment of generated code is parsed with a given operator set.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{FileId, SourceMap, Span, TextRange};
use backseat_syntax::cst::{AstNode as _, Expr};
use backseat_syntax::{
    Associativity, Fragment, OperatorEnvironment, Parse, SyntaxKind, TokenOrigin, lex,
    parse_members, parse_tokens, parse_with_origins,
};

/// The marker that opens a group in the texts of these tests.
const OPEN: char = '⟦';
/// The marker that closes a group in the texts of these tests.
const CLOSE: char = '⟧';

/// An environment with the infix operators `+` (additive) and `*` (multiplicative, binding
/// tighter) and the prefix operator `-`.
fn environment() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    environment.add_relation(multiplicative, additive).unwrap();
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_prefix("-", multiplicative);
    environment
}

/// Parsed tokens: the source map with the text, and the parse.
struct Parsed {
    /// The source map that holds the text, with the markers replaced by spaces.
    sources: SourceMap,
    /// The parse.
    parse: Parse,
}

/// The tokens of `text`, in which `⟦` and `⟧` stand for the delimiters of an operand group of
/// `<>`: every other token is written in the file at its place, with the whole text as its
/// literal.
fn tokens(sources: &mut SourceMap, text: &str) -> (FileId, Vec<(SyntaxKind, String, TokenOrigin)>) {
    let blank: String = text
        .chars()
        .map(|character| {
            if character == OPEN || character == CLOSE {
                " ".repeat(character.len_utf8())
            } else {
                character.to_string()
            }
        })
        .collect();
    let file = sources.add("generated.bs", blank.clone()).unwrap();
    let whole = Span::new(file, TextRange::up_to(blank.len().try_into().unwrap()));
    let lexed = lex(file, &blank).unwrap();
    let mut markers: Vec<(usize, char)> = text
        .char_indices()
        .filter(|(_, character)| *character == OPEN || *character == CLOSE)
        .collect();
    markers.reverse();
    let mut result = Vec::new();
    for &token in lexed.tokens() {
        let start = usize::from(token.range().start());
        while markers.last().is_some_and(|(at, _)| *at <= start) {
            let (_, marker) = markers.pop().unwrap();
            result.push(group_token(marker));
        }
        result.push((
            token.kind(),
            lexed.token_text(token).to_owned(),
            TokenOrigin::written(Span::new(file, token.range()), whole),
        ));
    }
    while let Some((_, marker)) = markers.pop() {
        result.push(group_token(marker));
    }
    (file, result)
}

/// The delimiter token of a group for the marker `marker`.
fn group_token(marker: char) -> (SyntaxKind, String, TokenOrigin) {
    if marker == OPEN {
        (
            SyntaxKind::GroupOpen,
            "<>".to_owned(),
            TokenOrigin::without_span(),
        )
    } else {
        (
            SyntaxKind::GroupClose,
            String::new(),
            TokenOrigin::without_span(),
        )
    }
}

/// Parses `text` (see [`tokens`]) as `fragment` with `environment`.
fn parse(text: &str, fragment: Fragment, environment: &OperatorEnvironment) -> Parsed {
    let mut sources = SourceMap::new();
    let (file, tokens) = tokens(&mut sources, text);
    let parse = parse_with_origins(
        file,
        tokens
            .iter()
            .map(|(kind, text, origin)| (*kind, text.as_str(), *origin)),
        None,
        fragment,
        environment,
    )
    .unwrap();
    Parsed { sources, parse }
}

/// The grouping of `expression`: operator applications in parentheses, groups as `⟦…⟧`.
fn grouping(expression: &Expr) -> String {
    match expression {
        Expr::Infix(infix) => format!(
            "({} {} {})",
            grouping(&infix.lhs().unwrap()),
            infix.operator().unwrap().text(),
            grouping(&infix.rhs().unwrap())
        ),
        Expr::Prefix(prefix) => format!(
            "({}{})",
            prefix.operator().unwrap().text(),
            grouping(&prefix.operand().unwrap())
        ),
        Expr::Group(group) => format!("⟦{}⟧", grouping(&group.inner().unwrap())),
        Expr::Paren(paren) => format!("[{}]", grouping(&paren.inner().unwrap())),
        Expr::Call(call) => {
            let arguments: Vec<_> = call
                .argument_list()
                .unwrap()
                .arguments()
                .map(|argument| grouping(&argument))
                .collect();
            format!(
                "{}({})",
                grouping(&call.callee().unwrap()),
                arguments.join(", ")
            )
        }
        Expr::Path(path) => format!(
            "{}::{}",
            grouping(&path.left().unwrap()),
            path.name().unwrap().text()
        ),
        Expr::Comptime(comptime) => {
            format!("comptime {}", grouping(&comptime.operand().unwrap()))
        }
        Expr::Literal(_)
        | Expr::NameRef(_)
        | Expr::Unsafe(_)
        | Expr::Unit(_)
        | Expr::TokenSequence(_)
        | Expr::Class(_) => other_text(expression),
    }
}

/// The non-trivia tokens of `expression`, separated by spaces.
fn other_text(expression: &Expr) -> String {
    expression
        .syntax()
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .filter(|token| !token.kind().is_trivia())
        .map(|token| token.text().to_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The diagnostics of `parsed`: code, message, labeled text, notes.
fn diagnostics(parsed: &Parsed) -> String {
    let mut output = String::new();
    for diagnostic in parsed.parse.diagnostics() {
        let label = diagnostic.primary_label().unwrap().span();
        writeln!(
            output,
            "[{}] {} @ {:?}",
            diagnostic.code().unwrap().as_str(),
            diagnostic.message(),
            parsed.sources.resolve(label).unwrap_or("?")
        )
        .unwrap();
        for note in diagnostic.notes() {
            writeln!(output, "  note: {note}").unwrap();
        }
    }
    output
}

/// The grouping of the expansion of `text` and its diagnostics.
fn expansion(text: &str) -> String {
    let parsed = parse(text, Fragment::Expression, &environment());
    let expression = parsed
        .parse
        .expansion()
        .map_or_else(|| "<none>".to_owned(), |expression| grouping(&expression));
    format!("{expression}\n{}", diagnostics(&parsed))
}

#[test]
fn a_group_acts_like_parentheses_for_precedence() {
    assert_eq!(expansion("⟦a + b⟧ * 2"), "(⟦(a + b)⟧ * 2)\n");
    assert_eq!(expansion("2 * ⟦a + b⟧"), "(2 * ⟦(a + b)⟧)\n");
    assert_eq!(expansion("-⟦a + b⟧"), "(-⟦(a + b)⟧)\n");
    assert_eq!(expansion("⟦⟦a⟧ + ⟦b⟧⟧"), "⟦(⟦a⟧ + ⟦b⟧)⟧\n");
}

#[test]
fn calls_and_paths_may_follow_a_group() {
    assert_eq!(expansion("⟦f⟧(x)"), "⟦f⟧(x)\n");
    assert_eq!(expansion("⟦Point⟧::make(1, 2)"), "⟦Point⟧::make(1, 2)\n");
    assert_eq!(
        expansion("⟦shapes::Point⟧::make()"),
        "⟦shapes::Point⟧::make()\n"
    );
    // Decision 0034, §15, point 1: a call on the left of `::`.
    assert_eq!(expansion("⟦Make()⟧::size()"), "⟦Make()⟧::size()\n");
    // After `::`, a group of one name stands for the name.
    assert_eq!(expansion("Point::⟦make⟧(1)"), "Point::make(1)\n");
}

#[test]
fn a_group_that_is_no_name_where_one_is_expected_is_reported_with_the_operand_note() {
    let output = expansion("⟦a + b⟧::size()");
    assert!(
        output.contains("[E0021] expected a name or a path, found `a + b` @ \"a\""),
        "{output}"
    );
    assert!(
        output.contains("note: these tokens come from an operand of `<>`"),
        "{output}"
    );
}

#[test]
fn a_group_in_a_type_position_stands_for_its_name_or_path() {
    let parsed = parse(
        "function f(x: ⟦I32⟧, y: ⟦core::I32⟧) ~> ⟦I32⟧ { x }",
        Fragment::Declarations,
        &environment(),
    );
    assert_eq!(diagnostics(&parsed), "");
    let parsed = parse(
        "function f(x: ⟦1 + 2⟧) ~> I32 { x }",
        Fragment::Declarations,
        &environment(),
    );
    let output = diagnostics(&parsed);
    assert!(
        output.contains("[E0021] expected a type, found `1 + 2` @ \"1\""),
        "{output}"
    );
    assert!(
        output.contains("note: these tokens come from an operand of `<>`"),
        "{output}"
    );
}

#[test]
fn the_expression_fragment_is_one_expression() {
    assert_eq!(
        expansion(""),
        "<none>\n[E0021] expected an expression, found the end of the expansion @ \"\"\n"
    );
    let output = expansion("a b");
    assert!(
        output.contains("[E0021] expected the end of the expansion, found `b` @ \"b\""),
        "{output}"
    );
    // `comptime` may begin it, as inside parentheses.
    assert_eq!(expansion("comptime f(1)"), "comptime f(1)\n");
    // A grammar word is an ordinary token there.
    let output = expansion("a operator");
    assert!(
        output.contains("expected the end of the expansion, found `operator`"),
        "{output}"
    );
}

#[test]
fn contents_of_a_group_that_are_no_expression_are_an_internal_error() {
    let output = expansion("⟦a b⟧ + 1");
    assert!(output.contains("[E0034]"), "{output}");
}

#[test]
fn a_group_counts_as_one_level_and_its_contents_start_a_fresh_count() {
    // The output of the outermost use of a long chain: the remaining chain inside a call and a
    // group (decision 0034, §15, point 2).
    let chain = vec!["1"; 255].join(" + ");
    let output = expansion(&format!("add(⟦{chain}⟧, ⟦1⟧)"));
    assert!(!output.contains("E0025"), "{output}");
    // Without the group, the same chain inside a call is too deep.
    let output = expansion(&format!("add({chain}, 1)"));
    assert!(output.contains("E0025"), "{output}");
}

#[test]
fn every_fragment_is_parsed_with_the_given_operator_set() {
    let text = "function f() ~> I32 { 1 + 2 * 3 }";
    let with = parse(text, Fragment::Declarations, &environment());
    assert_eq!(diagnostics(&with), "");
    let without = parse(text, Fragment::Declarations, &OperatorEnvironment::new());
    assert!(diagnostics(&without).contains("E0024"));
    let members = parse(text, Fragment::Members, &environment());
    assert_eq!(diagnostics(&members), "");
    let members = parse(text, Fragment::Members, &OperatorEnvironment::new());
    assert!(diagnostics(&members).contains("E0024"));
    let expression = parse("1 + 2", Fragment::Expression, &OperatorEnvironment::new());
    assert!(
        diagnostics(&expression).contains("E0024"),
        "{}",
        diagnostics(&expression)
    );

    // The contiguous entry points as well.
    let mut sources = SourceMap::new();
    let file = sources.add("tokens.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let tokens = || {
        lexed
            .tokens()
            .iter()
            .map(|token| (token.kind(), lexed.token_text(*token)))
    };
    let parse = parse_tokens(file, 0.into(), tokens(), &environment()).unwrap();
    assert!(parse.diagnostics().is_empty());
    let parse = parse_tokens(file, 0.into(), tokens(), &OperatorEnvironment::new()).unwrap();
    assert!(!parse.diagnostics().is_empty());
    let parse = parse_members(file, 0.into(), tokens(), &environment()).unwrap();
    assert!(parse.diagnostics().is_empty());
}
