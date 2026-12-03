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
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n",
        // Body contents are not checked by the structural parser.
        "function main() ~> I32 { 1 + 2; ( }",
    ] {
        assert_eq!(diagnostics(text), [], "{text:?}");
    }
}

#[test]
fn stray_tokens_outside_functions() {
    assert_single(
        "function a() ~> I32 { 1 }\n+ 1 } ) x\nfunction b() ~> I32 { 2 }",
        "expected `function`, found `+`",
        26,
        "+",
    );
    assert_single("42", "expected `function`, found `42`", 0, "42");
    assert_single("`", "expected `function`, found `` ` ``", 0, "`");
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
    assert_single(
        "function comptime() ~> I32 { 3 }",
        "expected a function name, found `comptime`",
        9,
        "comptime",
    );
    assert_single(
        "comptime let x = 1;",
        "expected `function`, found `comptime`",
        0,
        "comptime",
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
                "expected `function`, found `+`".to_owned(),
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
            "expected `function`, found `+`",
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
        // Unclosed delimiter.
        ("function main() ~> I32 {", "E0022"),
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
