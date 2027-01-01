//! One test per syntax diagnostic of the structural parser: each checks the
//! message, the primary label position and that the error produces exactly
//! one diagnostic. Further tests check how diagnostics are suppressed to
//! avoid cascades and how lexical and syntax diagnostics are combined.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_syntax::cst::AstNode as _;
use backseat_syntax::parse_structure;

/// Parses `text` and returns its diagnostics, after checking that every
/// diagnostic is an error with a primary label in the parsed file.
fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_structure(file, text).unwrap();
    let diagnostics = parse.diagnostics().as_slice().to_vec();
    for diagnostic in &diagnostics {
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.primary_label().unwrap().span().file(), file);
    }
    diagnostics
}

/// The message, primary label range and labeled text of `diagnostic`.
fn summary(text: &str, diagnostic: &Diagnostic) -> (String, (u32, u32), String) {
    let range = diagnostic.primary_label().unwrap().span().range();
    let (start, end) = (u32::from(range.start()), u32::from(range.end()));
    (
        diagnostic.message().to_owned(),
        (start, end),
        text.get(start as usize..end as usize).unwrap().to_owned(),
    )
}

/// Asserts that `text` produces exactly one diagnostic with `message` whose
/// primary label covers `label_text` at byte offset `start`.
fn assert_single(text: &str, message: &str, start: u32, label_text: &str) {
    let diagnostics = diagnostics(text);
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("expected exactly one diagnostic for {text:?}, got {diagnostics:#?}");
    };
    let end = start + u32::try_from(label_text.len()).unwrap();
    assert_eq!(
        summary(text, diagnostic),
        (message.to_owned(), (start, end), label_text.to_owned()),
        "{text:?}"
    );
}

