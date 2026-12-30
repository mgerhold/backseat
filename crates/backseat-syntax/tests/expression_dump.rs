//! Snapshot tests of the full CST dump: each input is parsed by both stages
//! (`parse`, with the empty operator environment, or with a test environment
//! for operators), and its CST dump together
//! with its diagnostics is compared with a reviewed `insta` snapshot in
//! `tests/snapshots/`. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::SourceMap;
use backseat_syntax::{Associativity, OperatorEnvironment, Parse, parse, parse_with_environment};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The first reference program of Milestone 2, `examples/comptime-answer.bs`
/// (decision 0009).
const COMPTIME_ANSWER_PROGRAM: &str = include_str!("../../../examples/comptime-answer.bs");

/// The second reference program of Milestone 2, `examples/comptime-let.bs`
/// (decision 0009).
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The first reference program of Milestone 3a, `examples/inject-answer.bs`
/// (decision 0016, Examples).
const INJECT_ANSWER_PROGRAM: &str = include_str!("../../../examples/inject-answer.bs");

/// The second reference program of Milestone 3a, `examples/inject-helper.bs`
/// (decision 0016, Examples).
const INJECT_HELPER_PROGRAM: &str = include_str!("../../../examples/inject-helper.bs");

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017,
/// Examples).
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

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

/// Renders the CST dump of `parse`, the result of parsing `text` in
/// `sources`, followed by its diagnostics (message, primary label range and
/// text, label text, secondary labels, help texts).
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
        for label in diagnostic.secondary_labels() {
            let range = label.span().range();
            writeln!(
                output,
                "  secondary: {} @ {}..{} {:?}",
                label.message(),
                u32::from(range.start()),
                u32::from(range.end()),
                sources.resolve(label.span()).unwrap()
            )
            .unwrap();
        }
        for help in diagnostic.help() {
            writeln!(output, "  help: {help}").unwrap();
        }
    }
    output
}

/// Parses `text` with the empty environment and renders the result.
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

/// An environment with the groups `Pipeline < Additive < Multiplicative <
/// Negation` of decision 0032 (Examples): the left-associative infix
/// operators `|>`, `+`, `-` and `*` and the prefix operator `-`.
fn operators() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let pipeline = environment.add_group("Pipeline");
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    environment.add_relation(additive, pipeline).unwrap();
    environment.add_relation(multiplicative, additive).unwrap();
    environment.add_relation(negation, multiplicative).unwrap();
    environment.add_infix("|>", pipeline, Associativity::Left);
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("-", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_prefix("-", negation);
    environment
}

/// Parses the body `body` of a function `main` with [`operators`] and
/// renders the result.
fn render_operators(body: &str) -> String {
    let text = format!("function main() ~> I32 {{ {body} }}");
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", &text).unwrap();
    let parse = parse_with_environment(file, &text, &operators()).unwrap();
    render_parse(&sources, &text, &parse)
}

#[test]
fn operator_applications() {
    // Decision 0032, §12 and §18: `InfixExpr`, `PrefixExpr` and `ParenExpr`.
    insta::assert_snapshot!(render_operators("-a * (b + c) - d |> f(x)"));
}

#[test]
fn operators_that_need_parentheses() {
    // Decision 0032, §8: `E0079`; the rest of the body is skipped.
    let mut environment = operators();
    let mixing = environment.add_group("Mixing");
    environment.add_infix("%%", mixing, Associativity::Left);
    let text = "function main() ~> I32 { a + b %% c 1 2 }";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_with_environment(file, text, &environment).unwrap();
    insta::assert_snapshot!(render_parse(&sources, text, &parse));
}

