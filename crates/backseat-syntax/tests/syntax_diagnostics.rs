//! One test per syntax diagnostic of the structural parser: each checks the
//! message, the primary label position and that the error produces exactly
//! one diagnostic. Further tests check how diagnostics are suppressed to
//! avoid cascades and how lexical and syntax diagnostics are combined.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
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
    // Decision 0013, §7: the message names both declarations.
    assert_single(
        "function a() ~> I32 { 1 }\n+ 1 } ) x\nfunction b() ~> I32 { 2 }",
        "expected `function` or `comptime`, found `+`",
        26,
        "+",
    );
    assert_single(
        "42",
        "expected `function` or `comptime`, found `42`",
        0,
        "42",
    );
    assert_single(
        "`",
        "expected `function` or `comptime`, found `` ` ``",
        0,
        "`",
    );
    // The stray tokens end at the next `comptime` keyword.
    assert_single(
        "42 43\ncomptime { }",
        "expected `function` or `comptime`, found `42`",
        0,
        "42",
    );
    assert_eq!(
        diagnostics("42")[0].primary_label().unwrap().message(),
        Some("expected `function` or `comptime`")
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
    assert_single(
        text,
        "expected `function` or `comptime`, found `` `{ ``",
        0,
        "`{",
    );
    // In a header and a parameter list, too.
    assert_single(
        "function main() `{ function }` ~> I32 { 0 }",
        "expected `~>`, found `` `{ ``",
        16,
        "`{",
    );
    assert_single(
        "function main(`{ ) function }`) ~> I32 { 0 }",
        "parameters are not supported yet",
        14,
        "`{ ) function }`",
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
    assert_single(
        "function main(x: I32) ~> I32 { 42 }",
        "parameters are not supported yet",
        14,
        "x: I32",
    );
    assert_single(
        "function main(,) ~> I32 { 42 }",
        "parameters are not supported yet",
        14,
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
        "function main() ~> I32 + 1 { 42 }",
        "expected `{`, found `+`",
        23,
        "+",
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
                "parameters are not supported yet".to_owned(),
                (14, 15),
                "x".to_owned()
            ),
            (
                "expected `~>`, found `I32`".to_owned(),
                (17, 20),
                "I32".to_owned()
            ),
            (
                "expected `function` or `comptime`, found `+`".to_owned(),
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
            "expected `function` or `comptime`, found `+`",
            "missing digits after `0x`",
            "unterminated block comment",
        ]
    );
}

#[test]
fn help_texts() {
    let help = |text: &str| diagnostics(text)[0].help().to_vec();
    assert_eq!(
        help("function main(x) ~> I32 {}"),
        ["Milestone 1 supports only functions without parameters: `()`"]
    );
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
        // Syntax not supported yet.
        ("function main(x) ~> I32 {}", "E0023"),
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
