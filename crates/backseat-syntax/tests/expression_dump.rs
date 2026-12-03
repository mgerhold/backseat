//! Snapshot tests of the full CST dump: each input is parsed by both stages
//! (`parse`, with the core operator environment), and its CST dump together
//! with its diagnostics is compared with a reviewed `insta` snapshot in
//! `tests/snapshots/`. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::SourceMap;
use backseat_syntax::{OperatorEnvironment, Parse, parse, parse_with_environment};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

/// Renders the CST dump of `parse`, the result of parsing `text` in
/// `sources`, followed by its diagnostics (message, primary label range and
/// text, label text, help texts).
fn render_parse(sources: &SourceMap, text: &str, parse: &Parse) -> String {
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    let mut output = parse.dump();
    output.push_str("--- diagnostics ---\n");
    for diagnostic in parse.diagnostics() {
        let span = diagnostic.primary_label().unwrap().span();
        writeln!(
            output,
            "{}: {} @ {}..{} {:?}",
            diagnostic.severity().as_str(),
            diagnostic.message(),
            u32::from(span.range().start()),
            u32::from(span.range().end()),
            sources.resolve(span).unwrap()
        )
        .unwrap();
        if let Some(label) = diagnostic.primary_label().unwrap().message() {
            writeln!(output, "  label: {label}").unwrap();
        }
        for help in diagnostic.help() {
            writeln!(output, "  help: {help}").unwrap();
        }
    }
    output
}

/// Parses `text` with the core environment and renders the result.
fn render(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    render_parse(&sources, text, &parse)
}

/// Parses the body `body` of a function `main` and renders the result.
fn render_body(body: &str) -> String {
    render(&format!("function main() ~> I32 {{ {body} }}"))
}

#[test]
fn reference_program() {
    insta::assert_snapshot!(render(REFERENCE_PROGRAM));
}

#[test]
fn reference_program_without_the_call_operator() {
    // The call grammar comes from the operator environment (decision 0005,
    // §10): without it, `answer()` is rejected.
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", REFERENCE_PROGRAM).unwrap();
    let parse =
        parse_with_environment(file, REFERENCE_PROGRAM, &OperatorEnvironment::new()).unwrap();
    insta::assert_snapshot!(render_parse(&sources, REFERENCE_PROGRAM, &parse));
}

#[test]
fn bare_name() {
    insta::assert_snapshot!(render_body("answer"));
}

#[test]
fn chained_calls() {
    insta::assert_snapshot!(render_body("f()()"));
}

#[test]
fn call_of_a_literal() {
    insta::assert_snapshot!(render_body("42()"));
}

#[test]
fn call_with_arguments() {
    insta::assert_snapshot!(render_body("f(1, g(x), h()(2))"));
}

#[test]
fn trailing_comma() {
    insta::assert_snapshot!(render_body("f(1,)"));
}

#[test]
fn split_call_with_comments() {
    let text = "function main() ~> I32 {\n    // leading\n    combine /* callee */ ( // after paren\n        answer(), // first\n        /* own line */\n        answer(),\n    ) // trailing\n}\n";
    insta::assert_snapshot!(render(text));
}

#[test]
fn empty_and_comment_only_bodies() {
    insta::assert_snapshot!(render(
        "function a() ~> I32 {}\nfunction b() ~> I32 { /* nothing */ }"
    ));
}

#[test]
fn malformed_literal() {
    insta::assert_snapshot!(render_body("0x"));
}

#[test]
fn comma_in_empty_argument_list() {
    insta::assert_snapshot!(render_body("answer(,)"));
}

#[test]
fn empty_argument() {
    insta::assert_snapshot!(render_body("f(1,,2)"));
}

#[test]
fn leading_comma() {
    insta::assert_snapshot!(render_body("f(,1)"));
}

#[test]
fn binary_operator() {
    insta::assert_snapshot!(render_body("1 + 2"));
}

#[test]
fn operator_in_argument() {
    insta::assert_snapshot!(render_body("f(1 + 2, 3)"));
}

#[test]
fn prefix_operator() {
    insta::assert_snapshot!(render_body("-1"));
}

#[test]
fn semicolon_after_expression() {
    insta::assert_snapshot!(render_body("42;"));
}

#[test]
fn semicolon_alone() {
    insta::assert_snapshot!(render_body(";"));
}

#[test]
fn semicolon_in_argument_list() {
    insta::assert_snapshot!(render_body("f(1;, 2)"));
}

#[test]
fn two_expressions() {
    insta::assert_snapshot!(render_body("1 2"));
}

#[test]
fn parenthesized_expression() {
    insta::assert_snapshot!(render_body("(42)"));
}

#[test]
fn parenthesized_argument() {
    insta::assert_snapshot!(render_body("f((1, 2), 3)"));
}

#[test]
fn nested_block() {
    insta::assert_snapshot!(render_body("{ 42 }"));
}

#[test]
fn block_after_expression() {
    insta::assert_snapshot!(render_body("f { 42 }"));
}

#[test]
fn stray_closing_parenthesis() {
    insta::assert_snapshot!(render_body("f())"));
}

#[test]
fn unexpected_token_at_body_start() {
    insta::assert_snapshot!(render_body("_"));
}

#[test]
fn missing_argument_separator() {
    insta::assert_snapshot!(render_body("f(1 2)"));
}

#[test]
fn unclosed_argument_list() {
    insta::assert_snapshot!(render_body("f(g(1"));
}

#[test]
fn unclosed_argument_list_after_comma() {
    insta::assert_snapshot!(render_body("f(1,"));
}

#[test]
fn unclosed_argument_list_in_unclosed_body() {
    insta::assert_snapshot!(render("function main() ~> I32 {\n    answer(\n"));
}

#[test]
fn only_the_first_problem_of_a_body_is_reported() {
    insta::assert_snapshot!(render_body("f(, +) 1 2"));
}

#[test]
fn lexical_error_in_body() {
    insta::assert_snapshot!(render_body("f(a€b) €"));
}

#[test]
fn nested_too_deeply() {
    let body = format!("{}{}", "f(".repeat(130), ")".repeat(130));
    let rendered = render_body(&body);
    // Show only the diagnostics; the tree is too large for a snapshot.
    let diagnostics = rendered.split("--- diagnostics ---\n").nth(1).unwrap();
    insta::assert_snapshot!(diagnostics);
}
