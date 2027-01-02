//! Tests of `backseat dump` that run the built executable.
//!
//! Every test works in a fresh temporary directory, which is the working directory of the
//! executable, and passes the source file by a relative path, so diagnostics and the LLVM module
//! name are stable. The tests of the compile-time examples instead pass the example's absolute
//! path in `examples/`, so the examples themselves are tested, not copies; their workspace stays
//! empty. `NO_COLOR` is removed from the environment of every child process. The snapshots of
//! the reference program's dumps are behavior: review every change by hand.
#![cfg(test)]

use std::fmt::Write as _;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The absolute path of the first Milestone 2 reference program `examples/comptime-answer.bs`.
const COMPTIME_ANSWER_EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/comptime-answer.bs"
);

/// The absolute path of the second Milestone 2 reference program `examples/comptime-let.bs`, with
/// a `comptime let`.
const COMPTIME_LET_EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/comptime-let.bs"
);

/// The absolute path of the first Milestone 3a reference program `examples/inject-answer.bs`
/// (decision 0016-token-sequences-and-inject, Examples): a compile-time block injects `answer`,
/// which `main` calls.
const INJECT_ANSWER_EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/inject-answer.bs"
);

/// The absolute path of the Milestone 4 reference program, the project `examples/operators/`
/// (decision 0031-milestone-4-plan, §15).
const OPERATORS_EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/operators");

/// A program with a committed block, a block that injects `helper` and is rolled back because
/// its read of `PORT` is denied (the CLI grants nothing), and a block that is not performed
/// because its body has an error.
const BLOCK_OUTCOMES_PROGRAM: &str = "\
comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

comptime {
    inject(`{ function helper() ~> I32 { 1 } }`);
    read_env(`{ PORT }`);
}

comptime {
    missing();
}

function main() ~> I32 {
    answer()
}
";

/// A program with compile-time code, a failed evaluation (endless recursion) and a semantic
/// error.
const COMPTIME_ERRORS_PROGRAM: &str = "function f() ~> I32 {\n    f()\n}\n\n\
     function main() ~> I32 {\n    comptime let value = f();\n    comptime missing()\n}\n";

/// A program with a syntax error and a semantic error.
const INVALID_PROGRAM: &str =
    "function answer() I32 { 42 }\nfunction main() ~> I32 { missing() }\n";

/// A program with a lexical error (`042`), a syntax error (missing `~>`) and a semantic error
/// (`missing`).
const MIXED_ERRORS_PROGRAM: &str =
    "function answer() I32 { 042 }\nfunction main() ~> I32 { missing() }\n";

/// A program whose only error is semantic: an unresolved name.
const SEMANTIC_ERROR_PROGRAM: &str = "function main() ~> I32 { missing() }\n";

/// The message of the lexical error in [`MIXED_ERRORS_PROGRAM`].
const LEXICAL_ERROR: &str = "leading zeros are not allowed in decimal literals";

/// The message of the syntax error in [`MIXED_ERRORS_PROGRAM`].
const SYNTAX_ERROR: &str = "expected `~>`";

/// The message of the semantic error in [`MIXED_ERRORS_PROGRAM`].
const SEMANTIC_ERROR: &str = "cannot find `missing`";

/// Every stage of `backseat dump`.
const STAGES: [&str; 5] = ["tokens", "cst", "ast", "bir", "llvm-ir"];

/// Exit status for compile errors and I/O errors.
const EXIT_FAILURE: i32 = 1;

/// Exit status for an invalid command line.
const EXIT_USAGE: i32 = 2;

/// The summary that ends the diagnostics of [`INVALID_PROGRAM`].
const INVALID_SUMMARY: &str = "\nError: could not compile `invalid.bs` due to 2 errors\n";

/// A temporary working directory, empty or with one source file.
struct Workspace {
    /// The directory; removed when the workspace is dropped.
    dir: TempDir,
}

impl Workspace {
    /// Creates an empty workspace.
    fn empty() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    /// Creates a workspace with the source file `name` containing `text`.
    fn with_file(name: &str, text: &str) -> Self {
        let workspace = Self::empty();
        std::fs::write(workspace.dir.path().join(name), text).unwrap();
        workspace
    }

    /// The names of the files in the workspace, sorted.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// A command that runs `backseat` with `args` in the workspace, with `NO_COLOR` removed
    /// from its environment.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_backseat"));
        command
            .args(args)
            .current_dir(self.dir.path())
            .env_remove("NO_COLOR")
            .stdin(Stdio::null());
        command
    }

    /// Runs `backseat` with `args` in the workspace (see [`command`](Self::command)).
    fn backseat(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}

/// Runs `backseat dump <args> <example>` in an empty workspace on `example`, an absolute path,
/// asserts that it succeeded with nothing on stderr and wrote no file, and returns stdout.
fn dump_example(example: &str, args: &[&str]) -> String {
    let workspace = Workspace::empty();
    let mut command = vec!["dump"];
    command.extend_from_slice(args);
    command.push(example);
    let output = workspace.backseat(&command);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "", "{args:?}");
    let files = workspace.files();
    assert!(files.is_empty(), "dump must not write files: {files:?}");
    stdout(&output)
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Runs `backseat dump <stage> answer.bs` on the reference program, asserts that it succeeded
/// with nothing on stderr and returns stdout.
fn dump_reference_program(stage: &str) -> String {
    dump_program("answer.bs", REFERENCE_PROGRAM, &[stage])
}

/// Runs `backseat dump <args> <name>` on the file `name` containing `text`, asserts that it
/// succeeded with nothing on stderr and wrote no file, and returns stdout.
fn dump_program(name: &str, text: &str, args: &[&str]) -> String {
    let workspace = Workspace::with_file(name, text);
    let mut command = vec!["dump"];
    command.extend_from_slice(args);
    command.push(name);
    let output = workspace.backseat(&command);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "", "{args:?}");
    assert_eq!(workspace.files(), [name], "dump must not write files");
    stdout(&output)
}

#[test]
fn dumps_tokens_of_reference_program() {
    insta::assert_snapshot!(dump_reference_program("tokens"));
}

