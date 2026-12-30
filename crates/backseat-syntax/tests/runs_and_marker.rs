//! Tokenization into maximal runs and the hygiene marker `#` (decision 0032,
//! §1 and §2; decision 0035, §1 and §13): the tokens of runs, of runs next
//! to fixed tokens and comments and of the reserved characters; the
//! diagnostics of longer runs where the built-in syntax matches `=`, `:` or
//! the glob `*` by their text; the marked paths of token-sequence literals
//! (decision 0035, §2); and the diagnostics of `#` outside literals and of
//! `#` without a name inside them. Each diagnostic test checks the code, the
//! message, the primary label and its text, and the help.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::SourceMap;
use backseat_diagnostics::Diagnostic;
use backseat_syntax::{SyntaxKind, lex, parse};

/// The tokens of `text` other than whitespace, each with its kind and text,
/// after checking that lexing reports no diagnostics.
fn tokens(text: &str) -> Vec<(SyntaxKind, String)> {
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    assert!(lexed.diagnostics().is_empty(), "{text:?}");
    lexed
        .tokens()
        .iter()
        .filter(|token| token.kind() != SyntaxKind::Whitespace)
        .map(|&token| (token.kind(), lexed.token_text(token).to_owned()))
        .collect()
}

/// The expected tokens `expected`, each with its kind and text.
fn expect(expected: &[(SyntaxKind, &str)]) -> Vec<(SyntaxKind, String)> {
    expected
        .iter()
        .map(|&(kind, text)| (kind, text.to_owned()))
        .collect()
}

/// A diagnostic reduced to the parts the tests check: its code, message,
/// primary label range, the text under the label, the label text and the
/// help texts.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    /// The code.
    code: String,
    /// The message.
    message: String,
    /// The byte range of the primary label.
    range: (u32, u32),
    /// The text under the primary label.
    labeled: String,
    /// The text of the primary label.
    label: String,
    /// The help texts.
    help: Vec<String>,
}

/// Reduces `diagnostic` of `text` to a [`Reported`].
fn reported(text: &str, diagnostic: &Diagnostic) -> Reported {
    let label = diagnostic.primary_label().unwrap();
    let range = label.span().range();
    let (start, end) = (u32::from(range.start()), u32::from(range.end()));
    Reported {
        code: diagnostic.code().unwrap().as_str().to_owned(),
        message: diagnostic.message().to_owned(),
        range: (start, end),
        labeled: text.get(start as usize..end as usize).unwrap().to_owned(),
        label: label.message().unwrap_or_default().to_owned(),
        help: diagnostic.help().iter().map(ToString::to_string).collect(),
    }
}

/// Parses `text` with both stages and returns its single diagnostic.
fn single(text: &str) -> Reported {
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    let [diagnostic] = parse.diagnostics().as_slice() else {
        panic!(
            "expected one diagnostic for {text:?}, got {:#?}",
            parse.diagnostics()
        );
    };
    reported(text, diagnostic)
}

