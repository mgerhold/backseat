//! One test per syntax diagnostic of the expression stage: each checks the
//! message, the primary label position and that the error produces exactly
//! one diagnostic. Further tests check how diagnostics are suppressed to
//! avoid cascades and how they are combined with the lexical and structural
//! diagnostics.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_syntax::{OperatorEnvironment, Parse, parse, parse_with_environment};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

/// The text before the body in [`body`].
const PREFIX: &str = "function main() ~> I32 { ";

/// A function `main` with the body contents `contents`.
fn body(contents: &str) -> String {
    format!("{PREFIX}{contents} }}")
}

/// The byte offset of `offset` in the contents of a [`body`].
fn at(offset: usize) -> usize {
    PREFIX.len() + offset
}

/// Parses `text` with `environment` and returns its diagnostics, after
/// checking that every diagnostic is an error with a primary label in the
/// parsed file.
fn diagnostics_with(text: &str, environment: &OperatorEnvironment) -> Vec<Diagnostic> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse: Parse = parse_with_environment(file, text, environment).unwrap();
    let diagnostics = parse.diagnostics().as_slice().to_vec();
    for diagnostic in &diagnostics {
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.primary_label().unwrap().span().file(), file);
    }
    diagnostics
}

/// Parses `text` with the core environment and returns its diagnostics.
fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let from_parse = parse(file, text).unwrap().diagnostics().as_slice().to_vec();
    assert_eq!(
        from_parse,
        diagnostics_with(text, &OperatorEnvironment::core())
    );
    from_parse
}

/// The message, primary label range and labeled text of `diagnostic`.
fn summary(text: &str, diagnostic: &Diagnostic) -> (String, (usize, usize), String) {
    let range = diagnostic.primary_label().unwrap().span().range();
    let (start, end) = (usize::from(range.start()), usize::from(range.end()));
    (
        diagnostic.message().to_owned(),
        (start, end),
        text.get(start..end).unwrap().to_owned(),
    )
}

/// Asserts that `diagnostics` of `text` is exactly one diagnostic with
/// `message` whose primary label covers `label_text` at byte offset `start`.
fn assert_single_in(
    text: &str,
    diagnostics: &[Diagnostic],
    message: &str,
    start: usize,
    label_text: &str,
) {
    let [diagnostic] = diagnostics else {
        panic!("expected exactly one diagnostic for {text:?}, got {diagnostics:#?}");
    };
    assert_eq!(
        summary(text, diagnostic),
        (
            message.to_owned(),
            (start, start + label_text.len()),
            label_text.to_owned()
        ),
        "{text:?}"
    );
}

/// Asserts that the body `contents` produces exactly one diagnostic with
/// `message` whose primary label covers `label_text` at byte offset `offset`
/// of `contents` (or of the closing `}` right after `contents` and a space).
fn assert_single(contents: &str, message: &str, offset: usize, label_text: &str) {
    let text = body(contents);
    assert_single_in(&text, &diagnostics(&text), message, at(offset), label_text);
}

