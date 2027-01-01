//! Tests of operator expressions and grouping parentheses (decision 0032,
//! `docs/decisions/0032-operator-syntax.md`, §3, §8–§11, §14 and §15), parsed
//! with operator environments built from entries: how operands group, and
//! the diagnostics `E0079` (operators that need parentheses), `E0024` (an
//! operator that is not in the operator environment), `E0021` (an
//! unexpected token), `E0023` (not supported yet) and `E0025` (an expression
//! nested too deeply).
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_syntax::cst::{AstNode as _, Expr, Stmt};
use backseat_syntax::{
    Associativity, GroupId, GroupOrder, OperatorEnvironment, Parse, parse_with_environment,
};

/// The text before the body of [`body`].
const PREFIX: &str = "function main() ~> I32 { ";

/// A function `main` with the body contents `contents`.
fn body(contents: &str) -> String {
    format!("{PREFIX}{contents} }}")
}

/// The groups of [`environment`].
struct Groups {
    /// `Pipeline`, the loosest group.
    pipeline: GroupId,
    /// `Comparison`, above `Pipeline`.
    comparison: GroupId,
    /// `Additive`, above `Comparison`.
    additive: GroupId,
    /// `Multiplicative`, above `Joining`.
    multiplicative: GroupId,
}

/// The environment of the examples of decision 0032 (Examples): the groups
/// `Pipeline < Comparison < Additive < Joining < Multiplicative < Negation <
/// Power` and `Chaining` above `Additive`, with `|>`, `==`
/// (non-associative), `+` and `-`, `<>`, `*`, `**` (right), `~~` (right) and
/// the prefix operators `-` (`Negation`) and `~` (`Additive`); an unrelated
/// group `Mixing` with `%%`; a group `Shift` with `<+` (left) and `+>`
/// (right); and the operator `<|` of an error group.
fn environment() -> (OperatorEnvironment, Groups) {
    let mut environment = OperatorEnvironment::new();
    let pipeline = environment.add_group("Pipeline");
    let comparison = environment.add_group("Comparison");
    let additive = environment.add_group("Additive");
    let joining = environment.add_group("Joining");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    let power = environment.add_group("Power");
    let chaining = environment.add_group("Chaining");
    let mixing = environment.add_group("Mixing");
    let shift = environment.add_group("Shift");
    let unknown = environment.add_error_group("Unknown");
    for (higher, lower) in [
        (comparison, pipeline),
        (additive, comparison),
        (joining, additive),
        (multiplicative, joining),
        (negation, multiplicative),
        (power, negation),
        (chaining, additive),
    ] {
        environment.add_relation(higher, lower).unwrap();
    }
    environment.add_infix("|>", pipeline, Associativity::Left);
    environment.add_infix("==", comparison, Associativity::None);
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("-", additive, Associativity::Left);
    environment.add_infix("<>", joining, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_infix("**", power, Associativity::Right);
    environment.add_infix("~~", chaining, Associativity::Right);
    environment.add_infix("%%", mixing, Associativity::Left);
    environment.add_infix("<+", shift, Associativity::Left);
    environment.add_infix("+>", shift, Associativity::Right);
    environment.add_infix("<|", unknown, Associativity::Left);
    environment.add_prefix("-", negation);
    environment.add_prefix("~", additive);
    let groups = Groups {
        pipeline,
        comparison,
        additive,
        multiplicative,
    };
    (environment, groups)
}

/// Parses `text` with `environment`.
fn parsed(text: &str, environment: &OperatorEnvironment) -> Parse {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    parse_with_environment(file, text, environment).unwrap()
}

/// The grouping of `expression`: every operator application in
/// parentheses, written parentheses as `[…]`.
fn grouping(expression: &Expr) -> String {
    match expression {
        Expr::Literal(_) | Expr::NameRef(_) | Expr::Unit(_) => expression.syntax().to_string(),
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
        Expr::Paren(paren) => format!("[{}]", grouping(&paren.inner().unwrap())),
        Expr::Group(group) => format!("⟦{}⟧", grouping(&group.inner().unwrap())),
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
        Expr::Comptime(comptime) => {
            format!("comptime {}", grouping(&comptime.operand().unwrap()))
        }
        other @ (Expr::Unsafe(_) | Expr::TokenSequence(_) | Expr::Path(_) | Expr::Class(_)) => {
            panic!("unexpected expression {other:?}")
        }
    }
}

/// The grouping of the tail expression of the body `contents`, parsed with
/// `environment` without diagnostics.
fn grouping_in(contents: &str, environment: &OperatorEnvironment) -> String {
    let text = body(contents);
    let parse = parsed(&text, environment);
    assert_eq!(parse.diagnostics().as_slice(), [], "{contents:?}");
    let function = parse.source_file().functions().next().unwrap();
    grouping(&function.body().unwrap().tail_expression().unwrap())
}

/// The grouping of the body `contents` with [`environment`].
fn group(contents: &str) -> String {
    grouping_in(contents, &environment().0)
}

/// The diagnostics of the body `contents` with `environment`.
fn diagnostics_in(contents: &str, environment: &OperatorEnvironment) -> Vec<Diagnostic> {
    parsed(&body(contents), environment)
        .diagnostics()
        .as_slice()
        .to_vec()
}

/// A summary of a diagnostic of a body: code, message, the primary label's
/// offset in the body contents, its labeled text and its message.
type Summary = (String, String, usize, String, String);

/// The [`Summary`] of `diagnostic` of the body `contents`.
fn summary(contents: &str, diagnostic: &Diagnostic) -> Summary {
    let text = body(contents);
    let label = diagnostic.primary_label().unwrap();
    let range = label.span().range();
    let (start, end) = (usize::from(range.start()), usize::from(range.end()));
    (
        diagnostic
            .code()
            .map(DiagnosticCode::as_str)
            .unwrap()
            .to_owned(),
        diagnostic.message().to_owned(),
        start - PREFIX.len(),
        text.get(start..end).unwrap().to_owned(),
        label.message().unwrap_or_default().to_owned(),
    )
}

/// The only diagnostic of the body `contents` with `environment`.
fn single(contents: &str, environment: &OperatorEnvironment) -> Diagnostic {
    let diagnostics = diagnostics_in(contents, environment);
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("expected one diagnostic for {contents:?}, got {diagnostics:#?}");
    };
    diagnostic.clone()
}