#[test]
fn dumps_a_run_as_one_token() {
    // Decision 0032, §1: a maximal run of run characters is one `Punct` token. The token dump
    // succeeds, since the run is no lexical error.
    let dump = dump_program("run.bs", "a1 <> b\n", &["tokens"]);
    assert!(dump.contains("Punct@3..5 \"<>\"\n"), "{dump}");
}

/// A program with grouping parentheses (decision 0032, §11).
const PARENTHESES_PROGRAM: &str = "function main() ~> I32 {\n    ((main))((comptime 42))\n}\n";

#[test]
fn dumps_cst_of_parentheses() {
    insta::assert_snapshot!(dump_program("parens.bs", PARENTHESES_PROGRAM, &["cst"]));
}

#[test]
fn dumps_ast_of_parentheses() {
    insta::assert_snapshot!(dump_program("parens.bs", PARENTHESES_PROGRAM, &["ast"]));
}

/// A file with the prelude directive, an operator import and the declarations of decision 0032
/// (Examples, "Declarations"), with a local `Additive` (decision 0032, §18; decision 0033, §8,
/// §10).
const GRAMMAR_PROGRAM: &str = "prelude = false;

import digits::operator <>;

precedence Additive;

export precedence Joining above Additive below Multiplicative;

export infix operator <> (Joining, left) = join;

prefix operator - (core::Negation) = digits::negate;

function main() ~> I32 {
    0
}
";

#[test]
fn dumps_cst_of_grammar_declarations() {
    insta::assert_snapshot!(dump_program("grammar.bs", GRAMMAR_PROGRAM, &["cst"]));
}

#[test]
fn dumps_ast_of_grammar_declarations() {
    insta::assert_snapshot!(dump_program("grammar.bs", GRAMMAR_PROGRAM, &["ast"]));
}

/// A program with an operator whose transformer expands each use into a call (decision 0034,
/// §13).
const EXPANSION_PROGRAM: &str = "precedence Joining;

infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ combine($(lhs), $(rhs)) }`
}

function combine(lhs: I32, rhs: I32) ~> I32 {
    rhs
}

function main() ~> I32 {
    1 <> 2 <> 3
}
";

#[test]
fn dumps_ast_of_operator_uses_unexpanded() {
    // `dump ast` shows the uses as written; the expansions are no part of it.
    let dump = dump_program("expansion.bs", EXPANSION_PROGRAM, &["ast"]);
    assert!(!dump.contains("call"), "{dump}");
    insta::assert_snapshot!(dump);
}

#[test]
fn dumps_bir_of_operator_uses_with_their_expansions() {
    // `dump bir` shows the checked expansions: the calls of `combine`.
    insta::assert_snapshot!(dump_program("expansion.bs", EXPANSION_PROGRAM, &["bir"]));
}

#[test]
fn dumps_bir_with_comptime_units_of_operator_uses() {
    // The transformer is among the functions called at compile time, but its runs are no
    // units (decision 0034, §13).
    let dump = dump_program("expansion.bs", EXPANSION_PROGRAM, &["bir", "--comptime"]);
    assert!(!dump.contains("<>@"), "{dump}");
    insta::assert_snapshot!(dump);
}

/// A program with `core`'s arithmetic and pipeline (decision 0033, §4): `double` is reached
/// at runtime, and `main` adds, negates and pipes.
const ARITHMETIC_PROGRAM: &str = "function double(x: I32) ~> I32 {
    x * 2
}

function main() ~> I32 {
    1 + -2 |> double
}
";

#[test]
fn dumps_ast_of_cores_operators_as_written() {
    // `dump ast` shows the written operators (decision 0034, §13), not the intrinsic calls.
    let dump = dump_program("arithmetic.bs", ARITHMETIC_PROGRAM, &["ast"]);
    assert!(!dump.contains("add_i32"), "{dump}");
    insta::assert_snapshot!(dump);
}

#[test]
fn dumps_bir_of_cores_arithmetic_with_the_intrinsic_calls() {
    // `dump bir` shows the checked expansions: the calls of the arithmetic intrinsics and of
    // `double` (decision 0033, §5; decision 0034, §13). The transformers are not lowered.
    let dump = dump_program("arithmetic.bs", ARITHMETIC_PROGRAM, &["bir"]);
    for call in [
        "intrinsic add_i32(",
        "intrinsic neg_i32(",
        "intrinsic mul_i32(",
    ] {
        assert!(dump.contains(call), "{call}: {dump}");
    }
    assert!(!dump.contains("core::"), "{dump}");
    insta::assert_snapshot!(dump);
}

#[test]
fn dumps_bir_with_comptime_units_lists_the_transformers_of_core_that_ran() {
    // `core::add`, `core::negate`, `core::multiply` and `core::pipe` ran, so they are among the
    // functions called at compile time; `core::subtract` did not (decision 0033, §14).
    let dump = dump_program("arithmetic.bs", ARITHMETIC_PROGRAM, &["bir", "--comptime"]);
    for transformer in [
        "core::add(",
        "core::pipe(",
        "core::negate(",
        "core::multiply(",
    ] {
        assert!(dump.contains(transformer), "{transformer}: {dump}");
    }
    assert!(!dump.contains("core::subtract("), "{dump}");
    insta::assert_snapshot!(dump);
}

#[test]
fn dumps_bir_with_comptime_units_lists_an_injected_function_called_during_construction() {
    // Regression test: while the program is constructed, BIR function IDs are arena indices,
    // and `core`'s functions lie between the written and the injected ones; the call of the
    // injected `seen` was recorded by such an ID and missing from the section of functions
    // called at compile time (decision 0033, §14).
    let dump = dump_program(
        "seen.bs",
        "comptime {\n    inject(`{ function seen() ~> I32 { 1 } }`);\n}\n\n\
         comptime {\n    seen();\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
        &["bir", "--comptime"],
    );
    let (_, called) = dump
        .split_once("// functions called at compile time\n")
        .unwrap_or_else(|| panic!("{dump}"));
    assert!(called.contains(" seen() ~> I32 {"), "{dump}");
}

#[test]
fn dumps_llvm_ir_of_cores_arithmetic_with_the_overflow_checks() {
    // Native code calls LLVM's overflow-checking intrinsics and branches to a trapping block
    // (decision 0033, §5); `main` is no trapping body.
    let dump = dump_program("arithmetic.bs", ARITHMETIC_PROGRAM, &["llvm-ir"]);
    for needle in [
        "@llvm.sadd.with.overflow.i32",
        "@llvm.ssub.with.overflow.i32",
        "@llvm.smul.with.overflow.i32",
        "call void @llvm.trap()",
    ] {
        assert!(dump.contains(needle), "{needle}: {dump}");
    }
    insta::assert_snapshot!(dump);
}

#[test]
fn dumps_cst_of_reference_program() {
    insta::assert_snapshot!(dump_reference_program("cst"));
}

#[test]
fn dumps_ast_of_reference_program() {
    insta::assert_snapshot!(dump_reference_program("ast"));
}

#[test]
fn dumps_bir_of_reference_program() {
    insta::assert_snapshot!(dump_reference_program("bir"));
}

#[test]
fn dumps_llvm_ir_of_reference_program() {
    insta::assert_snapshot!(dump_reference_program("llvm-ir"));
}

#[test]
fn dumps_llvm_ir_for_the_selected_target() {
    // The default target is `x86_64-unknown-linux-musl` (decision 0023); `--target` selects
    // the other one, and the two dumps differ only in the triple: the data layout is the same.
    let musl = dump_reference_program("llvm-ir");
    let gnu = dump_program(
        "answer.bs",
        REFERENCE_PROGRAM,
        &["llvm-ir", "--target", "x86_64-unknown-linux-gnu"],
    );
    assert_eq!(
        dump_program(
            "answer.bs",
            REFERENCE_PROGRAM,
            &["llvm-ir", "--target", "x86_64-unknown-linux-musl"],
        ),
        musl
    );
    assert!(
        musl.contains("target triple = \"x86_64-unknown-linux-musl\"\n"),
        "{musl}"
    );
    assert_eq!(
        gnu,
        musl.replace(
            "target triple = \"x86_64-unknown-linux-musl\"",
            "target triple = \"x86_64-unknown-linux-gnu\""
        )
    );
}

#[test]
fn dumps_bir_of_comptime_answer_program() {
    insta::assert_snapshot!(dump_example(COMPTIME_ANSWER_EXAMPLE, &["bir"]));
}

#[test]
fn dumps_bir_with_comptime_units_of_comptime_answer_program() {
    let dump = dump_example(COMPTIME_ANSWER_EXAMPLE, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    // The flag only appends to the BIR dump, and `--comptime` may come first.
    let bir = dump_example(COMPTIME_ANSWER_EXAMPLE, &["bir"]);
    assert!(dump.starts_with(&format!("{bir}\n")), "{dump}");
    assert_eq!(
        dump_example(COMPTIME_ANSWER_EXAMPLE, &["--comptime", "bir"]),
        dump
    );
}

#[test]
fn dumps_bir_with_comptime_units_of_a_factory() {
    // The factory creates its type with the class steps (decision 0022-factories-and-identity,
    // §3); the created type is printed `class@2:5`, and `main` only has the transferred value.
    let dump = dump_program(
        "factory.bs",
        "function Pair(T: Type) ~> Type {\n    class {\n        a: T;\n        \
         b: FieldType(Self, 0);\n    }\n}\n\n\
         function main() ~> I32 {\n    comptime field_count(Pair(I32))\n}\n",
        &["bir", "--comptime"],
    );
    insta::assert_snapshot!(dump);
}

/// A memoized factory, called directly, through a binding of a compile-time-only function and
/// in a type position (decision 0022-factories-and-identity, §8, §10).
const MEMOIZE_PROGRAM: &str = "function Box(T: Type) ~> Type {\n    class {\n        value: T;\n    \
                               }\n}\n\n\
                               function Shared() ~> Type {\n    comptime let SharedBox = Memoize(Box);\n    \
                               SharedBox(I32)\n}\n\n\
                               class Holder {\n    boxed: Memoize(Box)(I32);\n}\n\n\
                               function main() ~> I32 {\n    \
                               comptime let SharedBox = Memoize(Box);\n    \
                               comptime same_type(SharedBox(I32), Shared())\n}\n";

#[test]
fn dumps_bir_of_a_memoized_factory() {
    // The binding's value is printed by its type, `const Memoize(Box)`, and a call of it is the
    // memo intrinsic with the factory as its first operand.
    insta::assert_snapshot!(dump_program("memoize.bs", MEMOIZE_PROGRAM, &["bir"]));
}

#[test]
fn dumps_bir_with_comptime_units_of_a_memoized_factory() {
    // The memo entry's miss is no unit of the dump (decision 0022, §10).
    insta::assert_snapshot!(dump_program(
        "memoize.bs",
        MEMOIZE_PROGRAM,
        &["bir", "--comptime"]
    ));
}

#[test]
fn dumps_bir_of_comptime_let_program() {
    insta::assert_snapshot!(dump_example(COMPTIME_LET_EXAMPLE, &["bir"]));
}

#[test]
fn dumps_bir_with_comptime_units_of_comptime_let_program() {
    insta::assert_snapshot!(dump_example(COMPTIME_LET_EXAMPLE, &["bir", "--comptime"]));
}

#[test]
fn dumps_ast_of_inject_answer_program() {
    let dump = dump_example(INJECT_ANSWER_EXAMPLE, &["ast"]);
    insta::assert_snapshot!(dump);
    // The constructed program: `answer` follows the block that injected it.
    assert!(
        dump.contains(
            "comptime block: comptime0 comptime@5:1 @ 41..136 committed\n\
             \x20   body: block1 @ 50..136\n"
        ),
        "{dump}"
    );
}

#[test]
fn dumps_ast_of_the_operators_example_with_the_uses_as_written() {
    // `main` parses as `((fields() <> (sum() * (1 + 1))) + (-10)) |> double` (decision 0031,
    // §15): precedence across `core`'s `Pipeline`, `Additive`, `Multiplicative` and `Negation`
    // and `digits`' `Joining`, and a group for the parentheses. The AST keeps the uses
    // unexpanded.
    let dump = dump_example(OPERATORS_EXAMPLE, &["ast"]);
    insta::assert_snapshot!(dump);
    let (_, main) = dump.split_once("name: \"main\"").unwrap();
    let (main, _) = main.split_once("\n\n").unwrap();
    let shape: Vec<&str> = main
        .lines()
        .filter_map(|line| line.split_once(": expr"))
        .map(|(_, rest)| rest.split_once(' ').map_or(rest, |(_, kind)| kind))
        .map(|kind| kind.rsplit_once(" @").map_or(kind, |(kind, _)| kind))
        .collect();
    assert_eq!(
        shape,
        [
            "operator infix \"|>\"",
            "operator infix \"+\"",
            "operator infix \"<>\"",
            "call",
            "path",
            "operator infix \"*\"",
            "call",
            "path",
            "group",
            "operator infix \"+\"",
            "int 1",
            "int 1",
            "operator prefix \"-\"",
            "int 10",
            "name \"double\"",
        ],
        "{dump}"
    );
}

#[test]
fn dumps_bir_of_the_operators_example_with_the_expansions() {
    // The checked BIR of the expansions (C13; decision 0031, §15; decision 0034, Examples, "The
    // reference program"): `main` calls `digits::combine` (through the bound `#combine`) and
    // `double` (through `|>`) and uses `core`'s arithmetic intrinsics; the injected `sum` uses
    // `add_i32` through `+`.
    let dump = dump_example(OPERATORS_EXAMPLE, &["bir"]);
    insta::assert_snapshot!(dump);
    for expected in [
        "call const fn7(copy %3, copy %4)",
        "call const fn8(copy %1)",
        "intrinsic neg_i32(const 10: I32)",
        "intrinsic mul_i32(copy %5, copy %6)",
        "intrinsic add_i32(const 2: I32, const 1: I32)",
    ] {
        assert!(dump.contains(expected), "{expected}\n{dump}");
    }
}