#[test]
fn valid_inputs_have_no_diagnostics() {
    for text in [
        "",
        "// only a comment",
        "function main() ~> I32 {}",
        include_str!("../../../examples/answer.bs"),
        // Body contents are not checked by the structural parser.
        "function main() ~> I32 { 1 + 2; ( }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn stray_tokens_outside_functions() {
    // Decision 0017, §11: the message names no keyword, the help names
    // every declaration.
    assert_single(
        "function a() ~> I32 { 1 }\n+ 1 } ) x\nfunction b() ~> I32 { 2 }",
        "expected a declaration, found `+`",
        26,
        "+",
    );
    assert_single("42", "expected a declaration, found `42`", 0, "42");
    assert_single("`", "expected a declaration, found `` ` ``", 0, "`");
    // The stray tokens end at the next `comptime` keyword.
    assert_single(
        "42 43\ncomptime { }",
        "expected a declaration, found `42`",
        0,
        "42",
    );
    assert_eq!(
        diagnostics("42")[0].primary_label().unwrap().message(),
        Some("expected a declaration")
    );
}

#[test]
fn compile_time_blocks_among_the_declarations() {
    // Decision 0013, §1: before, between and after functions, any number.
    for text in [
        "comptime { }",
        "comptime {}\ncomptime { 1 + }",
        "function a() ~> I32 { 1 }\ncomptime { a(); }\nfunction b() ~> I32 { 2 }\ncomptime { }",
        "comptime /* c */ { // c\n}",
        // The structural stage does not look into the group.
        "comptime { comptime let x = 1; let ; }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
    // An unclosed block is reported like an unclosed body.
    assert_single("comptime { f();", "unclosed `{`", 9, "{");
}

#[test]
fn compile_time_keyword_without_a_block() {
    // Decision 0013, §1 and §7: the label is on the token after `comptime`.
    let message = "expected `{`, found `answer`";
    assert_single("comptime answer();", message, 9, "answer");
    assert_single(
        "comptime answer();\nfunction main() ~> I32 { 0 }",
        message,
        9,
        "answer",
    );
    assert_single("comptime let x = 1;", "expected `{`, found `let`", 9, "let");
    let diagnostic = &diagnostics("comptime answer();")[0];
    assert_eq!(
        diagnostic.help(),
        ["compile-time code among the declarations is a block: `comptime { … }`"]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("expected `{`")
    );
    // Before another declaration or the end of the file, the label is
    // empty, right after `comptime`.
    for (text, found) in [
        ("comptime", "end of file"),
        ("comptime // c\n", "end of file"),
        ("comptime function main() ~> I32 { 0 }", "`function`"),
        ("comptime comptime { }", "`comptime`"),
    ] {
        let diagnostics = diagnostics(text);
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected one diagnostic for {text:?}, got {diagnostics:#?}");
        };
        assert_eq!(
            summary(text, diagnostic),
            (
                format!("expected `{{`, found {found}"),
                (8, 8),
                String::new()
            ),
            "{text:?}"
        );
    }
    // Characters that the lexer reported get no syntax diagnostic.
    let messages: Vec<_> = diagnostics("comptime € x")
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(messages, ["unexpected character `€` (U+20AC)"]);
}

#[test]
fn compile_time_keyword_ends_a_function_header() {
    // Decision 0013, §1: `comptime` ends a function early, like `function`.
    let text = "function main() ~> comptime { }";
    assert_eq!(
        diagnostics(text)
            .iter()
            .map(|diagnostic| summary(text, diagnostic))
            .collect::<Vec<_>>(),
        [(
            "expected a type name, found `comptime`".to_owned(),
            (18, 18),
            String::new()
        )]
    );
    let text = "function main( comptime { }";
    assert_eq!(
        diagnostics(text)
            .iter()
            .map(|diagnostic| summary(text, diagnostic))
            .collect::<Vec<_>>(),
        [(
            "expected `)`, found `comptime`".to_owned(),
            (14, 14),
            String::new()
        )]
    );
}

#[test]
fn unit_is_a_keyword() {
    // Decision 0013, §6 and §7.
    assert_single(
        "function unit() ~> I32 { 0 }",
        "expected a function name, found `unit`",
        9,
        "unit",
    );
    let text = "function f() ~> unit { }";
    assert_single(text, "expected a type name, found `unit`", 16, "unit");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(diagnostic.help(), ["the unit type is written `Unit`"]);
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("expected a type name")
    );
    // `Unit`, `units` and `unit_` are identifiers.
    for text in [
        "function f() ~> Unit { }",
        "function units() ~> I32 { 0 }",
        "function unit_() ~> I32 { 0 }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn unclosed_token_sequence() {
    // Decision 0016, §10: the body's `}` closes the block and leaves the
    // literal unclosed.
    let text = "comptime { inject(`{ function f() ~> I32 { 1 } ); }";
    assert_single(text, "unclosed token sequence", 18, "`{");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("this `` `{ `` is never closed")
    );
    assert_eq!(
        diagnostic.help(),
        ["add `` }` `` to close the token sequence"]
    );
    // At the end of the file, both the body and the literal are unclosed.
    let text = "function main() ~> I32 { `{ x";
    let summaries: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| summary(text, diagnostic))
        .collect();
    assert_eq!(
        summaries,
        [
            ("unclosed `{`".to_owned(), (23, 24), "{".to_owned()),
            (
                "unclosed token sequence".to_owned(),
                (25, 27),
                "`{".to_owned()
            ),
        ]
    );
}

#[test]
fn brace_inside_a_token_sequence_closed_by_the_literal() {
    // Decision 0016, §10: `}` directly followed by a backtick is the closer.
    let text = "comptime { inject(`{ function f() ~> I32 { 42 }`); }";
    assert_single(text, "unclosed `{`", 41, "{");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("this `{` is never closed")
    );
    assert_eq!(
        diagnostic.help(),
        [
            "a `}` directly followed by a backtick closes the token sequence; add another `}` \
             before it to close the block first"
        ]
    );
    // Another `}` before the closer closes both.
    assert_eq!(
        diagnostics("comptime { inject(`{ function f() ~> I32 { 42 } }`); }"),
        []
    );
}

#[test]
fn closer_without_an_open_token_sequence() {
    // Decision 0016, §10: the `` }` `` closes the body like a `}`.
    let text = "function main() ~> I32 { 42 }`";
    assert_single(text, "unexpected `` }` ``", 28, "}`");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("no token sequence is open here")
    );
    assert_eq!(
        diagnostic.help(),
        ["to close a block, write `}` without a backtick"]
    );
    // Inside the body, it closes an inner `{`.
    assert_single(
        "function main() ~> I32 { { 1 }` }",
        "unexpected `` }` ``",
        29,
        "}`",
    );
}