/// Asserts that the body `contents` has exactly one diagnostic with `code`
/// and `message`, labeled on `label_text` at `offset` in `contents`, and
/// returns it.
fn assert_single(
    contents: &str,
    environment: &OperatorEnvironment,
    code: &str,
    message: &str,
    offset: usize,
    label_text: &str,
) -> Diagnostic {
    let diagnostic = single(contents, environment);
    let (actual_code, actual_message, actual_offset, actual_text, _) =
        summary(contents, &diagnostic);
    assert_eq!(
        (
            actual_code.as_str(),
            actual_message.as_str(),
            actual_offset,
            actual_text.as_str()
        ),
        (code, message, offset, label_text),
        "{contents:?}"
    );
    diagnostic
}

#[test]
fn rows_of_the_precedence_table() {
    // Decision 0032, Examples, "Precedence, associativity and fixity".
    assert_eq!(group("2 + 3 * 4 - -1 - 5"), "(((2 + (3 * 4)) - (-1)) - 5)");
    assert_eq!(group("-a * b"), "((-a) * b)");
    assert_eq!(group("-x ** 2"), "(-(x ** 2))");
    assert_eq!(group("2 ** -1"), "(2 ** (-1))");
    assert_eq!(
        group("fields() <> sum() * (1 + 1) + -10 |> double"),
        "(((fields() <> (sum() * [(1 + 1)])) + (-10)) |> double)"
    );
    assert_eq!(group("1 ~~ 2 ~~ 3"), "(1 ~~ (2 ~~ 3))");
    assert_eq!(group("(1 + 2) %% 3"), "([(1 + 2)] %% 3)");
    assert_eq!(group("1 + (2 %% 3)"), "(1 + [(2 %% 3)])");
    assert_eq!(group("a %% -b"), "(a %% (-b))");
    assert_eq!(group("comptime a + b"), "comptime (a + b)");
    assert_eq!(group("(comptime f)(x)"), "[comptime f](x)");
    let (environment, _) = environment();
    for (contents, offset, operator) in [
        ("a == b == c", 7, "=="),
        ("1 + 2 %% 3", 6, "%%"),
        ("-a %% b", 3, "%%"),
    ] {
        assert_single(
            contents,
            &environment,
            "E0079",
            &format!(
                "the operators `{}` and `{operator}` cannot be combined without parentheses",
                if contents.starts_with('-') {
                    "-"
                } else if operator == "==" {
                    "=="
                } else {
                    "+"
                }
            ),
            offset,
            operator,
        );
    }
    for contents in ["x * comptime y", "-comptime f()"] {
        let diagnostic = single(contents, &environment);
        assert_eq!(
            summary(contents, &diagnostic).1,
            "expected an expression, found `comptime`"
        );
    }
}