/// The expected [`Reported`] of `text`: `code` and `message`, labeled with
/// `label` on the first occurrence of `labeled` at or after `from` in
/// `text`, with the help texts `help`.
fn expected(
    text: &str,
    (code, message): (&str, &str),
    (labeled, from, label): (&str, &str, &str),
    help: &[&str],
) -> Reported {
    let from = text.find(from).unwrap();
    let start = from + text.get(from..).unwrap().find(labeled).unwrap();
    Reported {
        code: code.to_owned(),
        message: message.to_owned(),
        range: (
            u32::try_from(start).unwrap(),
            u32::try_from(start + labeled.len()).unwrap(),
        ),
        labeled: labeled.to_owned(),
        label: label.to_owned(),
        help: help.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn the_tokenization_table_of_decision_0032() {
    use SyntaxKind::{Arrow, ColonColon, Ident, IntLiteral, LineComment, Punct};
    for (text, expected) in [
        ("a+=b", &[(Ident, "a"), (Punct, "+="), (Ident, "b")][..]),
        ("x*-1", &[(Ident, "x"), (Punct, "*-"), (IntLiteral, "1")]),
        (
            "x * -1",
            &[(Ident, "x"), (Punct, "*"), (Punct, "-"), (IntLiteral, "1")],
        ),
        ("~~>", &[(Punct, "~"), (Arrow, "~>")]),
        (
            "a::-b",
            &[(Ident, "a"), (ColonColon, "::"), (Punct, "-"), (Ident, "b")],
        ),
        ("+//c", &[(Punct, "+"), (LineComment, "//c")]),
        (
            "a!=b",
            &[(Ident, "a"), (Punct, "!"), (Punct, "="), (Ident, "b")],
        ),
        (
            "x..y",
            &[(Ident, "x"), (Punct, "."), (Punct, "."), (Ident, "y")],
        ),
    ] {
        assert_eq!(tokens(text), expect(expected), "{text:?}");
    }
}

#[test]
fn runs_end_where_a_fixed_token_begins() {
    use SyntaxKind::{Arrow, BlockComment, ColonColon, Ident, Punct};
    for (text, expected) in [
        (":::", &[(ColonColon, "::"), (Punct, ":")][..]),
        ("+/* c */", &[(Punct, "+"), (BlockComment, "/* c */")]),
        ("-~>", &[(Punct, "-"), (Arrow, "~>")]),
        ("<::", &[(Punct, "<"), (ColonColon, "::")]),
        (
            "a+::b",
            &[(Ident, "a"), (Punct, "+"), (ColonColon, "::"), (Ident, "b")],
        ),
        // A `:` that starts no `::` joins the run.
        (":-", &[(Punct, ":-")]),
        ("-:", &[(Punct, "-:")]),
    ] {
        assert_eq!(tokens(text), expect(expected), "{text:?}");
    }
}

#[test]
fn runs_without_a_fixed_token_are_one_token() {
    for text in ["->", "=>", "*/", "<>", "|>", "==", "+-*/%<>=&|^~:"] {
        assert_eq!(
            tokens(text),
            expect(&[(SyntaxKind::Punct, text)]),
            "{text:?}"
        );
    }
    // Trivia ends a run.
    assert_eq!(
        tokens("+ ="),
        expect(&[(SyntaxKind::Punct, "+"), (SyntaxKind::Punct, "=")])
    );
}

#[test]
fn reserved_characters_are_never_combined() {
    use SyntaxKind::Punct;
    for reserved in ["!", "?", ".", "@", "#", "$", "\\", "'", "\"", "`", "[", "]"] {
        // Next to run characters.
        let text = format!("+{reserved}-");
        assert_eq!(
            tokens(&text),
            expect(&[(Punct, "+"), (Punct, reserved), (Punct, "-")]),
            "{text:?}"
        );
        // Next to itself.
        let text = format!("{reserved}{reserved}");
        assert_eq!(
            tokens(&text),
            expect(&[(Punct, reserved), (Punct, reserved)]),
            "{text:?}"
        );
    }
    // The delimiters keep their own kinds and end a run.
    assert_eq!(
        tokens("+(-)*{/};%,"),
        expect(&[
            (Punct, "+"),
            (SyntaxKind::LParen, "("),
            (Punct, "-"),
            (SyntaxKind::RParen, ")"),
            (Punct, "*"),
            (SyntaxKind::LBrace, "{"),
            (Punct, "/"),
            (SyntaxKind::RBrace, "}"),
            (SyntaxKind::Semicolon, ";"),
            (Punct, "%"),
            (SyntaxKind::Comma, ","),
        ])
    );
}

#[test]
fn non_ascii_symbol_characters_stay_unexpected() {
    let text = "+→-";
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let kinds: Vec<_> = lexed
        .tokens()
        .iter()
        .map(|&token| (token.kind(), lexed.token_text(token)))
        .collect();
    assert_eq!(
        kinds,
        [
            (SyntaxKind::Punct, "+"),
            (SyntaxKind::Error, "→"),
            (SyntaxKind::Punct, "-"),
        ]
    );
    let [diagnostic] = lexed.diagnostics().as_slice() else {
        panic!("expected one diagnostic");
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0014");
}

#[test]
fn a_longer_run_where_comptime_let_expects_equals() {
    let text = "function main() ~> I32 {\n    comptime let x =-1;\n    0\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected `=`, found `=-`"),
            ("=-", "=-", "expected `=`"),
            &["add a space: `= -`"],
        )
    );
}

#[test]
fn a_longer_run_where_a_parameter_expects_a_colon() {
    let text = "function f(x:-I32) ~> I32 { 0 }\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected `:`, found `:-`"),
            (":-", ":-", "expected `:`"),
            &["add a space: `: -`"],
        )
    );
}

#[test]
fn a_longer_run_where_a_field_expects_a_colon() {
    let text = "class Point {\n    x:-I32;\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected `:`, found `:-`"),
            (":-", ":-", "expected `:`"),
            &["add a space: `: -`"],
        )
    );
}