#[test]
fn token_sequences_are_matched_by_kind() {
    // Decision 0016, §1: braces inside a literal balance, nested literals
    // are matched, and comments hide delimiters.
    for text in [
        "comptime { inject(`{ function answer() ~> I32 { 42 } }`); }",
        "function make() ~> I32 { `{ function make() ~> I32 { `{ x }` } }` }",
        "comptime { `{ /* }` */ }`; `{ // }`\n }` }",
        "comptime { `{ ( }` }",
        "comptime { `{ }`{ } }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn token_sequences_are_units_for_recovery() {
    // Decision 0016, §1: a literal at the top level is one run of stray
    // tokens, and no declaration is parsed from it.
    let text = "`{ function f() ~> I32 { 1 } }`\nfunction main() ~> I32 { 0 }";
    assert_single(text, "expected a declaration, found `` `{ ``", 0, "`{");
    // In a header and a parameter list, too.
    assert_single(
        "function main() `{ function }` ~> I32 { 0 }",
        "expected `~>`, found `` `{ ``",
        16,
        "`{",
    );
    assert_single(
        "function main(`{ ) function }`) ~> I32 { 0 }",
        "expected a parameter or `)`, found `` `{ ``",
        14,
        "`{",
    );
}

#[test]
fn missing_function_name() {
    assert_single(
        "function () ~> I32 { 42 }",
        "expected a function name, found `(`",
        9,
        "(",
    );
}

#[test]
fn unexpected_token_instead_of_function_name() {
    // `_` is not an identifier; it is skipped like any unexpected token.
    assert_single(
        "function _() ~> I32 { 42 }",
        "expected a function name, found `_`",
        9,
        "_",
    );
}

#[test]
fn keywords_are_not_function_names() {
    // Decision 0009, §1: `comptime` and `let` are keywords, so functions
    // can no longer be named after them.
    assert_single(
        "function let() ~> I32 { 3 }",
        "expected a function name, found `let`",
        9,
        "let",
    );
    // Decision 0013, §1: `comptime` ends the function and starts a block,
    // which lacks its `{`.
    let text = "function comptime() ~> I32 { 3 }";
    let summaries: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| summary(text, diagnostic))
        .collect();
    assert_eq!(
        summaries,
        [
            (
                "expected a function name, found `comptime`".to_owned(),
                (8, 8),
                String::new()
            ),
            (
                "expected `{`, found `(`".to_owned(),
                (17, 18),
                "(".to_owned()
            ),
        ]
    );
    assert_eq!(diagnostics("function mutable() ~> I32 { 3 }"), []);
}

#[test]
fn missing_opening_parenthesis() {
    assert_single(
        "function main) ~> I32 { 42 }",
        "expected `(`, found `)`",
        13,
        ")",
    );
}

#[test]
fn missing_closing_parenthesis() {
    // Without a `)`, the skipped tokens are not reported as parameters.
    assert_single(
        "function main(x ~> I32 { 42 }",
        "expected `)`, found `{`",
        23,
        "{",
    );
    assert_single("function main( { 42 }", "expected `)`, found `{`", 15, "{");
}

#[test]
fn parameters() {
    // Decision 0017, §11.
    assert_single(
        "function f(x) ~> I32 { 0 }",
        "expected `:`, found `)`",
        12,
        ")",
    );
    assert_single(
        "function main(,) ~> I32 { 42 }",
        "expected a parameter or `)`, found `,`",
        14,
        ",",
    );
    assert_single(
        "function f(a: I32,,) ~> I32 { 0 }",
        "expected a parameter or `)`, found `,`",
        18,
        ",",
    );
}

#[test]
fn missing_arrow() {
    // The example of decision 0005: primary label at 1:17 on `I32`.
    assert_single(
        "function main() I32 {\n    42\n}\n",
        "expected `~>`, found `I32`",
        16,
        "I32",
    );
}

#[test]
fn missing_return_type() {
    assert_single(
        "function main() ~> {\n    42\n}\n",
        "expected a type name, found `{`",
        19,
        "{",
    );
}

#[test]
fn missing_arrow_and_return_type() {
    // One error location, one diagnostic.
    assert_single(
        "function main() { 42 }",
        "expected `~>`, found `{`",
        16,
        "{",
    );
}

#[test]
fn unexpected_token_before_body() {
    assert_single(
        "function main() ~> I32 _ { 42 }",
        "expected `{`, found `_`",
        23,
        "_",
    );
}