#[test]
fn valid_inputs_have_no_diagnostics() {
    for contents in [
        "",
        "/* only a comment */",
        "42",
        "answer",
        "answer()",
        "f()()",
        "42()",
        "f(1)",
        "f(1,)",
        "f(1, g(x), h()(2),)",
        "f( /* c */ ) /* d */",
        "0x7FFF_FFFF",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
    assert_eq!(diagnostics(REFERENCE_PROGRAM), []);
    assert_eq!(diagnostics(""), []);
}

#[test]
fn unsupported_infix_operator() {
    assert_single("1 + 2", "unsupported operator `+`", 2, "+");
    assert_single("f(1 * 2)", "unsupported operator `*`", 4, "*");
    assert_single("x`", "unsupported operator `` ` ``", 1, "`");
}

#[test]
fn semicolon() {
    // A dedicated message wherever a `;` appears in a body.
    let message = "`;` is not supported yet; the last expression of a body is its value";
    assert_single("42;", message, 2, ";");
    assert_single(";", message, 0, ";");
    assert_single("f(1;)", message, 3, ";");
    assert_single("f(;)", message, 2, ";");
    assert_single("f(1, ;)", message, 5, ";");
}

#[test]
fn unsupported_prefix_operator() {
    assert_single("-1", "unsupported operator `-`", 0, "-");
    assert_single("f(1, !x)", "unsupported operator `!`", 5, "!");
}

#[test]
fn call_without_the_call_operator() {
    // Decision 0005, §10: the call grammar comes from the environment.
    let empty = OperatorEnvironment::new();
    let diagnostics = diagnostics_with(REFERENCE_PROGRAM, &empty);
    let start = REFERENCE_PROGRAM.rfind("answer()").unwrap() + "answer".len();
    assert_single_in(
        REFERENCE_PROGRAM,
        &diagnostics,
        "unsupported operator `(`",
        start,
        "(",
    );
    let text = body("42");
    assert_eq!(diagnostics_with(&text, &empty), []);
}

#[test]
fn parenthesized_expression() {
    assert_single(
        "(42)",
        "parenthesized expressions are not supported yet",
        0,
        "(",
    );
    assert_single(
        "f(1, (2))",
        "parenthesized expressions are not supported yet",
        5,
        "(",
    );
}

#[test]
fn nested_block() {
    assert_single("{ 42 }", "nested blocks are not supported yet", 0, "{");
    assert_single("f({})", "nested blocks are not supported yet", 2, "{");
}

#[test]
fn comma_where_an_argument_is_expected() {
    // The examples of decision 0005, §8.
    assert_single(
        "answer(,)",
        "expected an expression or `)`, found `,`",
        7,
        ",",
    );
    assert_single(
        "f(1,,2)",
        "expected an expression or `)`, found `,`",
        4,
        ",",
    );
    assert_single("f(,1)", "expected an expression or `)`, found `,`", 2, ",");
}

#[test]
fn other_token_where_an_argument_is_expected() {
    assert_single("f(_)", "expected an expression or `)`, found `_`", 2, "_");
    assert_single(
        "f(1, ~>)",
        "expected an expression or `)`, found `~>`",
        5,
        "~>",
    );
}

#[test]
fn end_of_body_where_an_argument_is_expected() {
    // The label is on the `}` that closes the body.
    assert_single("f(", "expected an expression or `)`, found `}`", 3, "}");
    assert_single("f(1,", "expected an expression or `)`, found `}`", 5, "}");
}

#[test]
fn unexpected_token_at_the_start_of_a_body() {
    assert_single("_", "expected an expression or `}`, found `_`", 0, "_");
    assert_single(")", "expected an expression or `}`, found `)`", 0, ")");
    assert_single(
        "function",
        "expected an expression or `}`, found `function`",
        0,
        "function",
    );
}

#[test]
fn unexpected_token_after_an_argument() {
    assert_single("f(1 2)", "expected `,` or `)`, found `2`", 4, "2");
    assert_single("f(a b, c)", "expected `,` or `)`, found `b`", 4, "b");
    assert_single("f(1 {})", "expected `,` or `)`, found `{`", 4, "{");
}

#[test]
fn end_of_body_after_an_argument() {
    assert_single("f(g(1", "expected `,` or `)`, found `}`", 6, "}");
    assert_single("f(x", "expected `,` or `)`, found `}`", 4, "}");
}

#[test]
fn token_after_the_tail_expression() {
    // Decision 0005, §8: two expressions in a row.
    assert_single("1 2", "expected `}`, found `2`", 2, "2");
    assert_single("f() g()", "expected `}`, found `g`", 4, "g");
    assert_single("f())", "expected `}`, found `)`", 3, ")");
    assert_single("f { 42 }", "expected `}`, found `{`", 2, "{");
    assert_single("1, 2", "expected `}`, found `,`", 1, ",");
    let text = body("1 2");
    let help = diagnostics(&text)[0].help().to_vec();
    assert_eq!(help, ["a body contains at most one expression"]);
    assert_eq!(diagnostics(&body("f())"))[0].help(), Vec::<String>::new());
}

#[test]
fn expression_nested_too_deeply() {
    let nested = |depth: usize| format!("{}{}", "f(".repeat(depth), ")".repeat(depth));
    // 128 nested calls are allowed. With 129, the 128th call would have an
    // argument 258 levels below the outermost call; its `(` is labeled.
    assert_eq!(diagnostics(&body(&nested(128))), []);
    assert_single(
        &nested(129),
        "expression is nested too deeply",
        127 * 2 + 1,
        "(",
    );
    let chained = |calls: usize| format!("f{}", "()".repeat(calls));
    // 255 chained calls are allowed.
    assert_eq!(diagnostics(&body(&chained(255))), []);
    assert_single(
        &chained(256),
        "expression is nested too deeply",
        1 + 255 * 2,
        "(",
    );
    let text = body(&nested(1000));
    let help = diagnostics(&text)[0].help().to_vec();
    assert_eq!(help.len(), 1);
    assert!(help[0].contains("at most 256 levels"), "{help:?}");
}

#[test]
fn only_the_first_problem_of_a_body_is_reported() {
    assert_single(
        "f(, +) 1 2",
        "expected an expression or `)`, found `,`",
        2,
        ",",
    );
    assert_single("f(1 2, 3 4", "expected `,` or `)`, found `2`", 4, "2");
}

#[test]
fn every_body_reports_its_first_problem() {
    let text = "function a() ~> I32 { 1 + 2 }\nfunction b() ~> I32 { f(,) }";
    let diagnostics = diagnostics(text);
    let summaries: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| summary(text, diagnostic).0)
        .collect();
    assert_eq!(
        summaries,
        [
            "unsupported operator `+`",
            "expected an expression or `)`, found `,`"
        ]
    );
}