#[test]
fn a_longer_run_in_place_of_the_glob() {
    let text = "import shapes::**;\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected a name or `*`, found `**`"),
            ("**", "**", "expected a name or `*`"),
            &["add a space: `* *`"],
        )
    );
    // The glob itself stays not supported yet.
    let text = "import shapes::*;\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0023", "glob imports are not supported yet"),
            ("*", "*", "not supported yet"),
            &[],
        )
    );
}

#[test]
fn a_run_that_does_not_start_with_the_expected_character_has_no_help() {
    let text = "function main() ~> I32 {\n    comptime let x -= 1;\n    0\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected `=`, found `-=`"),
            ("-=", "-=", "expected `=`"),
            &[],
        )
    );
    let text = "function f(x-:I32) ~> I32 { 0 }\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected `:`, found `-:`"),
            ("-:", "-:", "expected `:`"),
            &[],
        )
    );
    let text = "import shapes::-*;\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected a name, found `-*`"),
            ("-*", "-*", "expected a name"),
            &[],
        )
    );
}

#[test]
fn a_path_separator_where_a_colon_is_expected_keeps_its_message() {
    for text in [
        "function f(x::I32) ~> I32 { 0 }\n",
        "class Point {\n    x::I32;\n}\n",
    ] {
        assert_eq!(
            single(text),
            expected(
                text,
                ("E0021", "expected `:`, found `::`"),
                ("::", "::", "expected `:`"),
                &[],
            ),
            "{text:?}"
        );
    }
}

/// The help of ``unexpected `#` ``.
const MARKER_HELP: &str = "a bound name `#name` is only allowed inside a token-sequence literal";

#[test]
fn a_marker_outside_a_literal_is_an_unexpected_token() {
    for (text, from) in [
        // At the top level, among the members of a class, in a header.
        ("#x\n", "#"),
        ("class A {\n    #x: I32;\n}\n", "#"),
        ("function f(#x: I32) ~> I32 { 0 }\n", "#"),
        ("function f(x: #I32) ~> I32 { 0 }\n", "#"),
        // After `export`, `comptime` and `init`.
        ("export #x\n", "#"),
        ("comptime #x\n", "#"),
        ("init #x\n", "#"),
        // In a body: at the start of an expression and after one.
        ("function main() ~> I32 {\n    #x\n}\n", "#"),
        ("function main() ~> I32 {\n    x #\n}\n", "#"),
        ("function main() ~> I32 {\n    f(#x)\n}\n", "#"),
        // Inside the expression of a splice.
        (
            "function make() ~> TokenSequence {\n    `{ $(#x) }`\n}\n",
            "$(",
        ),
    ] {
        assert_eq!(
            single(text),
            expected(
                text,
                ("E0021", "unexpected `#`"),
                ("#", from, "not inside a token sequence"),
                &[MARKER_HELP],
            ),
            "{text:?}"
        );
    }
}

/// Parses `text` with both stages and asserts that it has no diagnostics.
fn valid(text: &str) -> backseat_syntax::Parse {
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    assert_eq!(parse.diagnostics().as_slice(), [], "{text:?}");
    parse
}

/// The texts of the marked paths of the CST of `parse`, in order.
fn marked_paths(parse: &backseat_syntax::Parse) -> Vec<String> {
    parse
        .syntax()
        .descendants()
        .filter(|node| node.kind() == SyntaxKind::MarkedPath)
        .map(|node| node.text().to_string())
        .collect()
}

#[test]
fn marked_paths_inside_literals_are_nodes() {
    for (text, paths) in [
        (
            "function make() ~> TokenSequence {\n    `{ #helper(1) }`\n}\n",
            &["#helper"][..],
        ),
        // Paths, also with trivia between the segments (decision 0035 §15, point 2), `Self`
        // and a keyword-free name after `::`.
        (
            "function make() ~> TokenSequence {\n    `{ #shapes::Point #a :: /* c */ b #Self::make }`\n}\n",
            &["#shapes::Point", "#a :: /* c */ b", "#Self::make"][..],
        ),
        // In a nested literal: the nested literal's own marked path is not a node of the
        // outer one; its contents are parsed when it is inserted.
        (
            "function make() ~> TokenSequence {\n    `{ `{ #helper(1) }` }`\n}\n",
            &[][..],
        ),
        // In a literal inside a splice's expression.
        (
            "function make() ~> TokenSequence {\n    `{ $(`{ #helper }`) }`\n}\n",
            &["#helper"][..],
        ),
        // As the path of an attribute (decision 0035, §6).
        (
            "comptime {\n    inject(`{ [[#add_fields]] [[#derive :: tag]] class Box { } }`);\n}\n",
            &["#add_fields", "#derive :: tag"][..],
        ),
        // In a compile-time block, next to a splice.
        (
            "comptime {\n    inject(`{ #helper($(x)) }`);\n}\n",
            &["#helper"][..],
        ),
    ] {
        assert_eq!(marked_paths(&valid(text)), paths, "{text:?}");
    }
}