#[test]
fn closing_brace_ends_the_header() {
    // The `}` resynchronizes and belongs to the function; the next function
    // is not affected.
    assert_single(
        "function main() ~> I32 42 }\nfunction b() ~> I32 { 2 }",
        "expected `{`, found `42`",
        23,
        "42",
    );
    assert_single(
        "function main() ~> }",
        "expected a type name, found `}`",
        19,
        "}",
    );
}

#[test]
fn next_function_ends_the_header() {
    // The label is empty and right after the last token of the incomplete
    // function, not on the next function.
    assert_single(
        "function main()\n\nfunction b() ~> I32 { 2 }",
        "expected `~>`, found `function`",
        15,
        "",
    );
    assert_single(
        "function function main() ~> I32 {}",
        "expected a function name, found `function`",
        8,
        "",
    );
}

#[test]
fn end_of_file_ends_the_header() {
    assert_single(
        "function main() ~>  // comment\n",
        "expected a type name, found end of file",
        18,
        "",
    );
    assert_single(
        "function",
        "expected a function name, found end of file",
        8,
        "",
    );
}

#[test]
fn unclosed_body() {
    assert_single(
        "function main() ~> I32 {\n    answer(\n",
        "unclosed `{`",
        23,
        "{",
    );
    // Only braces are counted: the inner `}` closes the inner `{`.
    assert_single("function main() ~> I32 { { } ", "unclosed `{`", 23, "{");
}

#[test]
fn only_the_first_problem_of_a_header_is_reported() {
    assert_single(
        "function 1 () I32 + {}",
        "expected a function name, found `1`",
        9,
        "1",
    );
    assert_single(
        "function main main() ~> I32 {}",
        "expected `(`, found `main`",
        14,
        "main",
    );
}

#[test]
fn separate_errors_are_reported_separately() {
    let text = "function main(x) I32 {}\n+\nfunction b() ~> I32 {";
    let summaries: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| summary(text, diagnostic))
        .collect();
    assert_eq!(
        summaries,
        [
            (
                "expected `:`, found `)`".to_owned(),
                (15, 16),
                ")".to_owned()
            ),
            (
                "expected `~>`, found `I32`".to_owned(),
                (17, 20),
                "I32".to_owned()
            ),
            (
                "expected a declaration, found `+`".to_owned(),
                (24, 25),
                "+".to_owned()
            ),
            ("unclosed `{`".to_owned(), (46, 47), "{".to_owned()),
        ]
    );
}

#[test]
fn lexical_error_tokens_get_no_syntax_diagnostic() {
    // Stray characters, parameters and header tokens that the lexer already
    // reported produce only the lexical diagnostic.
    for (text, start) in [
        ("€ function main() ~> I32 {}", 0),
        ("function main€() ~> I32 {}", 13),
        ("function ma€in() ~> I32 {}", 11),
        ("function main(€) ~> I32 {}", 14),
    ] {
        let diagnostics = diagnostics(text);
        let summaries: Vec<_> = diagnostics
            .iter()
            .map(|diagnostic| summary(text, diagnostic))
            .collect();
        assert_eq!(
            summaries,
            [(
                "unexpected character `€` (U+20AC)".to_owned(),
                (start, start + 3),
                "€".to_owned()
            )],
            "{text:?}"
        );
    }
}

#[test]
fn diagnostics_are_ordered_by_position() {
    // The syntax error at `+` comes before the lexical error in the body;
    // at equal offsets, the lexical diagnostic comes first.
    let text = "+\nfunction main() ~> I32 { 0x }\n/* /* unterminated */";
    let messages: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(
        messages,
        [
            "expected a declaration, found `+`",
            "missing digits after `0x`",
            "unterminated block comment",
        ]
    );
}

#[test]
fn help_texts() {
    let help = |text: &str| diagnostics(text)[0].help().to_vec();
    assert_eq!(
        help("function main() ~> I32 {"),
        ["add a `}` that closes the body"]
    );
}

