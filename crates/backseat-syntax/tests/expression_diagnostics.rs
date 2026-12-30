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
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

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

/// Parses `text` with the empty environment, as [`parse`] does, and returns
/// its diagnostics.
fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let from_parse = parse(file, text).unwrap().diagnostics().as_slice().to_vec();
    assert_eq!(
        from_parse,
        diagnostics_with(text, &OperatorEnvironment::new())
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
fn unknown_infix_operator() {
    // Decision 0032, §3: with the empty environment every run is unknown.
    assert_single("1 + 2", "unknown operator `+`", 2, "+");
    assert_single("f(1 * 2)", "unknown operator `*`", 4, "*");
    let text = body("1 + 2");
    let diagnostic = &diagnostics(&text)[0];
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not an active operator here")
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    // A reserved character is an unexpected token.
    assert_single("x`", "expected `;` or `}`, found `` ` ``", 1, "`");
}

#[test]
fn semicolon() {
    // Decision 0013, §7: a `;` after an expression ends an expression
    // statement; every other `;` is an unexpected token.
    assert_eq!(diagnostics(&body("42;")), []);
    assert_single(";", "expected an expression or `}`, found `;`", 0, ";");
    assert_single("f(1;)", "expected `,` or `)`, found `;`", 3, ";");
    assert_single("f(;)", "expected an expression or `)`, found `;`", 2, ";");
    assert_single(
        "f(1, ;)",
        "expected an expression or `)`, found `;`",
        5,
        ";",
    );
    for code in [";", "f(1;)", "f(;)"] {
        assert_eq!(
            diagnostics(&body(code))[0]
                .code()
                .map(DiagnosticCode::as_str),
            Some("E0021"),
            "{code}"
        );
    }
}

#[test]
fn empty_statement() {
    // Decision 0013, §2: a `;` where a statement or the tail expression
    // would start.
    let message = "expected an expression or `}`, found `;`";
    assert_single(";", message, 0, ";");
    assert_single("f();;", message, 4, ";");
    assert_single("comptime let x = 1;;", message, 19, ";");
    let text = "comptime { f();; }";
    assert_single_in(text, &diagnostics(text), message, 15, ";");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(diagnostic.help(), ["remove this `;`"]);
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("expected an expression or `}`")
    );
    let text = "comptime { ; }";
    assert_single_in(text, &diagnostics(text), message, 11, ";");
}

#[test]
fn unknown_prefix_operator() {
    assert_single("-1", "unknown operator `-`", 0, "-");
    // A reserved character is an unexpected token (decision 0032, §3).
    assert_single(
        "f(1, !x)",
        "expected an expression or `)`, found `!`",
        5,
        "!",
    );
}

#[test]
fn calls_and_paths_are_built_in() {
    // Decision 0031: calls and paths are built-in postfix forms, also with
    // the empty environment.
    let empty = OperatorEnvironment::new();
    assert_eq!(diagnostics_with(REFERENCE_PROGRAM, &empty), []);
    assert_eq!(diagnostics_with(&body("Point::origin()"), &empty), []);
}