#[test]
fn trivia_after_the_marker_is_an_unexpected_token() {
    let help = ["write the name directly after `#`"];
    let text = "function make() ~> TokenSequence {\n    `{ # helper() }`\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "unexpected whitespace after `#`"),
            (" ", "#", "no whitespace allowed here"),
            &help,
        )
    );
    let text = "function make() ~> TokenSequence {\n    `{ #/* c */helper() }`\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "unexpected comment after `#`"),
            ("/* c */", "#", "no comment allowed here"),
            &help,
        )
    );
}

#[test]
fn a_marker_without_a_name_is_an_unexpected_token() {
    for (inner, found, labeled) in [
        ("#(x)", "`(`", "("),
        ("#1", "`1`", "1"),
        ("#$(x)", "`$(`", "$("),
        ("##x", "`#`", "#"),
        ("#unit", "`unit`", "unit"),
        ("#`{ x }`", "`` `{ ``", "`{"),
    ] {
        let text = format!("function make() ~> TokenSequence {{\n    `{{ {inner} }}`\n}}\n");
        let from = text.find(inner).unwrap() + 1;
        let mut wanted = expected(
            &text,
            (
                "E0021",
                &format!("expected a name after `#`, found {found}"),
            ),
            (labeled, text.get(from..).unwrap(), "expected a name"),
            &[],
        );
        wanted.range.0 = u32::try_from(from).unwrap();
        wanted.range.1 = wanted.range.0 + u32::try_from(labeled.len()).unwrap();
        assert_eq!(single(&text), wanted, "{text:?}");
    }
    // At the end of the literal, the label is on `#`.
    let text = "function make() ~> TokenSequence {\n    `{ x # }`\n}\n";
    assert_eq!(
        single(text),
        expected(
            text,
            ("E0021", "expected a name after `#`, found `` }` ``"),
            ("#", "x", "expected a name after it"),
            &[],
        )
    );
}

#[test]
fn a_marker_before_an_operator_run_is_not_supported_yet() {
    for (inner, labeled) in [("#+ x", "#+"), ("#<> x", "#<>")] {
        let text = format!("function make() ~> TokenSequence {{\n    `{{ a {inner} }}`\n}}\n");
        assert_eq!(
            single(&text),
            expected(
                &text,
                ("E0023", "binding an operator is not supported yet"),
                (labeled, "a ", "not supported yet"),
                &[],
            ),
            "{text:?}"
        );
    }
}

/// Renders the code, message, primary label, label text and help texts of
/// each diagnostic of `text`, one function per body of `bodies`.
fn render(bodies: &[&str]) -> String {
    let mut text = String::new();
    for (index, body) in bodies.iter().enumerate() {
        writeln!(text, "function f{index}() ~> I32 {{\n    {body}\n}}").unwrap();
    }
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", &text).unwrap();
    let parse = parse(file, &text).unwrap();
    let mut output = text.clone();
    output.push_str("--- diagnostics ---\n");
    for diagnostic in parse.diagnostics() {
        let label = diagnostic.primary_label().unwrap();
        let position = sources
            .line_col(file, label.span().range().start())
            .unwrap();
        writeln!(
            output,
            "[{}] {} @ {}:{} {:?}\n  label: {}",
            diagnostic.code().unwrap().as_str(),
            diagnostic.message(),
            position.line() + 1,
            position.column() + 1,
            sources.resolve(label.span()).unwrap(),
            label.message().unwrap_or_default()
        )
        .unwrap();
        for help in diagnostic.help() {
            writeln!(output, "  help: {help}").unwrap();
        }
    }
    output
}

#[test]
fn runs_and_markers_in_bodies() {
    insta::assert_snapshot!(render(&[
        "comptime let x =-1; 0",
        "comptime let x ==1; 0",
        "a <> b",
        "x*-1",
        "#x",
        "`{ a #b }`",
    ]));
}