#[test]
fn operators_that_never_meet_need_no_relation() {
    // Decision 0032, §14: `%%` above `Additive` and unrelated to `*`.
    let (mut environment, groups) = environment();
    let mixing = environment.add_group("Mixing2");
    environment.add_relation(mixing, groups.additive).unwrap();
    environment.add_infix("%%", mixing, Associativity::Left);
    assert_eq!(
        grouping_in("a %% b + c * d", &environment),
        "((a %% b) + (c * d))"
    );
    // `*` and `%%` meet here.
    let diagnostic = single("a * b %% c", &environment);
    assert_eq!(summary("a * b %% c", &diagnostic).0, "E0079");
}

#[test]
fn associativity() {
    // Decision 0032, §8.
    assert_eq!(group("a - b - c"), "((a - b) - c)");
    assert_eq!(group("a ** b ** c"), "(a ** (b ** c))");
    assert_eq!(group("a <+ b <+ c"), "((a <+ b) <+ c)");
    assert_eq!(group("a +> b +> c"), "(a +> (b +> c))");
    assert_eq!(group("(a == b) == c"), "([(a == b)] == c)");
    assert_eq!(group("a == (b == c)"), "(a == [(b == c)])");
    assert_eq!(group("a == b + c"), "(a == (b + c))");
    assert_eq!(group("a + b == c |> d"), "(((a + b) == c) |> d)");
}

#[test]
fn prefix_operators() {
    // Decision 0032, §9.
    assert_eq!(group("-a * b"), "((-a) * b)");
    assert_eq!(group("-a + b"), "((-a) + b)");
    assert_eq!(group("a * -b ** 2"), "(a * (-(b ** 2)))");
    assert_eq!(group("a <> -b"), "(a <> (-b))");
    assert_eq!(group("a * ~b * c"), "(a * (~(b * c)))");
    assert_eq!(group("- -x"), "(-(-x))");
    assert_eq!(group("- ~x"), "(-(~x))");
    assert_eq!(group("-(a + b)"), "(-[(a + b)])");
    assert_eq!(group("f(-x, -y * 2)"), "f((-x), ((-y) * 2))");
}

#[test]
fn parentheses_and_suffixes() {
    // Decision 0032, §11.
    assert_eq!(group("(42)"), "[42]");
    assert_eq!(group("(f)(x)"), "[f](x)");
    assert_eq!(group("((f))(x)"), "[[f]](x)");
    assert_eq!(group("(f(x))(y)"), "[f(x)](y)");
    assert_eq!(group("(a + b) * c"), "([(a + b)] * c)");
    assert_eq!(group("f(x) + g(y)()"), "(f(x) + g(y)())");
    assert_eq!(group("(unit)"), "[unit]");
}

