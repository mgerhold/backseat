//! Tests of dumping the intermediate representations of a source file through the driver API
//! ([`Compilation::dump`]). The dump formats belong to the crates that own the representations;
//! these tests check that the driver returns each stage's dump and which stages need an
//! error-free program, and how the AST and BIR dumps show injected declarations and the outcome
//! of each compile-time block. The snapshots of the dumps are taken through the CLI
//! (`backseat-cli/tests/dump.rs`).
#![cfg(test)]

mod common;

use backseat_base::{LineIndex, Target};
use backseat_driver::{Compilation, DumpOutcome, DumpStage};
use common::{diagnostics, dump, load, load_port};

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The second Milestone 2 reference program `examples/comptime-let.bs`.
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The example `port.bs` of decision 0015-capability-gate: a block injects `answer` and then
/// reads `PORT`; `main` calls `answer`.
const INJECT_AND_READ_PORT: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
    port();
}

function main() ~> I32 {
    answer()
}
";

/// A program with a syntax error and a semantic error.
const INVALID_PROGRAM: &str =
    "function answer() I32 { 42 }\nfunction main() ~> I32 { missing() }\n";

/// Every dump stage.
const STAGES: [DumpStage; 6] = [
    DumpStage::Tokens,
    DumpStage::Cst,
    DumpStage::Ast,
    DumpStage::Bir,
    DumpStage::BirWithComptime,
    DumpStage::LlvmIr,
];

/// The dump of the AST of the program's own module, without the embedded `core` library that
/// the database also holds (decision 0033-core-library-and-prelude, §14).
fn program_ast(compilation: &Compilation) -> String {
    let database = compilation.database();
    let core = database.core_module();
    assert!(core.is_some());
    database.ast().dump_modules_with_notes(
        |module| Some(module) != core,
        &LineIndex::new(database.source_text()).unwrap(),
        |_| None,
        |_| Vec::new(),
    )
}

#[test]
fn dumps_come_from_the_owning_crates() {
    let (_dir, compilation) = load("answer.bs", REFERENCE_PROGRAM);
    let lexed = backseat_syntax::lex(compilation.file(), REFERENCE_PROGRAM).unwrap();
    assert_eq!(dump(&compilation, DumpStage::Tokens), lexed.dump());
    assert_eq!(
        dump(&compilation, DumpStage::Cst),
        compilation.parse().dump()
    );
    assert_eq!(
        dump(&compilation, DumpStage::Ast),
        program_ast(&compilation)
    );
    let bir = dump(&compilation, DumpStage::Bir);
    assert!(bir.contains("function fn0 answer() ~> I32 {"), "{bir}");
    assert!(bir.contains("function fn1 main() ~> I32 {"), "{bir}");
}

#[test]
fn llvm_ir_is_lowered_for_the_target_with_the_file_name_as_module_name() {
    let (_dir, compilation) = load("answer.bs", REFERENCE_PROGRAM);
    let ir = dump(&compilation, DumpStage::LlvmIr);
    assert!(ir.starts_with("; ModuleID = 'answer.bs'\n"), "{ir}");
    assert!(
        ir.contains("target triple = \"x86_64-unknown-linux-gnu\""),
        "{ir}"
    );
    assert!(ir.contains("define"), "{ir}");
}

#[test]
fn dumps_are_deterministic() {
    let (_first_dir, first) = load("answer.bs", REFERENCE_PROGRAM);
    let (_second_dir, second) = load("answer.bs", REFERENCE_PROGRAM);
    for stage in STAGES {
        assert_eq!(dump(&first, stage), dump(&second, stage), "{stage:?}");
    }
}

#[test]
fn syntax_stages_are_dumped_for_files_with_errors() {
    let (_dir, compilation) = load("invalid.bs", INVALID_PROGRAM);
    assert!(compilation.has_errors().unwrap());
    for stage in [DumpStage::Tokens, DumpStage::Cst, DumpStage::Ast] {
        assert!(!stage.requires_error_free_program(), "{stage:?}");
    }
    let lexed = backseat_syntax::lex(compilation.file(), INVALID_PROGRAM).unwrap();
    assert_eq!(dump(&compilation, DumpStage::Tokens), lexed.dump());
    assert_eq!(
        dump(&compilation, DumpStage::Cst),
        compilation.parse().dump()
    );
    assert_eq!(
        dump(&compilation, DumpStage::Ast),
        program_ast(&compilation)
    );
    assert!(dump(&compilation, DumpStage::Ast).contains("missing"));
}

