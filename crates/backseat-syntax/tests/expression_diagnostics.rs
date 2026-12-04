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
        (diagnostics(&body("comptime let = 1;")), "E0021"),
        (diagnostics(&body("comptime let x 1;")), "E0021"),
        (diagnostics(&body("comptime let x = ;")), "E0021"),
        (diagnostics(&body("comptime let x = 1")), "E0021"),
        // Syntax not supported yet.
        (diagnostics(&body("(1)")), "E0023"),
        (diagnostics(&body("{ 1 }")), "E0023"),
        (diagnostics(&body("1;")), "E0023"),
        (diagnostics(&body("let x = 1;")), "E0023"),
        (diagnostics(&body("comptime { 1 }")), "E0023"),
        // Unsupported operator.
        (diagnostics(&body("1 + 2")), "E0024"),
        (diagnostics(&body("-1")), "E0024"),
        (without_call("f()"), "E0024"),
        // Expression nested too deeply.
        (
            diagnostics(&body(&format!("f{}", "()".repeat(256)))),
            "E0025",
        ),
        // Nested `comptime`.
        (diagnostics(&body("comptime comptime 1")), "E0037"),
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

/// The second reference program of Milestone 2, `examples/comptime-let.bs`
/// (decision 0009).
const COMPTIME_LET_PROGRAM: &str = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n";