#[test]
fn diagnostics_have_the_code_of_their_cause() {
    let cases = [
        // Unexpected token.
        ("42", "E0021"),
        ("function () ~> I32 { 42 }", "E0021"),
        ("function main() I32 { 42 }", "E0021"),
        ("function main()", "E0021"),
        ("comptime answer();", "E0021"),
        ("function f() ~> unit { }", "E0021"),
        ("function main() ~> I32 { 42 }`", "E0021"),
        // Unclosed delimiter.
        ("function main() ~> I32 {", "E0022"),
        ("comptime { `{ }", "E0022"),
        ("comptime { `{ { }` }", "E0022"),
        ("function main(x) ~> I32 {}", "E0021"),
        // Syntax not supported yet.
        ("unsafe function f() ~> I32 { 0 }", "E0023"),
        ("unsafe extern \"C\" function f() ~> I32;", "E0023"),
        // An extern declaration without `unsafe`.
        ("extern function putchar(c: I32) ~> I32;", "E0052"),
    ];
    for (text, code) in cases {
        let diagnostics = diagnostics(text);
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected exactly one diagnostic for {text:?}, got {diagnostics:#?}");
        };
        assert_eq!(
            diagnostic.code().map(DiagnosticCode::as_str),
            Some(code),
            "{text:?}: {}",
            diagnostic.message()
        );
    }
}

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017,
/// Examples).
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

#[test]
fn valid_milestone_3a1_declarations_have_no_diagnostics() {
    // Decision 0017, §2, §3 and Grammar.
    for text in [
        FIRST_OUTPUT_PROGRAM,
        "function f(a: I32) ~> I32 { a }",
        "function f(a: I32,) ~> I32 { a }",
        "function f(a: I32, b: Unit, c: TokenSequence,) ~> I32 { a }",
        "function f(I32: I32) ~> I32 { 0 }",
        "function f(\n    a: I32, // first\n    b /* c */ : /* d */ I32,\n) ~> I32 { a }",
        "unsafe extern function exit(status: I32) ~> Unit;",
        "unsafe extern function f() ~> I32;\nunsafe extern function g(a: I32, b: I32,) ~> Unit;",
        "comptime { }\nunsafe extern function f() ~> I32;\nfunction main() ~> I32 { 0 }",
        "unsafe /* a */ extern /* b */ function /* c */ f /* d */ () ~> I32 /* e */ ;",
        "function unsafes() ~> I32 { 0 }\nfunction extern_() ~> I32 { 0 }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn extern_declaration_without_unsafe() {
    // Decision 0017, §3 and §11: `E0052` on `extern`, and the declaration
    // is parsed as if `unsafe` were present.
    let text = "extern function putchar(c: I32) ~> I32;";
    assert_single(
        text,
        "extern functions must be declared `unsafe`",
        0,
        "extern",
    );
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0052"));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not marked `unsafe`")
    );
    assert_eq!(
        diagnostic.help(),
        ["write `unsafe extern function putchar(…)`"]
    );
    // Without a name, the help names none.
    assert_eq!(
        diagnostics("extern function (c: I32) ~> I32;")[0].help(),
        ["write `unsafe extern function …(…)`"]
    );
    // The problem is reported separately from the header's first problem.
    let text = "extern function f(x) ~> I32;";
    let summaries: Vec<_> = diagnostics(text)
        .iter()
        .map(|diagnostic| summary(text, diagnostic))
        .collect();
    assert_eq!(
        summaries,
        [
            (
                "extern functions must be declared `unsafe`".to_owned(),
                (0, 6),
                "extern".to_owned()
            ),
            (
                "expected `:`, found `)`".to_owned(),
                (19, 20),
                ")".to_owned()
            ),
        ]
    );
}

#[test]
fn unsafe_functions() {
    // Decision 0017, §4 and §11: `E0023` on `function`, and the function is
    // parsed as if `unsafe` were absent.
    let text = "unsafe function f() ~> I32 { 0 }";
    assert_single(
        text,
        "unsafe functions are not supported yet",
        7,
        "function",
    );
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(
        diagnostic.help(),
        ["only extern functions can be unsafe: `unsafe extern function …;`"]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
    // The `unsafe` belongs to the function.
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_structure(file, text).unwrap();
    let function = parse.source_file().functions().next().unwrap();
    assert_eq!(function.name().unwrap().text(), "f");
    assert_eq!(u32::from(function.syntax().text_range().start()), 0);
    assert!(function.body().is_some());
}

#[test]
fn abi_names() {
    // Decision 0017, §3 and §11: `E0023` on the `"`; the name up to the
    // next `"` is skipped.
    let text = "unsafe extern \"C\" function putchar(c: I32) ~> I32;";
    assert_single(text, "ABI names are not supported yet", 14, "\"");
    let diagnostic = &diagnostics(text)[0];
    assert_eq!(diagnostic.help(), ["extern functions use the C ABI"]);
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not supported yet")
    );
    // It is the first problem of the header.
    assert_single(
        "unsafe extern \"C\" putchar(c: I32) I32;",
        "ABI names are not supported yet",
        14,
        "\"",
    );
    // An unterminated name ends before a `;`, `{`, `}` or declaration.
    assert_single(
        "unsafe extern \"C function f() ~> I32;\nfunction main() ~> I32 { 0 }",
        "ABI names are not supported yet",
        14,
        "\"",
    );
}