#[test]
fn bir_and_llvm_ir_require_an_error_free_program() {
    let (_dir, compilation) = load("invalid.bs", INVALID_PROGRAM);
    for stage in [
        DumpStage::Bir,
        DumpStage::BirWithComptime,
        DumpStage::LlvmIr,
    ] {
        assert!(stage.requires_error_free_program(), "{stage:?}");
        assert_eq!(
            compilation
                .dump(stage, Target::x86_64_unknown_linux_gnu())
                .unwrap(),
            DumpOutcome::HasErrors,
            "{stage:?}"
        );
    }
}

#[test]
fn compile_time_code_is_dumped_with_the_evaluated_constants() {
    let (_dir, compilation) = load("comptime-let.bs", COMPTIME_LET_PROGRAM);
    assert!(!compilation.has_errors().unwrap());
    // The syntax stages are dumped as for any other file.
    assert!(dump(&compilation, DumpStage::Ast).contains("comptime let"));
    // `main` returns the constant; the call of `answer` happened at compile time.
    let bir = dump(&compilation, DumpStage::Bir);
    let main = bir.split("function fn1 main").nth(1).unwrap();
    assert!(main.contains("%0 = const 42: I32"), "{bir}");
    assert!(!main.contains("call"), "{bir}");
    let llvm_ir = dump(&compilation, DumpStage::LlvmIr);
    assert!(!llvm_ir.contains("call i32 @answer"), "{llvm_ir}");
}

#[test]
fn bir_with_comptime_appends_the_evaluation_units_to_the_bir() {
    let (_dir, compilation) = load("comptime-let.bs", COMPTIME_LET_PROGRAM);
    let units: Vec<String> = compilation
        .database()
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.dump())
        .collect();
    assert_eq!(units.len(), 2);
    assert_eq!(
        dump(&compilation, DumpStage::BirWithComptime),
        // `answer` ran at compile time only, so its BIR follows the units (decision
        // 0033-core-library-and-prelude, §14).
        format!(
            "{}\n// compile-time evaluation units\n\n{}\n{}\n// functions called at compile time\n\n\
             function fn0 answer() ~> I32 {{\n    local %0: I32 // return place\n    bb0:\n        \
             %0 = const 42: I32\n        return\n}}\n",
            dump(&compilation, DumpStage::Bir),
            units[0],
            units[1]
        )
    );

    // Without compile-time code, the heading ends the dump.
    let (_dir, compilation) = load("answer.bs", REFERENCE_PROGRAM);
    assert_eq!(
        dump(&compilation, DumpStage::BirWithComptime),
        format!(
            "{}\n// compile-time evaluation units\n",
            dump(&compilation, DumpStage::Bir)
        )
    );
}

#[test]
fn a_failed_compile_time_evaluation_is_an_error_for_bir_and_llvm_ir() {
    let (_dir, compilation) = load(
        "recursion.bs",
        "function f() ~> I32 { f() }\nfunction main() ~> I32 { comptime f() }\n",
    );
    for stage in [
        DumpStage::Bir,
        DumpStage::BirWithComptime,
        DumpStage::LlvmIr,
    ] {
        assert_eq!(
            compilation
                .dump(stage, Target::x86_64_unknown_linux_gnu())
                .unwrap(),
            DumpOutcome::HasErrors,
            "{stage:?}"
        );
    }
}

#[test]
fn a_missing_entry_point_is_an_error_for_bir_and_llvm_ir() {
    // Without `main`, the file is not a program: the entry-point check reports an error.
    let (_dir, compilation) = load("lib.bs", "function answer() ~> I32 { 42 }\n");
    assert_ne!(dump(&compilation, DumpStage::Ast), "");
    assert_eq!(
        compilation
            .dump(DumpStage::LlvmIr, Target::x86_64_unknown_linux_gnu())
            .unwrap(),
        DumpOutcome::HasErrors
    );
}