#[test]
fn characters_reported_by_the_lexer_suppress_syntax_diagnostics() {
    // Only the lexical diagnostic: the `Error` token is skipped silently,
    // and later problems of the same body are not reported.
    for contents in ["€", "€ + 1", "f(€)", "f(a€b) + 1", "1 € 2"] {
        let text = body(contents);
        let messages: Vec<_> = diagnostics(&text)
            .iter()
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect();
        assert_eq!(
            messages,
            ["unexpected character `€` (U+20AC)"],
            "{contents:?}"
        );
    }
}

#[test]
fn the_end_of_an_unclosed_body_is_not_reported_again() {
    let text = "function main() ~> I32 {\n    answer(";
    assert_single_in(text, &diagnostics(text), "unclosed `{`", 23, "{");
    let text = "function main() ~> I32 { f(1 2";
    let messages: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(messages, ["unclosed `{`", "expected `,` or `)`, found `2`"]);
}

#[test]
fn diagnostics_of_all_stages_are_ordered_by_position() {
    let text = "function main() I32 { 0x + 1 }\nfunction b() ~> I32 { 1 2 }";
    let summaries: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| summary(text, diagnostic))
        .collect();
    let offset = |needle: &str| text.find(needle).unwrap();
    assert_eq!(
        summaries,
        [
            (
                "expected `~>`, found `I32`".to_owned(),
                (offset("I32"), offset("I32") + 3),
                "I32".to_owned()
            ),
            (
                "missing digits after `0x`".to_owned(),
                (offset("0x"), offset("0x") + 2),
                "0x".to_owned()
            ),
            (
                "unsupported operator `+`".to_owned(),
                (offset("+"), offset("+") + 1),
                "+".to_owned()
            ),
            (
                "expected `}`, found `2`".to_owned(),
                (offset("2 }"), offset("2 }") + 1),
                "2".to_owned()
            ),
        ]
    );
}

#[test]
fn diagnostics_have_the_code_of_their_cause() {
    let without_call = |text: &str| diagnostics_with(&body(text), &OperatorEnvironment::new());
    let cases = [
        // Unexpected token.
        (diagnostics(&body("1 2")), "E0021"),
        (diagnostics(&body("f(,)")), "E0021"),
        (diagnostics(&body("f(1 2)")), "E0021"),
        (diagnostics(&body("f(")), "E0021"),
        (diagnostics(&body(")")), "E0021"),
        // Syntax not supported yet.
        (diagnostics(&body("(1)")), "E0023"),
        (diagnostics(&body("{ 1 }")), "E0023"),
        (diagnostics(&body("1;")), "E0023"),
        // Unsupported operator.
        (diagnostics(&body("1 + 2")), "E0024"),
        (diagnostics(&body("-1")), "E0024"),
        (without_call("f()"), "E0024"),
        // Expression nested too deeply.
        (
            diagnostics(&body(&format!("f{}", "()".repeat(256)))),
            "E0025",
        ),
    ];
    for (diagnostics, code) in cases {
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected exactly one diagnostic, got {diagnostics:#?}");
        };
        assert_eq!(
            diagnostic.code().map(DiagnosticCode::as_str),
            Some(code),
            "{}",
            diagnostic.message()
        );
    }
}