#[test]
fn operators_that_need_parentheses() {
    // Decision 0032, §21: `E0079` for each reason, with labels, note and help.
    let (environment, _) = environment();
    let cases = [
        (
            "a + b %% c",
            "+",
            "%%",
            2,
            6,
            "`+` is in group `Additive` and `%%` in group `Mixing`, which have no declared relation",
        ),
        ("a == b == c", "==", "==", 2, 7, "`==` is non-associative"),
        (
            "a <+ b +> c",
            "<+",
            "+>",
            2,
            7,
            "both are in group `Shift`, and `<+` is left-associative while `+>` is right-associative",
        ),
        (
            "-a %% b",
            "-",
            "%%",
            0,
            3,
            "`-` is in group `Negation` and `%%` in group `Mixing`, which have no declared relation",
        ),
        (
            "~a + b",
            "~",
            "+",
            0,
            3,
            "`~` and `+` are in the same group `Additive`; a prefix operator has no associativity",
        ),
    ];
    for (contents, earlier, later, earlier_offset, later_offset, note) in cases {
        let diagnostic = assert_single(
            contents,
            &environment,
            "E0079",
            &format!(
                "the operators `{earlier}` and `{later}` cannot be combined without parentheses"
            ),
            later_offset,
            later,
        );
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some(format!("cannot follow `{earlier}` without parentheses").as_str()),
            "{contents:?}"
        );
        let [secondary] = diagnostic.secondary_labels() else {
            panic!("expected one secondary label for {contents:?}");
        };
        assert_eq!(secondary.message(), "the earlier operator");
        assert_eq!(
            usize::from(secondary.span().range().start()) - PREFIX.len(),
            earlier_offset,
            "{contents:?}"
        );
        assert_eq!(diagnostic.notes(), [note], "{contents:?}");
        assert_eq!(
            diagnostic.help(),
            ["add parentheses around the operation that comes first"]
        );
    }
    // The rest of the body is skipped.
    let diagnostics = diagnostics_in("a + b %% c 1 2; x *", &environment);
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn a_non_associative_operator_in_a_group_with_others() {
    // A non-associative and a left-associative operator of one group.
    let mut mixed = OperatorEnvironment::new();
    let comparison = mixed.add_group("Comparison");
    mixed.add_infix("<", comparison, Associativity::None);
    mixed.add_infix("<=", comparison, Associativity::Left);
    for (contents, earlier, later, offset, note) in [
        (
            "a < b <= c",
            "<",
            "<=",
            6,
            "both are in group `Comparison`, and `<` is non-associative",
        ),
        (
            "a <= b < c",
            "<=",
            "<",
            7,
            "both are in group `Comparison`, and `<` is non-associative",
        ),
    ] {
        let diagnostic = assert_single(
            contents,
            &mixed,
            "E0079",
            &format!(
                "the operators `{earlier}` and `{later}` cannot be combined without parentheses"
            ),
            offset,
            later,
        );
        assert_eq!(diagnostic.notes(), [note], "{contents:?}");
    }
}

#[test]
fn operators_of_an_error_group_stop_silently() {
    // Decision 0032, §7: the unknown group was reported where it was
    // declared; where its relation is needed, the body stops silently.
    let (environment, _) = environment();
    assert_eq!(diagnostics_in("a <| b + c 1 2", &environment), []);
    assert_eq!(diagnostics_in("a + b <| c", &environment), []);
    assert_eq!(group("a <| b"), "(a <| b)");
    // A prefix operator needs the relation as well; the rest is skipped.
    assert_eq!(group("f(a <| b, -c <| d)"), "f((a <| b), (-c))");
}