/// The secondary labels of `diagnostic`: label text and labeled text.
fn secondary_labels(text: &str, diagnostic: &Diagnostic) -> Vec<(String, (usize, usize), String)> {
    diagnostic
        .secondary_labels()
        .iter()
        .map(|label| {
            let range = label.span().range();
            let (start, end) = (usize::from(range.start()), usize::from(range.end()));
            (
                label.message().to_owned(),
                (start, end),
                text.get(start..end).unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn valid_compile_time_syntax_has_no_diagnostics() {
    for contents in [
        "comptime answer()",
        "comptime f()()",
        "comptime 42",
        "comptime let value = answer(); comptime value",
        "comptime let x = 1; comptime let x = x; comptime x",
        "comptime let x = 1;",
        "comptime let I32 = 1; comptime I32",
        "comptime let f = answer; comptime f()",
        "f(comptime g(), comptime 1,)",
        "comptime/* c */let/* d */x/* e */=/* f */1/* g */;/* h */comptime x",
        "comptimes",
        "let_()",
        "mutable",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
    assert_eq!(diagnostics(COMPTIME_LET_PROGRAM), []);
}

#[test]
fn nested_comptime() {
    // Decision 0009, §5: `E0037` on the inner `comptime`, with a secondary
    // label on the `comptime` that starts the compile-time context.
    let message = "nested `comptime` is not allowed";
    for (contents, inner, outer) in [
        ("comptime comptime x", 9, 0),
        ("comptime f(comptime g())", 11, 0),
        ("comptime let x = comptime f();", 17, 0),
        ("f(comptime f(comptime g()))", 13, 2),
        ("comptime comptime comptime x", 9, 0),
        ("comptime let x = f(comptime g());", 19, 0),
        ("comptime let x = 1; comptime let y = comptime x; y", 37, 20),
    ] {
        let text = body(contents);
        let diagnostics = diagnostics(&text);
        assert_single_in(&text, &diagnostics, message, at(inner), "comptime");
        assert_eq!(
            secondary_labels(&text, &diagnostics[0]),
            [(
                "compile-time context starts here".to_owned(),
                (at(outer), at(outer) + "comptime".len()),
                "comptime".to_owned()
            )],
            "{contents:?}"
        );
        assert_eq!(
            diagnostics[0].primary_label().unwrap().message(),
            Some("already in a compile-time context")
        );
    }
    // The example of decision 0009: primary label at 2:26, secondary at 2:5.
    let text = "function main() ~> I32 {\n    comptime let value = comptime answer();\n    comptime value\n}\n";
    let diagnostics = diagnostics(text);
    let inner = text.rfind("comptime answer").unwrap();
    assert_single_in(text, &diagnostics, message, inner, "comptime");
    assert_eq!(inner - text.find('\n').unwrap(), 26);
}

#[test]
fn comptime_after_a_compile_time_context_is_not_nested() {
    // The context ends with the operand or the statement.
    for contents in [
        "f(comptime g(), comptime h())",
        "comptime let x = 1; comptime x",
        "comptime let x = comptime_value; comptime let y = x; comptime y",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
}

#[test]
fn comptime_let_inside_an_expression() {
    // Decision 0009, §5: an unexpected token where the operand of the
    // `comptime` is expected, also in a compile-time context.
    let message = "expected an expression, found `let`";
    assert_single("f(comptime let x = 1)", message, 11, "let");
    assert_single("comptime let x = comptime let y = 1;", message, 26, "let");
    assert_single("comptime comptime let", message, 18, "let");
}

#[test]
fn runtime_let() {
    // Decision 0009, §3: a `let` not preceded by `comptime`, anywhere in a
    // body.
    let message = "runtime `let` bindings are not supported yet";
    assert_single("let value = 42;", message, 0, "let");
    assert_single("let", message, 0, "let");
    assert_single("comptime let x = 1; let y = x; y", message, 20, "let");
    assert_single("f(let)", message, 2, "let");
    assert_single("f(1 let)", message, 4, "let");
    assert_single("42 let", message, 3, "let");
    assert_single("comptime let x = let;", message, 17, "let");
    assert_single("comptime let x = 1 let y = 2;", message, 19, "let");
    assert_single("comptime let let = 1;", message, 13, "let");
    assert_single("comptime let x let", message, 15, "let");
    let text = body("let x = 1;");
    let diagnostic = &diagnostics(&text)[0];
    assert_eq!(
        diagnostic.help(),
        ["use `comptime let` for a compile-time-only binding"]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
}

#[test]
fn compile_time_block() {
    // Decision 0009, §3: labeled on the `{` after `comptime`.
    let message = "compile-time blocks are not supported yet";
    assert_single("comptime { answer() }", message, 9, "{");
    assert_single("f(comptime {})", message, 11, "{");
    assert_single("comptime let x = 1; comptime {}", message, 29, "{");
    let text = body("comptime {}");
    let diagnostic = &diagnostics(&text)[0];
    assert_eq!(diagnostic.help(), ["use `comptime <expression>`"]);
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
    // Elsewhere, a `{` is still a nested block.
    assert_single(
        "comptime let x = { 1 };",
        "nested blocks are not supported yet",
        17,
        "{",
    );
}

#[test]
fn malformed_comptime_let() {
    // The messages of decision 0009, §3.
    assert_single("comptime let = 42;", "expected a name, found `=`", 13, "=");
    assert_single(
        "comptime let 1 = 42;",
        "expected a name, found `1`",
        13,
        "1",
    );
    assert_single("comptime let;", "expected a name, found `;`", 12, ";");
    assert_single("comptime let x 42;", "expected `=`, found `42`", 15, "42");
    assert_single(
        "comptime let x: I32 = 1;",
        "expected `=`, found `:`",
        14,
        ":",
    );
    assert_single("comptime let x;", "expected `=`, found `;`", 14, ";");
    assert_single(
        "comptime let x = ;",
        "expected an expression, found `;`",
        17,
        ";",
    );
    assert_single(
        "comptime let x = );",
        "expected an expression, found `)`",
        17,
        ")",
    );
    assert_single(
        "comptime let x = 1 comptime x",
        "expected `;`, found `comptime`",
        19,
        "comptime",
    );
    assert_single("comptime let x = 1 2;", "expected `;`, found `2`", 19, "2");
    assert_single("comptime let x = f() )", "expected `;`, found `)`", 21, ")");
    // At the end of a body, the token found is the closing `}`.
    assert_single("comptime let", "expected a name, found `}`", 13, "}");
    assert_single("comptime let x", "expected `=`, found `}`", 15, "}");
    assert_single(
        "comptime let x =",
        "expected an expression, found `}`",
        17,
        "}",
    );
    assert_single("comptime let x = 1", "expected `;`, found `}`", 19, "}");
    // Other problems of the initializer keep their messages.
    assert_single(
        "comptime let x = 1 + 2;",
        "unsupported operator `+`",
        19,
        "+",
    );
    assert_single(
        "comptime let x = (1);",
        "parenthesized expressions are not supported yet",
        17,
        "(",
    );
    assert_single(
        "comptime let x = f(1;);",
        "`;` is not supported yet; the last expression of a body is its value",
        20,
        ";",
    );
    // The example of decision 0009: the label at 3:5.
    let text =
        "function main() ~> I32 {\n    comptime let value = answer()\n    comptime value\n}\n";
    let start = text.rfind("comptime").unwrap();
    assert_single_in(
        text,
        &diagnostics(text),
        "expected `;`, found `comptime`",
        start,
        "comptime",
    );
}

#[test]
fn missing_operand_of_comptime() {
    assert_single("comptime", "expected an expression, found `}`", 9, "}");
    assert_single("comptime )", "expected an expression, found `)`", 9, ")");
    assert_single("f(comptime)", "expected an expression, found `)`", 10, ")");
    assert_single(
        "f(comptime, 1)",
        "expected an expression, found `,`",
        10,
        ",",
    );
    assert_single("comptime +1", "unsupported operator `+`", 9, "+");
    assert_single(
        "comptime (1)",
        "parenthesized expressions are not supported yet",
        9,
        "(",
    );
    // A `;` outside a `comptime let` keeps its message (decision 0009, §3).
    assert_single(
        "comptime ;",
        "`;` is not supported yet; the last expression of a body is its value",
        9,
        ";",
    );
}

#[test]
fn semicolons_outside_comptime_let() {
    // Decision 0009, §3: every `;` that does not terminate a `comptime let`
    // keeps the message of Milestone 1.
    let message = "`;` is not supported yet; the last expression of a body is its value";
    assert_single("comptime let x = 1; x;", message, 21, ";");
    assert_single("comptime let x = 1;;", message, 19, ";");
    assert_single("comptime x;", message, 10, ";");
    assert_single("f(comptime x;)", message, 12, ";");
}

#[test]
fn statements_after_the_tail_expression() {
    // A `comptime` after the tail expression starts a second expression or
    // a statement, neither of which may follow the tail expression.
    assert_single(
        "1 comptime 2",
        "expected `}`, found `comptime`",
        2,
        "comptime",
    );
    let text = body("1 comptime 2");
    assert_eq!(
        diagnostics(&text)[0].help(),
        ["a body contains at most one expression"]
    );
    assert_single(
        "1 comptime let x = 1;",
        "expected `}`, found `comptime`",
        2,
        "comptime",
    );
    let text = body("1 comptime let x = 1;");
    assert_eq!(diagnostics(&text)[0].help(), Vec::<String>::new());
}

#[test]
fn comptime_counts_as_a_level_of_the_depth_limit() {
    // Decision 0009, §3: 127 nested calls leave two levels, for a
    // compile-time expression and its operand.
    let nested =
        |depth: usize, inner: &str| format!("{}{inner}{}", "f(".repeat(depth), ")".repeat(depth));
    assert_eq!(diagnostics(&body(&nested(127, "comptime x"))), []);
    assert_eq!(diagnostics(&body(&nested(127, "comptime f"))), []);
    // A call inside the compile-time expression needs a third level.
    assert_single(
        &nested(127, "comptime f()"),
        "expression is nested too deeply",
        127 * 2 + "comptime f".len(),
        "(",
    );
    let help = diagnostics(&body(&nested(127, "comptime f()")))[0]
        .help()
        .to_vec();
    assert!(
        help[0].contains("each call and each `comptime` adds a level"),
        "{help:?}"
    );
}