/// The messages of the diagnostics of `stage`.
fn diagnostic_messages(compilation: &Compilation, stage: DumpStage) -> Vec<String> {
    compilation
        .dump_diagnostics(stage)
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect()
}

#[test]
fn each_stage_has_the_diagnostics_of_the_stages_that_produce_it() {
    // A lexical error (`042`), a syntax error (missing `~>`) and a semantic error (`missing`).
    let (_dir, compilation) = load(
        "invalid.bs",
        "function answer() I32 { 042 }\nfunction main() ~> I32 { missing() }\n",
    );
    let lexical = "leading zeros are not allowed in decimal literals";
    assert_eq!(
        diagnostic_messages(&compilation, DumpStage::Tokens),
        [format!("{lexical}; use `0o42` for an octal value")]
    );
    for stage in [DumpStage::Cst, DumpStage::Ast] {
        let messages = diagnostic_messages(&compilation, stage);
        assert_eq!(messages.len(), 2, "{stage:?}: {messages:?}");
        assert!(messages[0].contains("expected `~>`"), "{messages:?}");
        assert!(messages[1].starts_with(lexical), "{messages:?}");
        assert_eq!(
            *compilation.dump_diagnostics(stage).unwrap(),
            *compilation.parse().diagnostics().as_slice()
        );
    }
    assert_eq!(compilation.diagnostics().unwrap().len(), 3);
    for stage in [
        DumpStage::Bir,
        DumpStage::BirWithComptime,
        DumpStage::LlvmIr,
    ] {
        assert_eq!(
            *compilation.dump_diagnostics(stage).unwrap(),
            *compilation.diagnostics().unwrap(),
            "{stage:?}"
        );
    }
}

#[test]
fn semantic_errors_are_not_diagnostics_of_the_syntax_stages() {
    let (_dir, compilation) = load("unresolved.bs", "function main() ~> I32 { missing() }\n");
    assert!(compilation.has_errors().unwrap());
    for stage in [DumpStage::Tokens, DumpStage::Cst, DumpStage::Ast] {
        assert_eq!(
            *compilation.dump_diagnostics(stage).unwrap(),
            [],
            "{stage:?}"
        );
    }
    for stage in [
        DumpStage::Bir,
        DumpStage::BirWithComptime,
        DumpStage::LlvmIr,
    ] {
        assert_eq!(
            diagnostic_messages(&compilation, stage).len(),
            1,
            "{stage:?}"
        );
    }
}

#[test]
fn the_ast_dump_shows_the_injection_of_a_committed_block() {
    let (_dir, compilation) = load_port(INJECT_AND_READ_PORT, &["PORT"], "8080");
    assert_eq!(diagnostics(&compilation), []);

    let ast = dump(&compilation, DumpStage::Ast);
    let lines: Vec<&str> = ast.lines().collect();
    let block = lines
        .iter()
        .position(|line| line.starts_with("  comptime block: "))
        .unwrap();
    assert_eq!(
        lines[block],
        "  comptime block: comptime0 comptime@5:1 @ 53..128 committed"
    );
    // `answer` follows the block, before `main`.
    let answer = lines
        .iter()
        .position(|line| line.ends_with("injected by comptime@5:1 at 6:5"))
        .unwrap();
    // The seventeen functions of `core` (decision 0033-core-library-and-prelude, §2, §4) are
    // `fn2`–`fn18` in the store.
    assert!(lines[answer].starts_with("  function: fn19 @ "), "{ast}");
    let main = lines
        .iter()
        .position(|line| line.contains("\"main\""))
        .unwrap();
    assert!(block < answer && answer < main, "{ast}");
    // The AST stage reports only lexical and syntax diagnostics.
    assert_eq!(
        compilation.dump_diagnostics(DumpStage::Ast).unwrap().len(),
        0
    );

    let bir = dump(&compilation, DumpStage::BirWithComptime);
    // The BIR numbers the functions in the order of the constructed program.
    assert!(
        bir.contains("function fn1 answer() ~> I32 { // injected by comptime@5:1 at 6:5\n"),
        "{bir}"
    );
    // Functions written in the source have no comment; `port` ran at compile time only, so it
    // follows the evaluation units (decision 0033-core-library-and-prelude, §14).
    let (_, called) = bir
        .split_once("// functions called at compile time\n")
        .unwrap();
    assert!(called.contains("function fn0 port() ~> I32 {\n"), "{bir}");
}