/// An environment with the infix operator `*` and the prefix operators `-`
/// and `--`, and the infix operator `~` of another group.
fn splitting() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    environment.add_relation(negation, multiplicative).unwrap();
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_infix("~", multiplicative, Associativity::Left);
    environment.add_prefix("-", negation);
    environment.add_prefix("--", negation);
    environment
}

#[test]
fn runs_that_are_no_active_operator() {
    // Decision 0032, §3 and §21: `E0024`, labeled "not an active operator
    // here".
    let environment = splitting();
    let unknown = "not an active operator here";
    let cases = [
        // Wrong fixity.
        ("1 * * 2", "`*` is not a prefix operator", 4, "*", None),
        ("* 2", "`*` is not a prefix operator", 0, "*", None),
        ("~x", "`~` is not a prefix operator", 0, "~", None),
        ("x -- y", "`--` is not an infix operator", 2, "--", None),
        // A run that splits, the first split from the left.
        (
            "x*-1",
            "unknown operator `*-`",
            1,
            "*-",
            Some("add a space between the operators: `* -`"),
        ),
        (
            "x*--y",
            "unknown operator `*--`",
            1,
            "*--",
            Some("add a space between the operators: `* - -`"),
        ),
        (
            "---x",
            "unknown operator `---`",
            0,
            "---",
            Some("add a space between the operators: `- - -`"),
        ),
        // Unknown.
        ("a <> b", "unknown operator `<>`", 2, "<>", None),
        ("<>a", "unknown operator `<>`", 0, "<>", None),
        ("x -- -y", "`--` is not an infix operator", 2, "--", None),
    ];
    for (contents, message, offset, run, help) in cases {
        let diagnostic = assert_single(contents, &environment, "E0024", message, offset, run);
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some(if message.starts_with("unknown") {
                unknown
            } else if message.contains("prefix") {
                "not a prefix operator here"
            } else {
                "not an infix operator here"
            }),
            "{contents:?}"
        );
        assert_eq!(diagnostic.help(), help.as_slice(), "{contents:?}");
    }
    let diagnostic = assert_single(
        "x*- 1",
        &splitting(),
        "E0024",
        "unknown operator `*-`",
        1,
        "*-",
    );
    assert_eq!(
        diagnostic.help(),
        ["add a space between the operators: `* -`"]
    );
    // `--x` with `--` active is valid, and with only `-` it splits.
    assert_eq!(grouping_in("--x", &splitting()), "(--x)");
    let mut minus = OperatorEnvironment::new();
    let negation = minus.add_group("Negation");
    minus.add_prefix("-", negation);
    let diagnostic = assert_single("--x", &minus, "E0024", "unknown operator `--`", 0, "--");
    assert_eq!(
        diagnostic.help(),
        ["add a space between the operators: `- -`"]
    );
}

#[test]
fn wrong_fixity_with_a_split() {
    // `-*` is an infix operator only; at an operand's start it is the
    // wrong fixity, and it splits into the prefix operators `-` and `*`.
    let mut environment = OperatorEnvironment::new();
    let group = environment.add_group("Group");
    environment.add_infix("-*", group, Associativity::Left);
    environment.add_prefix("-", group);
    environment.add_prefix("*", group);
    let diagnostic = assert_single(
        "-*x",
        &environment,
        "E0024",
        "`-*` is not a prefix operator",
        0,
        "-*",
    );
    assert_eq!(
        diagnostic.help(),
        ["add a space between the operators: `- *`"]
    );
}

#[test]
fn with_the_empty_environment_every_run_is_unknown() {
    let empty = OperatorEnvironment::new();
    for (contents, run, offset) in [("1 + 2", "+", 2), ("-x", "-", 0), ("x*-1", "*-", 1)] {
        let diagnostic = assert_single(
            contents,
            &empty,
            "E0024",
            &format!("unknown operator `{run}`"),
            offset,
            run,
        );
        assert_eq!(diagnostic.help(), Vec::<String>::new(), "{contents:?}");
    }
}