#[test]
fn missing_right_operand() {
    insta::assert_snapshot!(render_operators("f(1 +, 2)"));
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

#[test]
fn comptime_answer_reference_program() {
    insta::assert_snapshot!(render(COMPTIME_ANSWER_PROGRAM));
}

#[test]
fn comptime_let_reference_program() {
    insta::assert_snapshot!(render(COMPTIME_LET_PROGRAM));
}

#[test]
fn shadowing_binding() {
    // Decision 0009, examples: valid syntax; shadowing is semantic.
    insta::assert_snapshot!(render(
        "function main() ~> I32 {\n    comptime let answer = answer();\n    comptime let answer = answer;\n    comptime answer\n}\n"
    ));
}

#[test]
fn comptime_operand_is_the_whole_expression() {
    // Decision 0009, §4: `comptime` has the lowest precedence.
    insta::assert_snapshot!(render_body("comptime f()()"));
}

#[test]
fn comptime_in_argument() {
    insta::assert_snapshot!(render_body("f(comptime g(), comptime 1,)"));
}

#[test]
fn only_statements() {
    // Decision 0009, §3: valid syntax; the missing tail expression is a
    // semantic error.
    insta::assert_snapshot!(render_body("comptime let x = 1; comptime let y = x;"));
}

#[test]
fn nested_comptime() {
    // The example of decision 0009: `E0037` on the inner `comptime`, with a
    // secondary label on the `comptime` of the statement.
    insta::assert_snapshot!(render(
        "function main() ~> I32 {\n    comptime let value = comptime answer();\n    comptime value\n}\n"
    ));
}

#[test]
fn nested_comptime_in_operand() {
    insta::assert_snapshot!(render_body("comptime f(comptime comptime g())"));
}

#[test]
fn runtime_let() {
    insta::assert_snapshot!(render_body("let value = 42; value"));
}

#[test]
fn compile_time_block() {
    insta::assert_snapshot!(render_body("comptime { answer() }"));
}

#[test]
fn comptime_let_without_name() {
    insta::assert_snapshot!(render_body("comptime let = answer(); 1"));
}

#[test]
fn comptime_let_without_eq() {
    insta::assert_snapshot!(render_body("comptime let value 42; 1"));
}

#[test]
fn comptime_let_with_type_annotation() {
    // Decision 0009, §3: no type annotations.
    insta::assert_snapshot!(render_body("comptime let value: I32 = 42; comptime value"));
}

#[test]
fn comptime_let_without_initializer() {
    insta::assert_snapshot!(render_body("comptime let value = ; 1"));
}

#[test]
fn comptime_let_without_semicolon() {
    // The example of decision 0009: the label is on the next statement's
    // `comptime`, and the statement ends before it.
    insta::assert_snapshot!(render(
        "function main() ~> I32 {\n    comptime let value = answer()\n    comptime value\n}\n"
    ));
}

#[test]
fn comptime_let_at_the_end_of_the_body() {
    insta::assert_snapshot!(render_body("comptime let value = 1"));
}

#[test]
fn comptime_let_inside_an_expression() {
    // Decision 0009, §5: an unexpected token, not a nested `comptime`.
    insta::assert_snapshot!(render_body("comptime let x = comptime let y = 1; 2;"));
}

#[test]
fn semicolon_after_statements() {
    insta::assert_snapshot!(render_body("comptime let x = 1; x;"));
}

#[test]
fn statement_after_the_tail_expression() {
    insta::assert_snapshot!(render_body("1 comptime let x = 1;"));
}

#[test]
fn comptime_without_operand() {
    insta::assert_snapshot!(render_body("f(comptime) comptime"));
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
fn compile_time_block_with_a_discarded_tail() {
    // The example of decision 0013: statements and a tail in a block.
    insta::assert_snapshot!(render(
        "function answer() ~> I32 {\n    42\n}\n\ncomptime {\n    answer();\n    answer()\n}\n"
    ));
}

#[test]
fn expression_statements_in_a_body() {
    // The example of decision 0013: statements in any order.
    insta::assert_snapshot!(render(
        "function nothing() ~> Unit {\n    unit\n}\n\nfunction main() ~> I32 {\n    nothing();\n    comptime let value = 42;\n    nothing();\n    comptime value\n}\n"
    ));
}

#[test]
fn comptime_expression_statement() {
    insta::assert_snapshot!(render_body("comptime f(); 0"));
}

#[test]
fn empty_statement_in_a_block() {
    insta::assert_snapshot!(render("comptime { f();; }"));
}

#[test]
fn binding_in_a_block() {
    insta::assert_snapshot!(render("comptime {\n    comptime let x = answer();\n}\n"));
}

#[test]
fn nested_comptime_in_a_block() {
    insta::assert_snapshot!(render("comptime { comptime answer(); }"));
}

#[test]
fn token_sequence_with_trivia_and_nested_literals() {
    insta::assert_snapshot!(render_body("f(`{ /* }` */ `{ x }` // }`\n }`, `{}`)"));
}

#[test]
fn unclosed_token_sequence_in_a_block() {
    insta::assert_snapshot!(render(
        "comptime { inject(`{ function f() ~> I32 { 1 } ); }"
    ));
}

#[test]
fn token_sequence_after_an_expression() {
    insta::assert_snapshot!(render_body("f() `{ x }`"));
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
fn unsafe_blocks_in_every_expression_position() {
    insta::assert_snapshot!(render(
        "function main() ~> I32 {\n    unsafe { f(); };\n    comptime let x = unsafe { g() };\n    \
         f(unsafe { 1 }, comptime unsafe { 2 })\n}\ncomptime { unsafe { h(); } }"
    ));
}

#[test]
fn erroneous_unsafe_blocks() {
    // `a` is valid since #510: an unsafe block is a primary, so `unsafe { f }()` is a call.
    insta::assert_snapshot!(render(
        "function a() ~> I32 { unsafe { f }() }\nfunction b() ~> I32 { unsafe putchar(72) }\n\
         function c() ~> I32 { unsafe { comptime let x = 1; x } 0 }\n\
         function d() ~> I32 { unsafe { f(); } 0 }\nfunction e() ~> I32 { unsafe }"
    ));
}