#[test]
fn parenthesized_expression() {
    // Decision 0032, §11: grouping parentheses are built in.
    for contents in ["(42)", "f(1, (2))", "((f))(x)", "(comptime f)(x)", "(unit)"] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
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
fn token_after_an_expression() {
    // Decision 0013, §7: an expression is followed by `;` or the end of the
    // body; the help is given where a second expression starts.
    assert_single("1 2", "expected `;` or `}`, found `2`", 2, "2");
    assert_single("f() g()", "expected `;` or `}`, found `g`", 4, "g");
    assert_single("f(); 1 2", "expected `;` or `}`, found `2`", 7, "2");
    assert_single("f())", "expected `;` or `}`, found `)`", 3, ")");
    assert_single("f { 42 }", "expected `;` or `}`, found `{`", 2, "{");
    assert_single("1, 2", "expected `;` or `}`, found `,`", 1, ",");
    for contents in ["1 2", "1 unit", "f() `{ x }`", "1 comptime 2"] {
        let help = diagnostics(&body(contents))[0].help().to_vec();
        assert_eq!(help, ["end the statement before it with `;`"], "{contents}");
    }
    assert_eq!(diagnostics(&body("f())"))[0].help(), Vec::<String>::new());
    // The example of decision 0013, §7: the label at 1:28.
    let text = "function main() ~> I32 { 1 2 }";
    assert_single_in(
        text,
        &diagnostics(text),
        "expected `;` or `}`, found `2`",
        27,
        "2",
    );
    assert_eq!(
        diagnostics(text)[0].primary_label().unwrap().message(),
        Some("expected `;` or `}`")
    );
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
            "unknown operator `+`",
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
                "unknown operator `+`".to_owned(),
                (offset("+"), offset("+") + 1),
                "+".to_owned()
            ),
            (
                "expected `;` or `}`, found `2`".to_owned(),
                (offset("2 }"), offset("2 }") + 1),
                "2".to_owned()
            ),
        ]
    );
}