#[test]
fn unexpected_tokens_after_unsafe_and_extern() {
    // Decision 0017, Grammar and §11: `unsafe` must be followed by
    // `extern`, `extern` by `function`.
    assert_single(
        "unsafe putchar(c: I32) ~> I32;",
        "expected `extern`, found `putchar`",
        7,
        "putchar",
    );
    assert_single(
        "unsafe 42 function f() ~> I32;",
        "expected `extern`, found `42`",
        7,
        "42",
    );
    assert_single(
        "unsafe extern putchar(c: I32) ~> I32;",
        "expected `function`, found `putchar`",
        14,
        "putchar",
    );
    assert_single(
        "unsafe extern 42 function f() ~> I32;",
        "expected `function`, found `42`",
        14,
        "42",
    );
    // `unsafe` or `extern` alone at the end of the file: an empty label
    // after the keyword.
    assert_single("unsafe", "expected `extern`, found end of file", 6, "");
    assert_single(
        "unsafe extern",
        "expected `function`, found end of file",
        13,
        "",
    );
    // A `function` after `unsafe extern` belongs to the extern declaration,
    // even on the next line; other declarations end it early.
    assert_single(
        "unsafe extern\nfunction main() ~> I32 { 0 }",
        "expected `;`, found `{`",
        37,
        "{",
    );
    assert_single(
        "unsafe\ncomptime { }",
        "expected `extern`, found `comptime`",
        6,
        "",
    );
}

#[test]
fn body_after_an_extern_header() {
    // Decision 0017, §3 and §11: `E0021` on `{`; the braces and their
    // contents are skipped as one unit, and the next declaration is parsed.
    let text =
        "unsafe extern function f() ~> I32 { g(); { } `{ ) }` }\nfunction main() ~> I32 { 0 }";
    assert_single(text, "expected `;`, found `{`", 34, "{");
    assert_eq!(
        diagnostics(text)[0].help(),
        ["extern functions are declared without a body"]
    );
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_structure(file, text).unwrap();
    assert_eq!(parse.source_file().functions().count(), 1);
    assert_eq!(parse.source_file().extern_decls().count(), 1);
    // A `{` where an earlier item is expected ends the declaration as well.
    assert_single(
        "unsafe extern function f() { 0 }\nfunction main() ~> I32 { 0 }",
        "expected `~>`, found `{`",
        27,
        "{",
    );
    // An unclosed `{` extends to the end of the file.
    assert_single(
        "unsafe extern function f() ~> I32 {\nfunction main() ~> I32 { 0 }",
        "expected `;`, found `{`",
        34,
        "{",
    );
}

#[test]
fn missing_body_of_a_function() {
    // Decision 0017, §11, amended by decision 0033-core-library-and-prelude, §3: a top-level
    // function that ends in `;` is no syntax error (semantic analysis reports `E0081`), but a
    // missing `{` before another token still is.
    assert_eq!(
        diagnostics("function f() ~> I32;\nfunction main() ~> I32 { 0 }").len(),
        0
    );
    assert_single(
        "function f() ~> I32 0 }\nfunction main() ~> I32 { 0 }",
        "expected `{`, found `0`",
        20,
        "0",
    );
    // A missing `;` of an extern declaration.
    assert_single(
        "unsafe extern function f() ~> I32\nfunction main() ~> I32 { 0 }",
        "expected `;`, found `function`",
        33,
        "",
    );
}

#[test]
fn stray_tokens_name_every_declaration() {
    // Decision 0017, §11: the changed top-level message and its help, which
    // names `class` since Milestone 3b (decision 0020, §1).
    let diagnostic = &diagnostics("42")[0];
    assert_eq!(
        diagnostic.help(),
        [
            "a declaration starts with `function`, `unsafe extern function`, `class`, `comptime` \
             or an attribute `[[…]]`"
        ]
    );
    // Stray tokens end at `unsafe` and `extern`, which start declarations.
    assert_single(
        "42 43\nunsafe extern function f() ~> I32;",
        "expected a declaration, found `42`",
        0,
        "42",
    );
    let messages: Vec<_> = diagnostics("42 43\nextern function f() ~> I32;")
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(
        messages,
        [
            "expected a declaration, found `42`",
            "extern functions must be declared `unsafe`"
        ]
    );
}