#[test]
fn dumps_bir_with_comptime_units_of_the_operators_example_lists_the_transformers_that_ran() {
    // `core::pipe`, `core::add`, `digits::join`, `core::negate` and `core::multiply` ran, so they
    // are among the functions called at compile time (decision 0034, Examples); `core::subtract`
    // did not.
    let dump = dump_example(OPERATORS_EXAMPLE, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    let (_, called) = dump
        .split_once("// functions called at compile time\n")
        .unwrap_or_else(|| panic!("{dump}"));
    for transformer in [
        "core::pipe(",
        "core::add(",
        "digits::join(",
        "core::negate(",
        "core::multiply(",
        "derive::add_fields(",
    ] {
        assert!(called.contains(transformer), "{transformer}: {dump}");
    }
    assert!(!dump.contains("core::subtract("), "{dump}");
}

#[test]
fn dumps_bir_of_inject_answer_program() {
    let dump = dump_example(INJECT_ANSWER_EXAMPLE, &["bir"]);
    insta::assert_snapshot!(dump);
    assert!(
        dump.contains("function fn1 answer() ~> I32 { // injected by comptime@5:1 at 6:5\n"),
        "{dump}"
    );
}

#[test]
fn dumps_ast_with_the_outcome_of_every_block() {
    // The AST stage reports only lexical and syntax diagnostics, so the denied read and the
    // unresolved name do not fail the dump.
    insta::assert_snapshot!(dump_program(
        "outcomes.bs",
        BLOCK_OUTCOMES_PROGRAM,
        &["ast"]
    ));
}

#[test]
fn dumps_bir_with_comptime_units_of_program_without_compile_time_code() {
    let dump = dump_program("answer.bs", REFERENCE_PROGRAM, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    assert_eq!(
        dump,
        format!(
            "{}\n// compile-time evaluation units\n",
            dump_reference_program("bir")
        )
    );
}

#[test]
fn bir_with_comptime_units_of_invalid_file_prints_only_diagnostics() {
    let workspace = Workspace::with_file("errors.bs", COMPTIME_ERRORS_PROGRAM);
    let output = workspace.backseat(&["dump", "bir", "--comptime", "errors.bs"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&output), "");
    let error = stderr(&output);
    insta::assert_snapshot!(error);
    // The same as without the flag and as `check`.
    let bir = workspace.backseat(&["dump", "bir", "errors.bs"]);
    assert_eq!(bir.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&bir), "");
    assert_eq!(stderr(&bir), error);
    assert_eq!(stderr(&workspace.backseat(&["check", "errors.bs"])), error);

    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let output = workspace.backseat(&["dump", "bir", "--comptime", "invalid.bs"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        stderr(&workspace.backseat(&["check", "invalid.bs"]))
    );
}

#[test]
fn comptime_with_other_stages_is_a_usage_error() {
    let workspace = Workspace::empty();
    let output = workspace.backseat(&["dump", "llvm-ir", "--comptime", COMPTIME_ANSWER_EXAMPLE]);
    assert_eq!(output.status.code(), Some(EXIT_USAGE));
    assert_eq!(stdout(&output), "");
    insta::assert_snapshot!(stderr(&output));
    for stage in ["tokens", "cst", "ast"] {
        let output = workspace.backseat(&["dump", stage, COMPTIME_ANSWER_EXAMPLE, "--comptime"]);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert!(
            stderr(&output).starts_with(&format!(
                "error: the argument '--comptime' cannot be used with the stage '{stage}'\n"
            )),
            "{stage}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn bir_and_llvm_ir_of_invalid_file_print_only_diagnostics() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let check = stderr(&workspace.backseat(&["check", "invalid.bs"]));
    for stage in ["bir", "llvm-ir"] {
        let output = workspace.backseat(&["dump", stage, "invalid.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        let error = stderr(&output);
        assert_eq!(error, check, "{stage}: dump and check report the same");
        assert!(error.ends_with(INVALID_SUMMARY), "{stage}:\n{error}");
    }
}

#[test]
fn syntax_stages_of_invalid_file_print_dump_and_their_diagnostics() {
    let workspace = Workspace::with_file("invalid.bs", MIXED_ERRORS_PROGRAM);
    for (stage, expected, shown, hidden, errors) in [
        (
            "tokens",
            "IntLiteral@24..27 \"042\"",
            &[LEXICAL_ERROR][..],
            &[SYNTAX_ERROR, SEMANTIC_ERROR][..],
            "1 error",
        ),
        // The return type without `~>` that the parser recovered.
        (
            "cst",
            "    ReturnType@18..21\n      TypeName@18..21\n",
            &[LEXICAL_ERROR, SYNTAX_ERROR],
            &[SEMANTIC_ERROR],
            "2 errors",
        ),
        (
            "ast",
            "callee: expr1 name \"missing\" @ 55..62",
            &[LEXICAL_ERROR, SYNTAX_ERROR],
            &[SEMANTIC_ERROR],
            "2 errors",
        ),
    ] {
        let output = workspace.backseat(&["dump", stage, "invalid.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        let dump = stdout(&output);
        assert!(dump.contains(expected), "{stage}: `{expected}` in:\n{dump}");
        let error = stderr(&output);
        for message in shown {
            assert!(error.contains(message), "{stage}: `{message}` in:\n{error}");
        }
        for message in hidden {
            assert!(
                !error.contains(message),
                "{stage}: `{message}` in:\n{error}"
            );
        }
        assert!(
            error.ends_with(&format!(
                "\nError: could not compile `invalid.bs` due to {errors}\n"
            )),
            "{stage}:\n{error}"
        );
    }
    let error = stderr(&workspace.backseat(&["dump", "bir", "invalid.bs"]));
    for message in [LEXICAL_ERROR, SYNTAX_ERROR, SEMANTIC_ERROR] {
        assert!(error.contains(message), "bir: `{message}` in:\n{error}");
    }
}

#[test]
fn an_intrinsic_named_by_a_path_as_a_value_is_reported_by_every_semantic_stage() {
    // Regression test for #526: `check` reported nothing, and `dump bir` an internal compiler
    // error (`E0034`).
    let workspace = Workspace::with_file(
        "path.bs",
        "function main() ~> I32 {\n    comptime core::same_type;\n    0\n}\n",
    );
    let check = workspace.backseat(&["check", "path.bs"]);
    assert_eq!(check.status.code(), Some(EXIT_FAILURE));
    let error = stderr(&check);
    assert!(
        error.contains("[E0008] Error: intrinsic `same_type` is not a value"),
        "{error}"
    );
    for stage in ["bir", "llvm-ir"] {
        let output = workspace.backseat(&["dump", stage, "path.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert_eq!(stderr(&output), error, "{stage}");
    }
    let build = workspace.backseat(&["build", "path.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stderr(&build), error);
}

#[test]
fn a_created_static_function_called_only_by_a_block_is_checked_by_every_semantic_stage() {
    // Regression test for #529: the body of `get`, which only the block calls, was not checked:
    // `check` reported nothing, and `dump bir` an internal compiler error (`E0034`).
    let workspace = Workspace::with_file(
        "block.bs",
        "function Make() ~> Type {\n    class {\n        function get() ~> Unit {\n            \
         read_env;\n        }\n    }\n}\n\ncomptime {\n    Make()::get();\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    let check = workspace.backseat(&["check", "block.bs"]);
    assert_eq!(check.status.code(), Some(EXIT_FAILURE));
    let error = stderr(&check);
    assert!(
        error.contains("[E0008] Error: intrinsic `read_env` is not a value"),
        "{error}"
    );
    assert!(error.contains("in `get` of `class@2:5`"), "{error}");
    assert!(!error.contains("E0034"), "{error}");
    for stage in ["bir", "llvm-ir"] {
        let output = workspace.backseat(&["dump", stage, "block.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert_eq!(stderr(&output), error, "{stage}");
    }
    let build = workspace.backseat(&["build", "block.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stderr(&build), error);
}

#[test]
fn semantic_errors_do_not_affect_syntax_stages() {
    let workspace = Workspace::with_file("unresolved.bs", SEMANTIC_ERROR_PROGRAM);
    for stage in ["tokens", "cst", "ast"] {
        let output = workspace.backseat(&["dump", stage, "unresolved.bs"]);
        assert_eq!(output.status.code(), Some(0), "{stage}");
        assert_eq!(stderr(&output), "", "{stage}");
        assert!(stdout(&output).contains("missing"), "{stage}");
    }
    for stage in ["bir", "llvm-ir"] {
        let output = workspace.backseat(&["dump", stage, "unresolved.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert!(stderr(&output).contains(SEMANTIC_ERROR), "{stage}");
    }
}

#[test]
fn lexical_error_fails_token_dump() {
    let workspace = Workspace::with_file("octal.bs", "function main() ~> I32 { 042 }\n");
    let output = workspace.backseat(&["dump", "tokens", "octal.bs"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert!(stdout(&output).contains("IntLiteral@25..28 \"042\""));
    let error = stderr(&output);
    assert!(
        error.starts_with(&format!("[E0015] Error: {LEXICAL_ERROR}")),
        "{error}"
    );
    assert!(
        error.ends_with("\nError: could not compile `octal.bs` due to 1 error\n"),
        "{error}"
    );
}

#[test]
fn closed_stdout_ends_dump_quietly() {
    // The dump is far larger than a pipe buffer, so writing it blocks until the read end is
    // closed and then fails with a broken pipe.
    let mut program = String::new();
    for index in 0..2000 {
        writeln!(program, "function f{index}() ~> I32 {{ {index} }}").unwrap();
    }
    program.push_str("function main() ~> I32 { f0() }\n");
    let workspace = Workspace::with_file("large.bs", &program);
    let mut child = workspace
        .command(&["dump", "tokens", "large.bs"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
}

#[test]
fn other_stdout_write_errors_are_reported() {
    // Writing to `/dev/full` (Linux) fails with "no space left on device".
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let output = workspace
        .command(&["dump", "tokens", "answer.bs"])
        .stdout(full)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    let error = stderr(&output);
    assert!(
        error.starts_with("[E0031] Error: cannot write the dump to stdout: "),
        "{error}"
    );
    assert_eq!(error.lines().count(), 1, "{error}");
}

#[test]
fn usage_errors_exit_with_status_2() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    for args in [
        &["dump"][..],
        &["dump", "answer.bs"],
        &["dump", "hir", "answer.bs"],
        &["dump", "llvm_ir", "answer.bs"],
        &["dump", "ast", "answer.bs", "extra.bs"],
    ] {
        let output = workspace.backseat(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(stderr(&output).starts_with("error:"), "{args:?}");
    }
}

#[test]
fn input_errors_exit_with_status_1() {
    let workspace = Workspace::with_file("answer.txt", REFERENCE_PROGRAM);
    for stage in STAGES {
        let output = workspace.backseat(&["dump", stage, "answer.txt"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert_eq!(
            stderr(&output),
            "[E0026] Error: expected a Backseat source file with the extension `.bs` or a project \
             directory, found `answer.txt`\n",
            "{stage}"
        );
        let output = workspace.backseat(&["dump", stage, "missing.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{stage}");
        assert_eq!(stdout(&output), "", "{stage}");
        assert!(
            stderr(&output).starts_with("[E0027] Error: cannot read the source file missing.bs"),
            "{stage}"
        );
    }
}

#[test]
fn help_lists_dump_as_internal() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let help = stdout(&workspace.backseat(&["--help"]));
    assert!(
        help.contains("dump   (internal) Print an intermediate representation"),
        "{help}"
    );
    let output = workspace.backseat(&["dump", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = stdout(&output);
    for expected in ["<STAGE>", "[PATH]", "--comptime", "Exit status:"]
        .into_iter()
        .chain(STAGES)
    {
        assert!(help.contains(expected), "missing `{expected}`:\n{help}");
    }
}

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017, Examples).
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

/// The differential fixture of decision 0017 (Examples), with a parameter of type `Unit`.
const PARAMETERS_PROGRAM: &str = "function pick(first: I32, second: I32) ~> I32 {
    second
}

function ignore(u: Unit, value: I32) ~> I32 {
    pick(value, value)
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    ignore(unit, pick(7, comptime chosen))
}
";

#[test]
fn dumps_bir_with_comptime_units_of_parameters_program() {
    // Parameter locals with their names, call arguments and a compile-time call (#252).
    insta::assert_snapshot!(dump_program(
        "pick.bs",
        PARAMETERS_PROGRAM,
        &["bir", "--comptime"]
    ));
}

#[test]
fn dumps_llvm_ir_of_parameters_program() {
    // `I32` parameters are LLVM parameters stored in their allocas; the `Unit` parameter and its
    // argument are left out (#252).
    insta::assert_snapshot!(dump_program("pick.bs", PARAMETERS_PROGRAM, &["llvm-ir"]));
}

#[test]
fn dumps_ast_of_first_output_program() {
    // Extern declarations, parameters and unsafe blocks in the AST (#251).
    insta::assert_snapshot!(dump_program("hi.bs", FIRST_OUTPUT_PROGRAM, &["ast"]));
}

#[test]
fn syntax_stages_show_the_milestone_3a1_syntax() {
    // The new keywords, the `:` and the new nodes appear in the dumps (#250, #251).
    let tokens = dump_program("hi.bs", FIRST_OUTPUT_PROGRAM, &["tokens"]);
    for token in [
        "UnsafeKw@0..6 \"unsafe\"",
        "ExternKw@7..13 \"extern\"",
        "Punct@32..33 \":\"",
    ] {
        assert!(tokens.contains(token), "{token}:\n{tokens}");
    }
    let cst = dump_program("hi.bs", FIRST_OUTPUT_PROGRAM, &["cst"]);
    for node in [
        "ExternDecl@0..46",
        "Parameter@31..37",
        "UnsafeBlock@77..165",
    ] {
        assert!(cst.contains(node), "{node}:\n{cst}");
    }
}

#[test]
fn dumps_bir_of_first_output_program() {
    // The extern declaration is `fn0` in the program table, and the unsafe block is lowered in
    // place (#253).
    insta::assert_snapshot!(dump_program("hi.bs", FIRST_OUTPUT_PROGRAM, &["bir"]));
}

#[test]
fn dumps_llvm_ir_of_first_output_program() {
    // `putchar` is declared with external linkage under its verbatim name, and the calls in the
    // unsafe block are ordinary C calls; `backseat.main` keeps internal linkage, and the wrapper
    // `main` is the only symbol the module defines with external linkage (decision 0017 §6).
    let ir = dump_program("hi.bs", FIRST_OUTPUT_PROGRAM, &["llvm-ir"]);
    for expected in [
        "declare i32 @putchar(i32)",
        "define internal i32 @backseat.main()",
        "define i32 @main()",
    ] {
        assert!(ir.contains(expected), "{expected}:\n{ir}");
    }
    insta::assert_snapshot!(ir);
}

#[test]
fn dumps_bir_of_an_injected_extern_declaration_with_its_origin() {
    let text = "comptime {\n    inject(`{ unsafe extern function putchar(c: I32) ~> I32; }`);\n}\n\n\
                function main() ~> I32 {\n    unsafe { putchar(72); 0 }\n}\n";
    let dump = dump_program("inject-extern.bs", text, &["bir"]);
    assert!(
        dump.starts_with(
            "extern function fn0 putchar(%1: I32) ~> I32; // injected by comptime@1:1 at 2:5\n"
        ),
        "{dump}"
    );
}

/// The reference program of Milestone 3b, `examples/reflect.bs` (decision 0021 §15).
const REFLECT_PROGRAM: &str = include_str!("../../../examples/reflect.bs");

#[test]
fn dumps_tokens_of_reflect_program() {
    // The keyword `class`, the `::` of the path and the `$(` of the splice (#330).
    insta::assert_snapshot!(dump_program("reflect.bs", REFLECT_PROGRAM, &["tokens"]));
}

#[test]
fn dumps_cst_of_reflect_program() {
    // The class with its fields and compile-time block, the splice in the literal and the path in
    // `main` (#330).
    insta::assert_snapshot!(dump_program("reflect.bs", REFLECT_PROGRAM, &["cst"]));
}

#[test]
fn dumps_ast_of_reflect_program() {
    // The class with its fields and compile-time block, the splice of the literal with its
    // expression, and the path in `main` with its type position (#331); the block committed, and
    // the injected `seen` follows it with its origin (#336).
    let dump = dump_program("reflect.bs", REFLECT_PROGRAM, &["ast"]);
    insta::assert_snapshot!(dump);
    assert!(
        // The functions of `core` (decision 0033-core-library-and-prelude, §2, §4) are
        // `fn1`–`fn17` in the store, so the injected function is `fn18`.
        dump.contains("function: fn18 @ 72..147 injected by comptime@4:5 at 5:9"),
        "{dump}"
    );
}

#[test]
fn dumps_bir_of_reflect_program() {
    // `Point::seen` is `fn0` and `main` is `fn1` (decision 0021 §11); `seen` returns the spliced
    // `1` (#336).
    let dump = dump_program("reflect.bs", REFLECT_PROGRAM, &["bir"]);
    insta::assert_snapshot!(dump);
    assert!(
        dump.contains("function fn0 Point::seen() ~> I32 {"),
        "{dump}"
    );
    assert!(dump.contains("function fn1 main() ~> I32 {"), "{dump}");
}

#[test]
fn dumps_bir_with_comptime_units_of_reflect_program() {
    // The class-level block is a unit with the intrinsic `field_count`, the splice and `inject`
    // (#336).
    let dump = dump_program("reflect.bs", REFLECT_PROGRAM, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    assert!(dump.contains("function comptime@4:5() ~> Unit {"), "{dump}");
    assert!(
        dump.contains("intrinsic field_count(const Point: Type)"),
        "{dump}"
    );
}

#[test]
fn dumps_llvm_ir_of_reflect_program() {
    // The injected static function is an internal function named by its path (#336).
    insta::assert_snapshot!(dump_program("reflect.bs", REFLECT_PROGRAM, &["llvm-ir"]));
}

/// A program whose header type positions call compile-time functions that return a `Type`
/// (#332).
const TYPE_VALUES_PROGRAM: &str = "function Pick() ~> Type { I32 }
function Wrap(T: Type) ~> Type { T }

function f(x: Pick()) ~> I32 { x }
function g(y: Wrap(Pick())) ~> Wrap(I32) { f(y) }

function main() ~> I32 {
    f(1);
    g(41)
}
";

#[test]
fn dumps_bir_with_comptime_units_of_type_values_program() {
    // Type constants show the name of their type, and every header site is a unit `type@L:C`
    // that is evaluated once (#332).
    let dump = dump_program("types.bs", TYPE_VALUES_PROGRAM, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    assert!(dump.contains("const I32: Type"), "{dump}");
    for unit in ["type@4:15", "type@5:15", "type@5:32"] {
        assert!(
            dump.contains(&format!("function {unit}() ~> Type {{")),
            "{dump}"
        );
    }
}

#[test]
fn dumps_llvm_ir_of_type_values_program() {
    // Functions involving `Type` exist only at compile time; natively they trap (#332).
    insta::assert_snapshot!(dump_program("types.bs", TYPE_VALUES_PROGRAM, &["llvm-ir"]));
}

/// A program with classes, static functions (one of them named `main`), a field site and paths
/// at runtime, in a type position and inside `comptime` (#333).
const CLASSES_PROGRAM: &str = "class Point {
    x: I32;

    function seen() ~> I32 {
        Self::helper()
    }

    function helper() ~> I32 {
        41
    }

    function Me() ~> Type {
        Self
    }

    function Size() ~> Type {
        I32
    }

    function main() ~> I32 {
        1
    }
}

class Wrapper {
    value: Point::Me();
}

function f(x: Point::Size()) ~> I32 { x }

function main() ~> I32 {
    f(comptime Point::seen());
    Point::main();
    Point::seen()
}
";

#[test]
fn dumps_bir_of_classes_program() {
    // Static functions are numbered at their class's position and shown with their path (#333);
    // only those that `main` reaches at runtime are dumped, with the IDs of the analysis
    // (decision 0033-core-library-and-prelude, §14).
    let dump = dump_program("classes.bs", CLASSES_PROGRAM, &["bir"]);
    insta::assert_snapshot!(dump);
    for expected in [
        "function fn0 Point::seen() ~> I32 {",
        "function fn4 Point::main() ~> I32 {",
    ] {
        assert!(dump.contains(expected), "{expected}:\n{dump}");
    }
    assert!(!dump.contains("Point::Me"), "{dump}");
}

#[test]
fn dumps_bir_with_comptime_units_of_classes_program() {
    // The field site, the header site with a path and the transfer are units in source order
    // (#333).
    let dump = dump_program("classes.bs", CLASSES_PROGRAM, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    for unit in ["type@26:12", "type@29:15", "comptime@32:7"] {
        assert!(
            dump.contains(&format!("function {unit}() ~> ")),
            "{unit}:\n{dump}"
        );
    }
    // The static functions that only the evaluations called follow them; the class is a type
    // constant `const Point: Type` (#333; decision 0033-core-library-and-prelude, §14).
    let called = dump
        .split_once("// functions called at compile time\n")
        .map(|(_, called)| called)
        .unwrap_or_default();
    for expected in [
        "function fn2 Point::Me() ~> Type {",
        "function fn3 Point::Size() ~> Type {",
        "const Point: Type",
    ] {
        assert!(called.contains(expected), "{expected}:\n{dump}");
    }
}

#[test]
fn dumps_llvm_ir_of_classes_program() {
    // Static functions are internal functions named by their path; `Point::main` does not
    // collide with the wrapper `main`, and nothing else of a class reaches LLVM (#333).
    let ir = dump_program("classes.bs", CLASSES_PROGRAM, &["llvm-ir"]);
    insta::assert_snapshot!(ir);
    for expected in [
        "define internal i32 @\"Point::seen\"()",
        "define internal i32 @\"Point::main\"()",
        "define i32 @main()",
    ] {
        assert!(ir.contains(expected), "{expected}:\n{ir}");
    }
    assert!(!ir.contains("%Point"), "{ir}");
}

/// A factory whose created types have a static function with a `comptime` expression; `first`
/// calls it on one created type, `main` on another and calls `first` (#337).
const STATIC_FACTORY_PROGRAM: &str = "function Box(T: Type) ~> Type {
    class {
        value: T;

        function get() ~> I32 {
            comptime field_count(Self)
        }
    }
}

function first() ~> I32 {
    Box(I32)::get()
}

function main() ~> I32 {
    comptime let B = Box(Unit);
    B::get();
    first()
}
";

#[test]
fn dumps_bir_of_static_functions_of_created_types() {
    // The static functions of the created types that the program calls at runtime are lowered
    // after the declared functions, named with their type, always numbered (decision
    // 0022-factories-and-identity, §6, §9, §10).
    let dump = dump_program("factory.bs", STATIC_FACTORY_PROGRAM, &["bir"]);
    insta::assert_snapshot!(dump);
    for expected in [
        "function fn8 class@2:5#1::get() ~> I32 {",
        "function fn9 class@2:5#2::get() ~> I32 {",
    ] {
        assert!(dump.contains(expected), "{expected}:\n{dump}");
    }
}

#[test]
fn dumps_bir_with_comptime_units_of_static_functions_of_created_types() {
    // The `comptime` expression in `get` is a unit per created type, named with the type
    // (decision 0022-factories-and-identity, §6, §10).
    let dump = dump_program("factory.bs", STATIC_FACTORY_PROGRAM, &["bir", "--comptime"]);
    insta::assert_snapshot!(dump);
    for expected in [
        "function class@2:5#1::comptime@6:13() ~> I32 {",
        "function class@2:5#2::comptime@6:13() ~> I32 {",
    ] {
        assert!(dump.contains(expected), "{expected}:\n{dump}");
    }
}

#[test]
fn dumps_llvm_ir_of_static_functions_of_created_types() {
    // Internal functions with the symbols `class@L:C#n::get` (decision
    // 0022-factories-and-identity, §6, §9).
    let ir = dump_program("factory.bs", STATIC_FACTORY_PROGRAM, &["llvm-ir"]);
    insta::assert_snapshot!(ir);
    for expected in [
        "define internal i32 @\"class@2:5#1::get\"()",
        "define internal i32 @\"class@2:5#2::get\"()",
    ] {
        assert!(ir.contains(expected), "{expected}:\n{ir}");
    }
}

#[test]
fn dumps_bir_of_the_identity_fixture_with_a_single_get() {
    // Both analyses of `probe` bind the same type to `A`, so the program has one `get`
    // (decision 0019, §14; decision 0022-factories-and-identity, §7).
    let dump = dump_program(
        "identity.bs",
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/factories/identity-after-injection.bs"
        ))
        .unwrap(),
        &["bir"],
    );
    insta::assert_snapshot!(dump);
    assert_eq!(dump.matches("::get() ~> I32 {").count(), 1, "{dump}");
}

/// A program with the initialization of Milestone 3c.2 (decision 0026, §1): a comment before
/// it, two registrations, the second one the tail, and a function after it.
const INIT_PROGRAM: &str = "// Registers the hooks of this file.
init {
    on_class_complete(add_tag);
    on_class_complete(add_fields)
}

function main() ~> I32 {
    0
}
";

#[test]
fn dumps_tokens_cst_and_ast_of_an_initialization() {
    // The keyword `init`, the `InitBlock` node with its body, and the `init` line of the AST
    // with its statements (#401).
    insta::assert_snapshot!(
        "init_tokens",
        dump_program("init.bs", INIT_PROGRAM, &["tokens"])
    );
    insta::assert_snapshot!("init_cst", dump_program("init.bs", INIT_PROGRAM, &["cst"]));
    insta::assert_snapshot!("init_ast", dump_program("init.bs", INIT_PROGRAM, &["ast"]));
}

#[test]
fn the_ast_dump_lists_the_registrations_of_an_initialization() {
    // The `init` line ends with the handlers that the initialization registers, each with the
    // position of its registration (decision 0026, §14; #402).
    let program = "init {
    on_class_complete(add_tag);
    on_class_complete(add_fields)
}

function add_tag(T: Type) ~> Unit {
}

function add_fields(T: Type) ~> Unit {
}

function main() ~> I32 {
    0
}
";
    insta::assert_snapshot!(
        "init_registrations_ast",
        dump_program("init.bs", program, &["ast"])
    );
}

/// A factory with dependent paths (decision 0029-parameter-dependent-paths): a chain whose left
/// call is a check point against `Type`, and a tail that is a check point against `I32`.
const DEPENDENT_PATH_PROGRAM: &str = "class Inner {
    function size() ~> I32 { 5 }
}

class Point {
    function Make() ~> Type { Inner }
}

function size_of_made(T: Type) ~> I32 {
    comptime T::Make()::size()
}

function main() ~> I32 {
    comptime size_of_made(Point)
}
";

#[test]
fn dumps_bir_of_a_factory_with_dependent_paths() {
    // Each lookup is a `path_call` with the left operand and the name; each check point is a
    // `check` with its number and expected type; the values known per call have the type
    // `PerCall` (decision 0029-parameter-dependent-paths, §8). The factory runs only at compile
    // time, so its BIR follows the evaluation units (decision 0033-core-library-and-prelude,
    // §14).
    let dump = dump_program(
        "dependent.bs",
        DEPENDENT_PATH_PROGRAM,
        &["bir", "--comptime"],
    );
    insta::assert_snapshot!(dump);
    for expected in [
        "%3 = path_call copy %1::Make() on_return bb1",
        "%4 = check point0 copy %3 as Type",
        "%2 = path_call copy %4::size() on_return bb2",
        "%0 = check point1 copy %2 as I32",
    ] {
        assert!(dump.contains(expected), "{expected}:\n{dump}");
    }
}

#[test]
fn dumps_llvm_ir_of_a_factory_with_dependent_paths() {
    // The compile-time-only factory is not lowered: `main` does not reach it at runtime and holds
    // the evaluated constant (decision 0033-core-library-and-prelude, §14).
    let ir = dump_program("dependent.bs", DEPENDENT_PATH_PROGRAM, &["llvm-ir"]);
    insta::assert_snapshot!(ir);
    assert!(!ir.contains("size_of_made"), "{ir}");
    assert!(!ir.contains("@llvm.trap"), "{ir}");
}