#[test]
fn diagnostics_have_the_code_of_their_cause() {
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
        (diagnostics(&body(";")), "E0021"),
        (diagnostics(&body("f(1;)")), "E0021"),
        (diagnostics("function main() ~> I32 { 42 }`"), "E0021"),
        (diagnostics("comptime answer();"), "E0021"),
        (diagnostics("42"), "E0021"),
        (diagnostics("function f() ~> unit { }"), "E0021"),
        // Unclosed delimiter.
        (diagnostics(&body("`{ x")), "E0022"),
        (diagnostics(&body("`{ { x }`")), "E0022"),
        // Syntax not supported yet.
        (diagnostics(&body("(1, 2)")), "E0023"),
        (diagnostics(&body("{ 1 }")), "E0023"),
        (diagnostics(&body("let x = 1;")), "E0023"),
        (diagnostics(&body("comptime { 1 }")), "E0023"),
        (diagnostics("comptime { let x = 1; }"), "E0023"),
        (diagnostics("comptime { comptime let x = 1; }"), "E0023"),
        (
            diagnostics(&body("unsafe { comptime let x = 1; }")),
            "E0023",
        ),
        (diagnostics(&body("unsafe putchar(1)")), "E0021"),
        (diagnostics(&body("unsafe { T }::f()")), "E0021"),
        // An operator that is not in the operator environment.
        (diagnostics(&body("1 + 2")), "E0024"),
        (diagnostics(&body("-1")), "E0024"),
        // Expression nested too deeply.
        (
            diagnostics(&body(&format!("f{}", "()".repeat(256)))),
            "E0025",
        ),
        // Nested `comptime`.
        (diagnostics(&body("comptime comptime 1")), "E0037"),
        (diagnostics("comptime { comptime 1; }"), "E0037"),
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
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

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
fn compile_time_block_in_a_function_body() {
    // Decision 0013, §5 and §7: labeled on the `{` after `comptime`.
    let message = "compile-time blocks in function bodies are not supported yet";
    assert_single("comptime { answer() }", message, 9, "{");
    assert_single("f(comptime {})", message, 11, "{");
    assert_single("comptime let x = 1; comptime {}", message, 29, "{");
    assert_single("f(); comptime { 42 };", message, 14, "{");
    // The example of decision 0013, §7: the label at 1:35.
    let text = "function main() ~> I32 { comptime { 42 } }";
    assert_single_in(text, &diagnostics(text), message, 34, "{");
    let text = body("comptime {}");
    let diagnostic = &diagnostics(&text)[0];
    assert_eq!(
        diagnostic.help(),
        ["use `comptime <expression>`, or move the block among the declarations"]
    );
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
    assert_single("comptime let x = 1 + 2;", "unknown operator `+`", 19, "+");
    assert_single(
        "comptime let x = (1, 2);",
        "tuples are not supported yet",
        19,
        ",",
    );
    assert_single(
        "comptime let x = f(1;);",
        "expected `,` or `)`, found `;`",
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
    assert_single("comptime +1", "unknown operator `+`", 9, "+");
    assert_single("comptime ()", "expected an expression, found `)`", 10, ")");
    // A `;` where the operand is expected (decision 0013, §7).
    assert_single("comptime ;", "expected an expression, found `;`", 9, ";");
}

#[test]
fn expression_statements() {
    // Decision 0013, §3: statements in any order, then an optional tail
    // expression of any type.
    for contents in [
        "comptime let x = 1; x;",
        "comptime x;",
        "f(); comptime let x = 1; g(); comptime x",
        "42; answer; answer();",
        "unit",
        "comptime f();",
        "`{ x }`; `{ }`",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
    assert_single("f(comptime x;)", "expected `,` or `)`, found `;`", 12, ";");
}

#[test]
fn statements_after_an_expression_without_semicolon() {
    // A `comptime` after an expression starts a second expression or a
    // statement; the expression before it needs a `;`.
    for contents in ["1 comptime 2", "1 comptime let x = 1;"] {
        assert_single(
            contents,
            "expected `;` or `}`, found `comptime`",
            2,
            "comptime",
        );
        let text = body(contents);
        assert_eq!(
            diagnostics(&text)[0].help(),
            ["end the statement before it with `;`"]
        );
    }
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
        help[0].contains(
            "each call, each operator, each pair of parentheses and each `comptime` adds a level"
        ),
        "{help:?}"
    );
}

#[test]
fn valid_milestone_3a_syntax_has_no_diagnostics() {
    // Decisions 0013 and 0016: blocks, statements, `unit` and literals.
    for text in [
        "comptime { }",
        "comptime { // only a comment\n}",
        "comptime { answer(); answer() }",
        "comptime { inject(`{ function answer() ~> I32 { 42 } }`); }",
        "function emit() ~> Unit { inject(`{ function answer() ~> I32 { 42 } }`); }",
        "function nothing() ~> Unit { unit }",
        "function make() ~> TokenSequence { `{ function make() ~> I32 { `{ x }` } }` }",
        "function main() ~> I32 { comptime let tokens = make(); comptime read(tokens, `{ PORT }`) }",
        "function main() ~> I32 { f(`{ , ) }`, `{ }`,) }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn nested_comptime_in_a_compile_time_block() {
    // Decision 0013, §5 and §7: the whole block is a compile-time context;
    // the secondary label is on the block's `comptime`.
    let message = "nested `comptime` is not allowed";
    for (text, inner) in [
        ("comptime { comptime answer(); }", 11),
        ("comptime { f(); comptime { } }", 16),
        ("comptime { f(comptime g()) }", 13),
        ("function f() ~> I32 { 1 }\ncomptime { comptime f() }", 37),
    ] {
        let diagnostics = diagnostics(text);
        assert_single_in(text, &diagnostics, message, inner, "comptime");
        let outer = text.find("comptime {").unwrap();
        assert_eq!(
            secondary_labels(text, &diagnostics[0]),
            [(
                "compile-time context starts here".to_owned(),
                (outer, outer + "comptime".len()),
                "comptime".to_owned()
            )],
            "{text:?}"
        );
    }
}

#[test]
fn bindings_in_a_compile_time_block() {
    // Decision 0013, §5 and §7: labeled on `let` or on `comptime let`.
    let message = "bindings are not supported in compile-time blocks yet";
    let text = "comptime { comptime let x = answer(); }";
    assert_single_in(text, &diagnostics(text), message, 11, "comptime let");
    let text = "comptime { f(); comptime /* c */ let x = 1; }";
    assert_single_in(
        text,
        &diagnostics(text),
        message,
        16,
        "comptime /* c */ let",
    );
    let text = "comptime { let x = 1; }";
    assert_single_in(text, &diagnostics(text), message, 11, "let");
    let text = "comptime { f(let) }";
    assert_single_in(text, &diagnostics(text), message, 13, "let");
    let diagnostic = &diagnostics("comptime { let x = 1; }")[0];
    assert_eq!(
        diagnostic.help(),
        ["compute the value in a function and call it from the block"]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
    // The example of decision 0013: the label at 2:5.
    let text = "comptime {\n    comptime let x = answer();\n}\n";
    assert_single_in(text, &diagnostics(text), message, 15, "comptime let");
}

#[test]
fn token_sequence_literals_are_atoms() {
    // Decision 0016, §1: a literal is an expression wherever one may appear,
    // and where none may appear, its `` `{ `` is an unexpected token.
    assert_single(
        "f() `{ x }`",
        "expected `;` or `}`, found `` `{ ``",
        4,
        "`{",
    );
    assert_single(
        "f(1 `{ x }`)",
        "expected `,` or `)`, found `` `{ ``",
        4,
        "`{",
    );
    // A `comptime` inside a literal is not nested `comptime`, and nothing
    // inside it is parsed.
    for text in [
        "comptime { inject(`{ comptime { comptime let x = 1; } }`); }",
        "function main() ~> I32 { comptime f(`{ comptime ; let + ( }`) }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn delimiter_problems_are_not_reported_again() {
    // Decision 0016, §1: the structural parser reports unclosed literals and
    // stray closers; the expression stage adds nothing for them (a stray
    // closer closes the body or an inner `{`, which is reported first).
    for (text, message) in [
        (
            "comptime { inject(`{ function f() ~> I32 { 1 } ); }",
            "unclosed token sequence",
        ),
        ("function main() ~> I32 { `{ x", "unclosed `{`"),
        ("function main() ~> I32 { 42 }`", "unexpected `` }` ``"),
    ] {
        let messages: Vec<_> = diagnostics(text)
            .iter()
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect();
        assert_eq!(
            messages.first().map(String::as_str),
            Some(message),
            "{text:?}"
        );
        assert!(
            messages
                .iter()
                .skip(1)
                .all(|other| other.starts_with("unclosed")),
            "{text:?}: {messages:?}"
        );
    }
}

#[test]
fn unit_literal() {
    // Decision 0013, §4: `unit` is an atom; `unit()` is a call that sema
    // rejects.
    for contents in ["unit", "unit;", "f(unit)", "unit()", "comptime unit"] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
}

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017,
/// Examples).
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

#[test]
fn valid_unsafe_blocks_have_no_diagnostics() {
    // Decision 0017, §5: an unsafe block is allowed wherever an expression
    // is: as the tail, as a statement with `;`, as an argument, as the
    // operand of `comptime`, as an initializer and inside a compile-time
    // block.
    for contents in [
        "unsafe { }",
        "unsafe { 0 }",
        "unsafe { f(); g(); 0 }",
        "unsafe { f(); }",
        "unsafe { f(); }; 0",
        "unsafe { f() }; unsafe { g() }",
        "f(unsafe { 1 }, unsafe { g(); 2 },)",
        "comptime unsafe { f() }",
        "comptime let x = unsafe { f() }; comptime x",
        "unsafe { unsafe { 1 } }",
        "unsafe { f(unsafe { 1 }) }",
        "unsafe /* a */ { /* b */ f() /* c */ }",
        "unsafe { `{ unsafe { } }` }",
        "unsafes",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
    for text in [
        FIRST_OUTPUT_PROGRAM,
        "comptime { unsafe { f(); } }",
        "comptime { unsafe { f() } }",
        "comptime { f(unsafe { 1 }); }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn unsafe_block_as_a_statement_needs_a_semicolon() {
    // Decision 0017, §5 (owner, review C, provisional): no exception for
    // block-like expressions.
    assert_single(
        "unsafe { f(); } 0",
        "expected `;` or `}`, found `0`",
        16,
        "0",
    );
    assert_eq!(
        diagnostics(&body("unsafe { f(); } 0"))[0].help(),
        ["end the statement before it with `;`"]
    );
    assert_single(
        "unsafe { f(); } unsafe { g(); }",
        "expected `;` or `}`, found `unsafe`",
        16,
        "unsafe",
    );
    let text = "comptime { unsafe { f(); } g(); }";
    assert_single_in(
        text,
        &diagnostics(text),
        "expected `;` or `}`, found `g`",
        27,
        "g",
    );
}

#[test]
fn unsafe_block_takes_a_call_suffix() {
    // Decision 0032, Grammar (decision 0017, §5, amended by #510): an unsafe
    // block is a primary, so a call may follow it.
    for contents in [
        "unsafe { f }()",
        "unsafe { f }(1)(2)",
        "g(unsafe { f }())",
        "comptime unsafe { f }()",
        "unsafe { T }()::f()",
        // Decision 0017, §5 "As a statement": without a `;`, the
        // parenthesized expression on the next line is the call's argument.
        "unsafe { f(); }\n(x)",
    ] {
        assert_eq!(diagnostics(&body(contents)), [], "{contents:?}");
    }
}

#[test]
fn unsafe_block_takes_no_path_suffix() {
    // Decision 0020, §8: the left side of `::` is no unsafe block.
    assert_single("unsafe { T }::f()", "unexpected `::`", 12, "::");
    assert_eq!(
        diagnostics(&body("unsafe { T }::f()"))[0].help(),
        ["the left side of `::` is a type name or a call that returns a type"]
    );
}

#[test]
fn unsafe_without_a_block() {
    // Decision 0017, §5 and §11: `E0021` on the token after `unsafe`.
    let help = "an unsafe block is written `unsafe { … }`";
    for (contents, found, offset) in [
        ("unsafe putchar(72)", "putchar", 7),
        ("unsafe 0", "0", 7),
        ("f(unsafe 1)", "1", 9),
        ("comptime unsafe ;", ";", 16),
        ("unsafe function f() ~> I32 { 0 }", "function", 7),
    ] {
        assert_single(
            contents,
            &format!("expected `{{`, found `{found}`"),
            offset,
            found,
        );
        let text = body(contents);
        assert_eq!(diagnostics(&text)[0].help(), [help], "{contents:?}");
        assert_eq!(
            diagnostics(&text)[0].primary_label().unwrap().message(),
            Some("expected `{`")
        );
    }
    // At the end of the body, the label is on its `}`.
    assert_single("unsafe", "expected `{`, found `}`", 7, "}");
    assert_eq!(diagnostics(&body("unsafe"))[0].help(), [help]);
    let text = "comptime { unsafe }";
    assert_single_in(text, &diagnostics(text), "expected `{`, found `}`", 18, "}");
    // At the end of an unclosed body, the unclosed `{` is reported.
    let messages: Vec<_> = diagnostics("function main() ~> I32 { unsafe")
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(messages, ["unclosed `{`"]);
}

#[test]
fn extern_declaration_in_a_body() {
    // Decision 0017, §3 and §11: in a body, an unsafe block or a
    // compile-time block.
    let message = "expected `{`, found `extern`";
    let help = "extern functions are declared among the declarations of the file";
    for text in [
        body("unsafe extern function putchar(c: I32) ~> I32; 0"),
        body("unsafe { unsafe extern function putchar(c: I32) ~> I32; }"),
        "comptime { unsafe extern function putchar(c: I32) ~> I32; }".to_owned(),
    ] {
        let diagnostics = diagnostics(&text);
        let start = text.find("extern").unwrap();
        assert_single_in(&text, &diagnostics, message, start, "extern");
        assert_eq!(diagnostics[0].help(), [help], "{text:?}");
    }
}

#[test]
fn bindings_in_an_unsafe_block() {
    // Decision 0017, §5 and §11: `E0023` on `comptime let`, or on `let`.
    let message = "bindings are not supported in unsafe blocks yet";
    assert_single(
        "unsafe { comptime let x = 1; x }",
        message,
        9,
        "comptime let",
    );
    assert_single("unsafe { f(); let x = 1; }", message, 14, "let");
    assert_single("unsafe { f(let) }", message, 11, "let");
    // The innermost block decides.
    let text = "comptime { unsafe { comptime let x = 1; } }";
    assert_single_in(text, &diagnostics(text), message, 20, "comptime let");
    let diagnostic = &diagnostics(&body("unsafe { comptime let x = 1; }"))[0];
    assert_eq!(
        diagnostic.help(),
        ["compute the value in a function and call it"]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
    // After the unsafe block, a function body allows bindings again.
    assert_eq!(
        diagnostics(&body("unsafe { f(); }; comptime let x = 1; comptime x")),
        []
    );
}

#[test]
fn problems_inside_an_unsafe_block() {
    // The contents are parsed with the rules of a body (decision 0005,
    // §10): only the first problem of the body is reported.
    assert_single(
        "unsafe { 1 2 } 3 4",
        "expected `;` or `}`, found `2`",
        11,
        "2",
    );
    // The label at the end of the block's contents is on its `}`.
    assert_single("unsafe { f(1 }", "expected `,` or `)`, found `}`", 13, "}");
    assert_single(
        "unsafe { f( } 2",
        "expected an expression or `)`, found `}`",
        12,
        "}",
    );
    assert_single(
        "unsafe { ; }",
        "expected an expression or `}`, found `;`",
        9,
        ";",
    );
    assert_single(
        "unsafe { { 1 } }",
        "nested blocks are not supported yet",
        9,
        "{",
    );
    assert_single("unsafe { 1 + 2 }", "unknown operator `+`", 11, "+");
    // The parser continues after the block without reporting more.
    assert_single(
        "unsafe { 1 2 }; 3 4",
        "expected `;` or `}`, found `2`",
        11,
        "2",
    );
}

#[test]
fn nested_comptime_inside_an_unsafe_block() {
    // Decision 0017, §5: the rules of compile-time contexts apply to the
    // contents of an unsafe block unchanged.
    let message = "nested `comptime` is not allowed";
    for text in [
        body("comptime unsafe { comptime 1 }"),
        body("comptime let x = unsafe { f(comptime 1) };"),
        body("comptime f(unsafe { unsafe { comptime 1 } })"),
        "comptime { unsafe { comptime 1; } }".to_owned(),
    ] {
        let diagnostics = diagnostics(&text);
        let inner = text.rfind("comptime 1").unwrap();
        assert_single_in(&text, &diagnostics, message, inner, "comptime");
        let outer = text.find("comptime").unwrap();
        assert_eq!(
            secondary_labels(&text, &diagnostics[0]),
            [(
                "compile-time context starts here".to_owned(),
                (outer, outer + "comptime".len()),
                "comptime".to_owned()
            )],
            "{text:?}"
        );
    }
    // An unsafe block is not a compile-time context.
    assert_eq!(diagnostics(&body("unsafe { comptime f() }")), []);
}

#[test]
fn unsafe_block_counts_as_a_level_of_the_depth_limit() {
    // Decision 0017, Grammar: 127 nested calls leave two levels, one for
    // the unsafe block and one for its contents.
    let nested =
        |depth: usize, inner: &str| format!("{}{inner}{}", "f(".repeat(depth), ")".repeat(depth));
    assert_eq!(diagnostics(&body(&nested(127, "unsafe { x }"))), []);
    assert_eq!(diagnostics(&body(&nested(127, "unsafe { x; y }"))), []);
    assert_single(
        &nested(127, "unsafe { f() }"),
        "expression is nested too deeply",
        127 * 2 + "unsafe { f".len(),
        "(",
    );
    // 256 nested blocks are allowed; the 257th is labeled on its `unsafe`.
    let blocks = |depth: usize| format!("{}x{}", "unsafe { ".repeat(depth), " }".repeat(depth));
    assert_eq!(diagnostics(&body(&blocks(256))), []);
    assert_single(
        &blocks(257),
        "expression is nested too deeply",
        256 * "unsafe { ".len(),
        "unsafe",
    );
}
