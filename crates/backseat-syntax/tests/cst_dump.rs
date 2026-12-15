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

/// The first reference program of Milestone 3a (#189), with the spellings
/// of decisions 0013 and 0016.
const INJECT_ANSWER_PROGRAM: &str = "function main() ~> I32 {
    answer()
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}
";

/// The second reference program of Milestone 3a (#189), with the spellings
/// of decisions 0013 and 0016.
const INJECT_HELPER_PROGRAM: &str = "function emit() ~> Unit {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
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