#[test]
fn parameter_lists() {
    // Decision 0017, §2 and §11: one problem per parameter list, reported
    // separately from the rest of the header; an erroneous parameter is
    // skipped up to the next `,` or `)`.
    assert_single(
        "function f(x I32) ~> I32 { 0 }",
        "expected `:`, found `I32`",
        13,
        "I32",
    );
    assert_single(
        "function f(x: ) ~> I32 { 0 }",
        "expected a type name, found `)`",
        14,
        ")",
    );
    assert_single(
        "function f(x: 42, y: ) ~> I32 { 0 }",
        "expected a type name, found `42`",
        14,
        "42",
    );
    assert_single(
        "function f(x: I32 y: I32) ~> I32 { 0 }",
        "expected `,` or `)`, found `y`",
        18,
        "y",
    );
    assert_single(
        "function f(42, x: I32) ~> I32 { 0 }",
        "expected a parameter or `)`, found `42`",
        11,
        "42",
    );
    assert_single(
        "function f(x: I32, : I32) ~> I32 { 0 }",
        "expected a parameter or `)`, found `:`",
        19,
        ":",
    );
    // A type position with an argument group is no error since Milestone 3b
    // (decision 0020, Grammar); a `::` where `:` is expected is (§8).
    assert_eq!(
        diagnostics("function f(x: g(a, b), y: I32) ~> I32 { 0 }"),
        []
    );
    assert_single(
        "function f(x::I32) ~> I32 { 0 }",
        "expected `:`, found `::`",
        12,
        "::",
    );
    assert_single(
        "unsafe extern function f(c) ~> I32;",
        "expected `:`, found `)`",
        26,
        ")",
    );
    // `unit` is not a type name.
    let diagnostic = &diagnostics("function f(x: unit) ~> I32 { 0 }")[0];
    assert_eq!(diagnostic.message(), "expected a type name, found `unit`");
    assert_eq!(diagnostic.help(), ["the unit type is written `Unit`"]);
    // Without a `)`, only the missing `)` is reported (decision 0005, §10).
    assert_single(
        "function f(x: I32 ~> I32 { 0 }",
        "expected `)`, found `{`",
        25,
        "{",
    );
    assert_single(
        "unsafe extern function f(c: I32 ~> I32;",
        "expected `)`, found `;`",
        38,
        ";",
    );
}

#[test]
fn parameters_have_nodes() {
    let text = "function f(a: I32, /* c */ b: Unit,) ~> I32 { a }";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_structure(file, text).unwrap();
    let function = parse.source_file().functions().next().unwrap();
    let parameters: Vec<_> = function
        .parameter_list()
        .unwrap()
        .parameters()
        .map(|parameter| {
            (
                parameter.name().unwrap().text().to_owned(),
                parameter.colon().unwrap().text().to_owned(),
                parameter
                    .type_name()
                    .unwrap()
                    .ident()
                    .unwrap()
                    .text()
                    .to_owned(),
            )
        })
        .collect();
    assert_eq!(
        parameters,
        [
            ("a".to_owned(), ":".to_owned(), "I32".to_owned()),
            ("b".to_owned(), ":".to_owned(), "Unit".to_owned()),
        ]
    );
}

#[test]
fn operators_and_parentheses_in_type_positions() {
    // Decision 0032, §15: an operator or `(` at the top of a type position is
    // `E0023`, whatever the environment.
    let operators = "operators in type positions are not supported yet";
    assert_single("function f() ~> I32 + 1 { 42 }", operators, 20, "+");
    assert_single("class C { x: -I32; }", operators, 13, "-");
    assert_single("function f(x: *I32) ~> I32 { 42 }", operators, 14, "*");
    assert_single(
        "class C { x: (I32); }",
        "parenthesized types are not supported yet",
        13,
        "(",
    );
    for text in ["function f() ~> I32 + 1 { 42 }", "class C { x: (I32); }"] {
        let diagnostic = &diagnostics(text)[0];
        assert_eq!(
            diagnostic.code().map(DiagnosticCode::as_str),
            Some("E0023"),
            "{text:?}"
        );
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some("not supported yet")
        );
    }
}