#[test]
fn the_ast_dump_shows_a_block_rolled_back_by_a_denied_read() {
    let (_dir, compilation) = load_port(INJECT_AND_READ_PORT, &[], "8080");
    // The denied read and the unresolved `answer` in `main`.
    let codes: Vec<String> = diagnostics(&compilation)
        .into_iter()
        .map(|(code, _)| code)
        .collect();
    assert_eq!(codes, ["E0045", "E0005"]);

    let ast = dump(&compilation, DumpStage::Ast);
    assert!(
        ast.contains("  comptime block: comptime0 comptime@5:1 @ 53..128 rolled back\n"),
        "{ast}"
    );
    // The rolled-back injection is not part of the constructed program.
    assert!(!ast.contains("injected by"), "{ast}");
    assert_eq!(
        compilation.dump_diagnostics(DumpStage::Ast).unwrap().len(),
        0
    );
}

#[test]
fn the_ast_dump_shows_a_block_that_is_not_performed() {
    let (_dir, compilation) = load_port(
        "comptime {\n    missing();\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
        &[],
        "8080",
    );
    let ast = dump(&compilation, DumpStage::Ast);
    assert!(
        ast.contains("  comptime block: comptime0 comptime@1:1 @ 0..27 not performed\n"),
        "{ast}"
    );
}

#[test]
fn every_hook_run_ends_its_class_with_its_outcome() {
    // Decision 0026 §14 (#404): one `hook:` line per run at the end of its class, also for a
    // run that rolled back (`spin` exceeds the call-depth limit) and one that was not performed
    // (`wrong` has the signature `(T: Type) ~> I32`); a class without runs has no such line.
    let (_dir, compilation) = load(
        "hooks.bs",
        "init {
    on_class_complete(spin);
    on_class_complete(wrong);
    on_class_complete(add_tag);
}

function spin(T: Type) ~> Unit {
    spin(T);
}

function wrong(T: Type) ~> I32 {
    0
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { 7 } }`);
}

class Point {
    x: I32;
}

function main() ~> I32 {
    Point::tag()
}
",
    );
    let ast = dump(&compilation, DumpStage::Ast);
    let (_, point) = ast.split_once("class: class0 \"Point\"").unwrap();
    // In a single file, the note names no file.
    assert!(
        // The functions of `core` precede the injected one in the store.
        point.contains("    function: fn21 @ 242..269 injected by Point::hook@4:5 at 16:5\n"),
        "{ast}"
    );
    assert!(
        point.contains(
            "    hook: Point::hook@2:5 spin rolled back\n    \
             hook: Point::hook@3:5 wrong not performed\n    \
             hook: Point::hook@4:5 add_tag committed\n  function:"
        ),
        "{ast}"
    );
    assert_eq!(ast.matches("hook:").count(), 3, "{ast}");
}

#[test]
fn every_attribute_run_ends_its_class_before_the_hook_runs() {
    // Decision 0036 §16 (#498): one `attribute:` line per attribute run at the end of its class,
    // before the `hook:` lines, with the unit, the handler and the outcome; an attribute whose
    // path names no handler shows its path as written. Injected members name the attribute run.
    let (_dir, compilation) = load(
        "attributes.bs",
        "init {
    on_class_complete(add_tag);
}

[[add_tag]]
[[nothing]]
[[wrong]]
class Point {
    x: I32;
}

function wrong(T: Type) ~> I32 {
    0
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { 7 } }`);
}

function main() ~> I32 {
    Point::tag()
}
",
    );
    let ast = dump(&compilation, DumpStage::Ast);
    let (_, point) = ast.split_once("class: class0 \"Point\"").unwrap();
    assert!(
        point.contains("injected by Point::attribute@5:3 at 17:5\n"),
        "{ast}"
    );
    assert!(
        point.contains(
            "    attribute: Point::attribute@5:3 add_tag committed\n    \
             attribute: Point::attribute@6:3 nothing not performed\n    \
             attribute: Point::attribute@7:3 wrong not performed\n    \
             hook: Point::hook@2:5 add_tag rolled back\n  function:"
        ),
        "{ast}"
    );
}