#[test]
fn unexpected_tokens_in_operator_expressions() {
    // Decision 0032, §3, §10, §11 and §14: `E0021`.
    let (environment, _) = environment();
    let comptime_help = "put the `comptime` expression in parentheses: `(comptime …)`";
    for (contents, offset) in [
        ("x * comptime y", 4),
        ("-comptime f()", 1),
        ("f(1 + comptime 2)", 6),
    ] {
        let diagnostic = assert_single(
            contents,
            &environment,
            "E0021",
            "expected an expression, found `comptime`",
            offset,
            "comptime",
        );
        assert_eq!(diagnostic.help(), [comptime_help], "{contents:?}");
    }
    let diagnostic = assert_single(
        "()",
        &environment,
        "E0021",
        "expected an expression, found `)`",
        1,
        ")",
    );
    assert_eq!(diagnostic.help(), ["the unit value is `unit`"]);
    assert_single(
        "(1 + 2",
        &environment,
        "E0021",
        "expected `)`, found `}`",
        7,
        "}",
    );
    assert_single(
        "(1 2)",
        &environment,
        "E0021",
        "expected `)`, found `2`",
        3,
        "2",
    );
    let diagnostic = assert_single(
        "(Point)::seen()",
        &environment,
        "E0021",
        "unexpected `::`",
        7,
        "::",
    );
    assert_eq!(
        diagnostic.help(),
        ["the left side of `::` is a type name or a call that returns a type"]
    );
    // A missing right operand.
    let missing = "expected an expression, found `}`";
    assert_single("1 +", &environment, "E0021", missing, 4, "}");
    assert_single("-", &environment, "E0021", missing, 2, "}");
    assert_single(
        "f(1 +, 2)",
        &environment,
        "E0021",
        "expected an expression, found `,`",
        5,
        ",",
    );
    assert_single(
        "f(1 +)",
        &environment,
        "E0021",
        "expected an expression, found `)`",
        5,
        ")",
    );
    assert_single(
        "(1 +)",
        &environment,
        "E0021",
        "expected an expression, found `)`",
        4,
        ")",
    );
    // Reserved characters and the runs `=`, `:` and `=>`.
    for (contents, offset, token, message) in [
        ("a = b", 2, "=", "expected `;` or `}`, found `=`"),
        ("a : b", 2, ":", "expected `;` or `}`, found `:`"),
        ("a => b", 2, "=>", "expected `;` or `}`, found `=>`"),
        ("a ! b", 2, "!", "expected `;` or `}`, found `!`"),
        ("!a", 0, "!", "expected an expression or `}`, found `!`"),
        ("1 + !a", 4, "!", "expected an expression, found `!`"),
        ("1 + =", 4, "=", "expected an expression, found `=`"),
        ("a ? b", 2, "?", "expected `;` or `}`, found `?`"),
        ("a . b", 2, ".", "expected `;` or `}`, found `.`"),
    ] {
        assert_single(contents, &environment, "E0021", message, offset, token);
    }
}

