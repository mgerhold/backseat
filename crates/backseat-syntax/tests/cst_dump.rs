//! Snapshot tests of the structural CST dump: each input is parsed by the
//! structural parser alone (`parse_structure`), and its CST dump together
//! with its diagnostics is compared with a reviewed `insta`
//! snapshot in `tests/snapshots/`. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::SourceMap;
use backseat_syntax::parse_structure;

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The first reference program of Milestone 3a, `examples/inject-answer.bs`
/// (decision 0016, Examples).
const INJECT_ANSWER_PROGRAM: &str = include_str!("../../../examples/inject-answer.bs");

/// The second reference program of Milestone 3a, `examples/inject-helper.bs`
/// (decision 0016, Examples).
const INJECT_HELPER_PROGRAM: &str = include_str!("../../../examples/inject-helper.bs");

/// The reference program of Milestone 3a.1 (decision 0017, Examples;
/// `examples/hi.bs` once #255 adds it).
const FIRST_OUTPUT_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
";

/// The example `pick` of decision 0017 (Examples): parameters at runtime
/// and at compile time.
const PICK_PROGRAM: &str = "function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
";

/// The example `print` of decision 0017 (Examples): a helper with a
/// parameter.
const PRINT_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
";

/// Parses `text` and renders its CST dump, followed by its diagnostics
/// (message, primary label range and text, label text, help texts).
fn render(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_structure(file, text).unwrap();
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

#[test]
fn reference_program() {
    insta::assert_snapshot!(render(REFERENCE_PROGRAM));
}

#[test]
fn empty_file() {
    insta::assert_snapshot!(render(""));
}

#[test]
fn only_trivia() {
    insta::assert_snapshot!(render("  // comment\n/* block */\r\n"));
}

#[test]
fn comments_everywhere() {
    let text = "// leading\n\
                function/* a */answer/* b */(/* c */)/* d */~>/* e */I32/* f */{/* g */42/* h */}// i\n\
                /* between */\n\
                function main() ~> I32 { // after brace\n    answer() // trailing\n} /* end */";
    insta::assert_snapshot!(render(text));
}

#[test]
fn empty_body() {
    insta::assert_snapshot!(render("function main() ~> I32 {}"));
}

#[test]
fn nested_braces_in_body() {
    insta::assert_snapshot!(render("function main() ~> I32 { { ( } } x"));
}

#[test]
fn missing_closing_brace_before_next_function() {
    // The token group extends over the next function, counting only braces
    // (decision 0005, §10).
    let text = "function answer() ~> I32 {\n    42\n\nfunction main() ~> I32 {\n    answer()\n}\n";
    insta::assert_snapshot!(render(text));
}

#[test]
fn unterminated_block() {
    insta::assert_snapshot!(render("function main() ~> I32 {\n    answer(\n"));
}

#[test]
fn missing_arrow() {
    insta::assert_snapshot!(render("function main() I32 {\n    42\n}\n"));
}

#[test]
fn missing_return_type() {
    insta::assert_snapshot!(render("function main() ~> {\n    42\n}\n"));
}

#[test]
fn missing_arrow_and_return_type() {
    insta::assert_snapshot!(render("function main() {\n    42\n}\n"));
}

#[test]
fn missing_name() {
    insta::assert_snapshot!(render("function () ~> I32 { 42 }"));
}

#[test]
fn tokens_in_parameter_list() {
    insta::assert_snapshot!(render("function main(x, y: I32) ~> I32 { 42 }"));
}

#[test]
fn unclosed_parameter_list() {
    insta::assert_snapshot!(render("function main(x ~> I32 { 42 }"));
}

#[test]
fn stray_tokens_between_functions() {
    let text = "function a() ~> I32 { 1 }\n+ 1 }\nfunction b() ~> I32 { 2 }\n";
    insta::assert_snapshot!(render(text));
}

#[test]
fn stray_tokens_at_start_and_end() {
    insta::assert_snapshot!(render("let x\nfunction main() ~> I32 { 42 }\n} )"));
}

#[test]
fn unexpected_token_in_header() {
    insta::assert_snapshot!(render("function main() ~> I32 + 1 { 42 }"));
}

#[test]
fn header_ended_by_closing_brace() {
    insta::assert_snapshot!(render(
        "function main() ~> I32 42 }\nfunction b() ~> I32 { 2 }"
    ));
}

#[test]
fn header_ended_by_next_function() {
    insta::assert_snapshot!(render("function main(\nfunction b() ~> I32 { 2 }"));
}

#[test]
fn header_ended_by_end_of_file() {
    insta::assert_snapshot!(render("function main() ~> // no type yet\n"));
}

#[test]
fn lexical_errors_in_header() {
    insta::assert_snapshot!(render(
        "function main€() ~> I32 { 0x }\nfunction ma€in() ~> I32 {}"
    ));
}

#[test]
fn inject_answer_reference_program() {
    insta::assert_snapshot!(render(INJECT_ANSWER_PROGRAM));
}

#[test]
fn inject_helper_reference_program() {
    insta::assert_snapshot!(render(INJECT_HELPER_PROGRAM));
}

#[test]
fn compile_time_blocks_between_functions() {
    // Decision 0013, §1: trivia between `comptime` and `{` belongs to the
    // block, trivia around it to the file.
    insta::assert_snapshot!(render(
        "// before\ncomptime /* c */ { f(); }\nfunction f() ~> Unit { }\ncomptime {}\n"
    ));
}

#[test]
fn compile_time_keyword_without_a_block() {
    insta::assert_snapshot!(render(
        "comptime answer();\ncomptime let x = 1;\nfunction main() ~> I32 { 0 }\ncomptime"
    ));
}

#[test]
fn compile_time_keyword_in_a_function_header() {
    insta::assert_snapshot!(render("function main( comptime { }"));
}

#[test]
fn unclosed_compile_time_block() {
    insta::assert_snapshot!(render("comptime {\n    f();\n"));
}

#[test]
fn token_sequence_delimiters() {
    // Decision 0016, §1: the structural parser matches both kinds; the
    // contents stay tokens of the group.
    insta::assert_snapshot!(render(
        "comptime { inject(`{ function f() ~> I32 { `{ x }` } }`); }"
    ));
}

#[test]
fn unclosed_token_sequence() {
    insta::assert_snapshot!(render(
        "comptime { inject(`{ function f() ~> I32 { 1 } ); }\nfunction main() ~> I32 { 0 }"
    ));
}

#[test]
fn brace_closed_by_a_token_sequence_closer() {
    insta::assert_snapshot!(render(
        "comptime { inject(`{ function f() ~> I32 { 42 }`); }"
    ));
}

#[test]
fn token_sequence_closer_without_a_literal() {
    insta::assert_snapshot!(render(
        "function main() ~> I32 { 42 }`\nfunction f() ~> I32 { 1 }"
    ));
}

#[test]
fn token_sequence_at_the_top_level() {
    insta::assert_snapshot!(render(
        "`{ function f() ~> I32 { 1 } }`\nfunction main() ~> I32 { 0 }"
    ));
}

#[test]
fn first_output_reference_program() {
    insta::assert_snapshot!(render(FIRST_OUTPUT_PROGRAM));
}

#[test]
fn parameters_example() {
    insta::assert_snapshot!(render(PICK_PROGRAM));
}

#[test]
fn helper_with_a_parameter_example() {
    insta::assert_snapshot!(render(PRINT_PROGRAM));
}

#[test]
fn erroneous_parameter_lists() {
    insta::assert_snapshot!(render(
        "function f(,) ~> I32 { 0 }\nfunction g(a: I32,, b) ~> I32 { 0 }\n\
         function h(x I32, y: 42 z, w: g(1, 2)) ~> I32 { 0 }\nfunction i(a: I32 ~> I32 { 0 }"
    ));
}

#[test]
fn erroneous_extern_declarations() {
    insta::assert_snapshot!(render(
        "extern function putchar(c: I32) ~> I32;\n\
         unsafe function f() ~> I32 { 0 }\n\
         unsafe extern \"C\" function g() ~> I32;\n\
         unsafe extern function h() ~> I32 { 0 }\n\
         unsafe 42 function i() ~> I32;\n\
         function j() ~> I32;\n\
         unsafe extern function k() ~> I32"
    ));
}