#[test]
fn tuples_are_not_supported_yet() {
    let (environment, _) = environment();
    let diagnostic = assert_single(
        "(a, b, c)",
        &environment,
        "E0023",
        "tuples are not supported yet",
        2,
        ",",
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
}

#[test]
fn arguments_in_type_positions_are_expressions() {
    // Decision 0032, §15.
    let (environment, _) = environment();
    let text = "class C { x: Array(I32, 2 * 5); }\nfunction f(y: Array(I32, -1 + 2)) ~> Array(I32, (3)) { 0 }";
    assert_eq!(parsed(text, &environment).diagnostics().as_slice(), []);
    let text = "class C { x: Array(I32, 2 * 5); }";
    let messages: Vec<_> = parsed(text, &OperatorEnvironment::new())
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(messages, ["unknown operator `*`"]);
    // At the top of a type position, operators and parentheses are `E0023`
    // whatever the environment.
    for text in [
        "function f() ~> I32 + 1 { 0 }",
        "class C { x: -I32; }",
        "class C { x: (I32); }",
    ] {
        let parse = parsed(text, &environment);
        let [diagnostic] = parse.diagnostics().as_slice() else {
            panic!("expected one diagnostic for {text:?}");
        };
        assert_eq!(
            diagnostic.code().map(DiagnosticCode::as_str),
            Some("E0023"),
            "{text:?}"
        );
    }
}

/// The help of `E0025` (an expression nested too deeply).
const DEPTH_HELP: &str = "the syntax tree of an expression can be at most 256 levels deep; each call, each operator, each pair of parentheses and each `comptime` adds a level, and each argument list another";

#[test]
fn nesting_limit_through_parentheses_and_operators() {
    // Decision 0032, §14: each pair of parentheses and each operator adds a
    // level.
    let (environment, _) = environment();
    let parens = |depth: usize| format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
    assert_eq!(diagnostics_in(&parens(255), &environment), []);
    let diagnostic = assert_single(
        &parens(256),
        &environment,
        "E0025",
        "expression is nested too deeply",
        255,
        "(",
    );
    assert_eq!(diagnostic.help(), [DEPTH_HELP]);
    // A left-associative chain grows by one level per operator.
    let chain = |length: usize| format!("x{}", " + x".repeat(length));
    assert_eq!(diagnostics_in(&chain(255), &environment), []);
    let diagnostic = assert_single(
        &chain(256),
        &environment,
        "E0025",
        "expression is nested too deeply",
        1 + 4 * 255 + 1,
        "+",
    );
    assert_eq!(diagnostic.help(), [DEPTH_HELP]);
    // Prefix operators too.
    let prefixes = |depth: usize| format!("{}x", "- ".repeat(depth));
    assert_eq!(diagnostics_in(&prefixes(255), &environment), []);
    assert_single(
        &prefixes(256),
        &environment,
        "E0025",
        "expression is nested too deeply",
        2 * 255,
        "-",
    );
}

#[test]
fn only_the_first_problem_of_a_body_is_reported() {
    let (environment, _) = environment();
    for contents in [
        "a <> * b; ()",
        "x * comptime y; a == b == c",
        "(1, 2); a + b %% c",
        "1 +; -comptime x",
    ] {
        assert_eq!(
            diagnostics_in(contents, &environment).len(),
            1,
            "{contents:?}"
        );
    }
    // Each body reports its own first problem.
    let text = format!(
        "{}\nfunction b() ~> I32 {{ a == b == c }}",
        body("x * comptime y")
    );
    assert_eq!(parsed(&text, &environment).diagnostics().len(), 2);
}

#[test]
fn statements_and_arguments_with_operators() {
    let (environment, groups) = environment();
    let text = body("comptime let x = 1 + 2 * 3; f(x - 1, -x); x |> g");
    let parse = parsed(&text, &environment);
    assert_eq!(parse.diagnostics().as_slice(), []);
    let function = parse.source_file().functions().next().unwrap();
    let block = function.body().unwrap();
    let statements: Vec<_> = block
        .statements()
        .map(|statement| match statement {
            Stmt::ComptimeLet(binding) => grouping(&binding.initializer().unwrap()),
            Stmt::Expr(statement) => grouping(&statement.expression().unwrap()),
        })
        .collect();
    assert_eq!(statements, ["(1 + (2 * 3))", "f((x - 1), (-x))"]);
    assert_eq!(grouping(&block.tail_expression().unwrap()), "(x |> g)");
    // The groups compare as declared.
    assert_eq!(
        environment.compare(groups.multiplicative, groups.pipeline),
        GroupOrder::Greater
    );
    assert_eq!(
        environment.compare(groups.comparison, groups.additive),
        GroupOrder::Less
    );
}
