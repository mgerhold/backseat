//! Tests of `backseat check` and `backseat build` that run the built executable.
//!
//! Every test works in a fresh temporary directory, which is the working directory of the
//! executable, and passes the source file by a relative path, so diagnostics show a stable file
//! name. The environment variables the CLI reads (`BACKSEAT_LINKER`, `BACKSEAT_LLD`,
//! `NO_COLOR`) are set or removed explicitly for every child process, except
//! `BACKSEAT_MUSL_DIR`, which the child inherits unless a test removes it. The tests of the
//! bundled toolchain run the binary from a fake installation (decision
//! 0030-distributable-compiler, §4) below Cargo's target directory. Building needs `clang`
//! and `ld.lld` on `PATH` and `BACKSEAT_MUSL_DIR`, as provided by the Nix dev shell.
#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The reference program of Milestone 3a.1 `examples/hi.bs`.
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

/// A program with a syntax error and a semantic error.
const INVALID_PROGRAM: &str =
    "function answer() I32 { 42 }\nfunction main() ~> I32 { missing() }\n";

/// The fixture `tests/inject/name-injected-by-later-block.bs`: a block needs a name that only a
/// later block injects (decision 0016, Examples).
const NAME_INJECTED_BY_LATER_BLOCK: &str =
    include_str!("../../../tests/inject/name-injected-by-later-block.bs");

/// The fixture `tests/inject/denied-capability.bs`: a block injects `helper` and then reads an
/// environment variable, which the command line does not grant (decision 0015).
const DENIED_CAPABILITY: &str = include_str!("../../../tests/inject/denied-capability.bs");

/// The fixture `tests/comptime/extern-call-at-compile-time.bs`: `main` calls `shout` at compile
/// time, and `shout` calls the extern function `putchar` (decision 0017, Examples).
const EXTERN_CALL_AT_COMPILE_TIME: &str =
    include_str!("../../../tests/comptime/extern-call-at-compile-time.bs");

/// The fixture `tests/semantics/extern-call-outside-unsafe-block.bs` (decision 0017, Examples).
const EXTERN_CALL_OUTSIDE_UNSAFE_BLOCK: &str =
    include_str!("../../../tests/semantics/extern-call-outside-unsafe-block.bs");

/// The fixture `tests/semantics/lowercase-type-producing-function.bs`: a function that returns
/// `Type` with a lowercase name (decision 0019 §14, rejected programs).
const LOWERCASE_TYPE_PRODUCING_FUNCTION: &str =
    include_str!("../../../tests/semantics/lowercase-type-producing-function.bs");

/// The fixture `tests/semantics/self-referential-return-type.bs`: a return type that calls its
/// own function (#354).
const SELF_REFERENTIAL_RETURN_TYPE: &str =
    include_str!("../../../tests/semantics/self-referential-return-type.bs");

/// The static form of [`SELF_REFERENTIAL_RETURN_TYPE`] (#354).
const SELF_REFERENTIAL_STATIC_RETURN_TYPE: &str = "class P {\n    function Make() ~> P::Make() { I32 }\n}\n\n\
     function main() ~> I32 {\n    0\n}\n";

/// The fixture `tests/reflection/static-function-injected-later.bs`: a class-level block calls a
/// static function that only a later block of the class injects (decision 0021, Examples).
const STATIC_FUNCTION_INJECTED_LATER: &str =
    include_str!("../../../tests/reflection/static-function-injected-later.bs");

/// The fixture `tests/reflection/static-function-written-after-block.bs`: a class-level block
/// calls a static function written after it (decision 0021, Examples).
const STATIC_FUNCTION_WRITTEN_AFTER_BLOCK: &str =
    include_str!("../../../tests/reflection/static-function-written-after-block.bs");

/// The fixture `tests/factories/contains-itself.bs`: two declared classes that contain each
/// other (decision 0022, Examples).
const CONTAINS_ITSELF: &str = include_str!("../../../tests/factories/contains-itself.bs");

/// The fixture `tests/factories/created-type-contains-itself.bs`: a created type whose field
/// has the type `Self` (decision 0022 §5).
const CREATED_TYPE_CONTAINS_ITSELF: &str =
    include_str!("../../../tests/factories/created-type-contains-itself.bs");

/// The fixture `tests/factories/memoize-reentry.bs`: a memoized call that re-enters the miss of
/// its own key (decision 0022, Examples).
const MEMOIZE_REENTRY: &str = include_str!("../../../tests/factories/memoize-reentry.bs");

/// The fixture `tests/reflection/spliced-field-name.bs`: an error at a token that a splice
/// created without a span (decision 0021, Examples).
const SPLICED_FIELD_NAME: &str = include_str!("../../../tests/reflection/spliced-field-name.bs");

/// Exit status for compile errors, I/O errors and linker failures.
const EXIT_FAILURE: i32 = 1;

/// Exit status for an invalid command line.
const EXIT_USAGE: i32 = 2;

/// The longest time an executable built by a test may run.
const RUN_TIMEOUT: Duration = Duration::from_secs(30);

/// The escape sequence that starts every ANSI color sequence.
const ESCAPE: char = '\u{1b}';

/// A temporary working directory for the `backseat` executable.
struct Workspace {
    /// The directory; removed when the workspace is dropped.
    dir: TempDir,
}

impl Workspace {
    /// Creates an empty workspace.
    fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    /// Creates a workspace with the source file `name` containing `text`.
    fn with_file(name: &str, text: &str) -> Self {
        let workspace = Self::new();
        std::fs::write(workspace.path(name), text).unwrap();
        workspace
    }

    /// The path `name` in the workspace.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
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

    /// A command that runs `backseat` with `args` in the workspace, with `BACKSEAT_LINKER`,
    /// `BACKSEAT_LLD` and `NO_COLOR` removed from its environment.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_backseat"));
        command
            .args(args)
            .current_dir(self.dir.path())
            .env_remove("BACKSEAT_LINKER")
            .env_remove("BACKSEAT_LLD")
            .env_remove("NO_COLOR")
            .stdin(Stdio::null());
        command
    }

    /// Runs `backseat` with `args` in the workspace (see [`command`](Self::command)).
    fn backseat(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Asserts that `output` succeeded and printed nothing.
fn assert_silent_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    assert_eq!(stdout(output), "");
    assert_eq!(stderr(output), "");
}

/// Asserts that `output` failed with exit status 1, printed nothing to stdout and an error
/// with `code` containing `message` to stderr, and returns stderr.
fn assert_failure(output: &Output, code: &str, message: &str) -> String {
    assert_eq!(
        output.status.code(),
        Some(EXIT_FAILURE),
        "unexpected exit status"
    );
    assert_eq!(stdout(output), "");
    let error = stderr(output);
    assert!(
        error.starts_with(&format!("[{code}] Error: ")),
        "missing error {code}:\n{error}"
    );
    assert!(error.contains(message), "expected `{message}` in:\n{error}");
    assert!(!error.contains("panicked"), "unexpected panic:\n{error}");
    error
}

/// Runs `executable` and returns its exit status. Fails the test if it runs longer than
/// [`RUN_TIMEOUT`].
fn run(executable: &Path) -> ExitStatus {
    let mut child = Command::new(executable)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > RUN_TIMEOUT {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!(
                "{} did not exit within {RUN_TIMEOUT:?}",
                executable.display()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn check_accepts_valid_file_silently() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    assert_silent_success(&workspace.backseat(&["check", "answer.bs"]));
    assert_eq!(
        workspace.files(),
        ["answer.bs"],
        "check must not write files"
    );
}

#[test]
fn check_reports_a_chain_longer_than_the_nesting_limit_without_overflowing_the_stack() {
    // 301 nested evaluations on the CLI's main thread end in `E0044` (an evaluation nested too
    // deeply) at one site, since sema grows the stack on demand at each level (#470).
    let links = (0..300)
        .map(|index| {
            format!(
                "function f{index}() ~> I32 {{\n    comptime f{}()\n}}\n",
                index + 1
            )
        })
        .collect::<Vec<_>>()
        .concat();
    let text = format!(
        "{links}function f300() ~> I32 {{\n    comptime 300\n}}\nfunction main() ~> I32 {{ 0 }}\n"
    );
    let workspace = Workspace::with_file("chain.bs", &text);
    let output = workspace.backseat(&["check", "chain.bs"]);
    let error = assert_failure(
        &output,
        "E0044",
        "compile-time evaluation is nested more than 64 levels deep",
    );
    assert_eq!(error.matches("[E0044]").count(), 1, "{error}");
    assert!(error.contains("comptime f237()"), "{error}");
}

#[test]
fn check_reports_diagnostics_of_invalid_file() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let output = workspace.backseat(&["check", "invalid.bs"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&output), "");
    insta::assert_snapshot!(stderr(&output));
}

#[test]
fn a_label_inside_core_renders_with_the_core_source_name() {
    // Decision 0033 §13: locations inside `core` show as `<core>/core.bs:L:C`; the label
    // "intrinsic declared here" of `E0010` (a wrong number of arguments) points at the
    // declaration of `same_type` in `core`.
    let workspace = Workspace::with_file(
        "count.bs",
        "function main() ~> I32 {\n    comptime same_type(I32)\n}\n",
    );
    let output = workspace.backseat(&["check", "count.bs"]);
    let error = assert_failure(
        &output,
        "E0010",
        "intrinsic `same_type` takes 2 arguments but 1 argument was supplied",
    );
    let line = core_line("export function same_type(");
    assert!(
        error.contains(&format!("[ <core>/core.bs:{line}:17 ]")),
        "{error}"
    );
    assert!(
        error.contains("export function same_type(T: Type, U: Type) ~> I32;"),
        "{error}"
    );
    assert!(error.contains("intrinsic declared here"), "{error}");
}

/// The line of `core`'s source that starts with `start`, counted from 1.
fn core_line(start: &str) -> usize {
    include_str!("../../../library/core/core.bs")
        .lines()
        .position(|line| line.starts_with(start))
        .unwrap()
        + 1
}

/// `error` with the line `line` of `core` written as `L`, so that a snapshot survives changes
/// of `core` above the declaration it shows.
fn with_core_line(error: &str, line: usize) -> String {
    error
        .replace(&format!("<core>/core.bs:{line}:"), "<core>/core.bs:L:")
        .replace(
            &format!(" {line} │"),
            &format!(" {:>width$} │", "L", width = line.to_string().len()),
        )
}

#[test]
fn an_operand_of_the_wrong_type_in_cores_arithmetic_is_labeled_at_the_use() {
    // Decision 0034 §11, Examples "An operand of the wrong type in `core`'s arithmetic":
    // `E0012` (mismatched types) on `unit`, "expanded from this use of `+`" on the `+` and
    // "operator declared here" at `<core>/core.bs:L:C`; nothing points into `core`'s literal.
    let workspace = Workspace::with_file("unit.bs", "function main() ~> I32 {\n    unit + 1\n}\n");
    let output = workspace.backseat(&["check", "unit.bs"]);
    let error = assert_failure(
        &output,
        "E0012",
        "mismatched types: expected `I32`, found `Unit`",
    );
    let line = core_line("export infix operator + ");
    assert!(
        error.contains(&format!("[ <core>/core.bs:{line}:23 ]")),
        "{error}"
    );
    assert!(!error.contains("add_i32($(lhs)"), "{error}");
    insta::assert_snapshot!(with_core_line(&error, line));
}

#[test]
fn an_overflow_of_cores_arithmetic_is_labeled_at_the_use() {
    // Decision 0033 §6, decision 0034 §11: `E0082` (arithmetic overflow), "overflows here" on
    // the use as written, then the frame labels of decision 0010 §8 and the expansion labels.
    let workspace = Workspace::with_file(
        "overflow.bs",
        "function f(x: I32) ~> I32 {\n    x * 2\n}\n\n\
         function main() ~> I32 {\n    comptime f(2147483647)\n}\n",
    );
    let output = workspace.backseat(&["check", "overflow.bs"]);
    let error = assert_failure(
        &output,
        "E0082",
        "arithmetic overflow: `2147483647 * 2` does not fit in `I32`",
    );
    let line = core_line("export infix operator * ");
    assert!(error.contains("overflows here"), "{error}");
    assert!(error.contains("in `f`, called here"), "{error}");
    assert!(!error.contains("mul_i32($(lhs)"), "{error}");
    insta::assert_snapshot!(with_core_line(&error, line));
}

#[test]
fn the_smallest_value_written_as_a_literal_gets_the_help() {
    // Decision 0032 §16: `-2147483648` is `E0009` (an integer literal out of range) on
    // `2147483648`, with the help for the smallest `I32`.
    let workspace = Workspace::with_file(
        "smallest.bs",
        "function main() ~> I32 {\n    -2147483648\n}\n",
    );
    let output = workspace.backseat(&["check", "smallest.bs"]);
    let error = assert_failure(
        &output,
        "E0009",
        "integer literal `2147483648` is out of range for `I32`",
    );
    let line = core_line("export prefix operator - ");
    assert!(
        error.contains("Help: the smallest `I32` is written `-2147483647 - 1`"),
        "{error}"
    );
    insta::assert_snapshot!(with_core_line(&error, line));
}

#[test]
fn a_declaration_of_core_that_is_not_exported_gets_no_help_to_export_it() {
    // Decision 0035 §5 and its example "`core`'s transformers": `#core::add_i32` and
    // `core::add_i32` in a program are `E0067` (a declaration that is not exported), with
    // "declared here without `export`" in `core`, but without the help to add `export`, since
    // a program cannot change `core` (decision 0033 §2). Regression test: the help was given
    // (found during the validation of Milestone 4, #502).
    let workspace = Workspace::with_file(
        "private.bs",
        "function emit() ~> TokenSequence {\n    `{ #core::add_i32(1, 2) }`\n}\n\n\
         function main() ~> I32 {\n    core::add_i32(1, 2)\n}\n",
    );
    let output = workspace.backseat(&["check", "private.bs"]);
    let error = assert_failure(
        &output,
        "E0067",
        "function `add_i32` of module `core` is not exported",
    );
    assert_eq!(error.matches("[E0067]").count(), 2, "{error}");
    assert_eq!(
        error.matches("declared here without `export`").count(),
        2,
        "{error}"
    );
    assert!(!error.contains("add `export`"), "{error}");
}

#[test]
fn build_writes_executable_to_default_output() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    assert_silent_success(&workspace.backseat(&["build", "answer.bs"]));
    assert_eq!(workspace.files(), ["answer", "answer.bs"]);
    assert_eq!(run(&workspace.path("answer")).code(), Some(42));
}

#[test]
fn build_links_extern_functions_against_the_c_library() {
    // The reference program of Milestone 3a.1: `check` and `build` succeed silently, and the
    // executable prints `Hi` through `putchar` (decision 0017, Examples).
    let workspace = Workspace::with_file("hi.bs", FIRST_OUTPUT_PROGRAM);
    assert_silent_success(&workspace.backseat(&["check", "hi.bs"]));
    assert_silent_success(&workspace.backseat(&["build", "hi.bs"]));
    assert_eq!(workspace.files(), ["hi", "hi.bs"]);
    let output = Command::new(workspace.path("hi"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "Hi\n");
}

#[test]
fn build_reports_an_unresolved_extern_function_as_linking_failure() {
    // `check` does not detect a symbol that no library defines; the linker does (decision 0017
    // §6).
    let text = "unsafe extern function backseat_undefined_function() ~> Unit;\n\n\
                function main() ~> I32 {\n    unsafe {\n        backseat_undefined_function();\n        \
                0\n    }\n}\n";
    let workspace = Workspace::with_file("missing.bs", text);
    assert_silent_success(&workspace.backseat(&["check", "missing.bs"]));
    let error = assert_failure(
        &workspace.backseat(&["build", "missing.bs"]),
        "E0033",
        "linking failed (",
    );
    assert!(
        error.contains("undefined symbol: backseat_undefined_function"),
        "{error}"
    );
    assert_eq!(workspace.files(), ["missing.bs"]);
}

#[test]
fn build_writes_default_output_next_to_the_source_file() {
    // Decision 0025 §2 (owner R8.6): not into the working directory.
    let workspace = Workspace::new();
    std::fs::create_dir(workspace.path("examples")).unwrap();
    std::fs::write(workspace.path("examples/answer.bs"), REFERENCE_PROGRAM).unwrap();
    assert_silent_success(&workspace.backseat(&["build", "examples/answer.bs"]));
    assert_eq!(workspace.files(), ["examples"]);
    assert_eq!(run(&workspace.path("examples/answer")).code(), Some(42));
}

#[test]
fn build_rejects_a_default_output_that_is_a_directory() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    std::fs::create_dir(workspace.path("answer")).unwrap();
    let output = workspace.backseat(&["build", "answer.bs"]);
    assert_eq!(
        assert_failure(
            &output,
            "E0030",
            "the output path answer is an existing directory"
        ),
        "[E0030] Error: the output path answer is an existing directory\n  Help: choose the \
         output path with `-o`\n"
    );
}

#[test]
fn build_writes_executable_to_short_output_option() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    assert_silent_success(&workspace.backseat(&["build", "answer.bs", "-o", "program"]));
    assert_eq!(workspace.files(), ["answer.bs", "program"]);
    assert_eq!(run(&workspace.path("program")).code(), Some(42));
}

#[test]
fn build_writes_executable_to_long_output_option() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace.path("program");
    let output = output.to_str().unwrap();
    assert_silent_success(&workspace.backseat(&["build", "--output", output, "answer.bs"]));
    assert_eq!(workspace.files(), ["answer.bs", "program"]);
    assert_eq!(run(&workspace.path("program")).code(), Some(42));
}

#[test]
fn build_of_invalid_file_reports_diagnostics_and_writes_nothing() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let build = workspace.backseat(&["build", "invalid.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&build), "");
    let check = workspace.backseat(&["check", "invalid.bs"]);
    assert_eq!(
        stderr(&build),
        stderr(&check),
        "build and check report the same"
    );
    assert_eq!(workspace.files(), ["invalid.bs"]);
}

#[test]
fn build_runs_compile_time_blocks() {
    // A block that only calls functions runs while the program is
    // constructed; the program is built without it (#209).
    let workspace = Workspace::with_file(
        "blocks.bs",
        "function helper() ~> Unit { }\ncomptime { helper(); }\nfunction main() ~> I32 { 42 }\n",
    );
    assert_silent_success(&workspace.backseat(&["check", "blocks.bs"]));
    assert_silent_success(&workspace.backseat(&["build", "blocks.bs"]));
    assert_eq!(run(&workspace.path("blocks")).code(), Some(42));
}

#[test]
fn failing_compile_time_blocks_block_the_build() {
    // `check` now checks the body of a block, and `build` reports the same.
    let workspace = Workspace::with_file(
        "new.bs",
        "comptime { undefined(); }\nfunction main() ~> I32 { 0 }\n",
    );
    let check = workspace.backseat(&["check", "new.bs"]);
    assert_failure(&check, "E0005", "cannot find `undefined` in this file");
    let build = workspace.backseat(&["build", "new.bs"]);
    assert_failure(&build, "E0005", "cannot find `undefined` in this file");
    assert_eq!(workspace.files(), ["new.bs"]);

    // A block whose run fails is reported at the block.
    let workspace = Workspace::with_file(
        "recursion.bs",
        "function recurse() ~> I32 { recurse() }\ncomptime { recurse(); }\nfunction main() ~> I32 { 0 }\n",
    );
    let build = workspace.backseat(&["build", "recursion.bs"]);
    let error = assert_failure(
        &build,
        "E0043",
        "compile-time evaluation exceeded the call depth limit of 1024",
    );
    assert!(error.contains("recursion.bs:2:1"), "{error}");
    assert_eq!(workspace.files(), ["recursion.bs"]);
}

#[test]
fn check_and_build_report_a_name_injected_by_a_later_block() {
    // The kept `E0005` of the failed first block, with the label on the later block, the note
    // and the help (the snapshot is behavior: review every change by hand).
    let workspace = Workspace::with_file("later.bs", NAME_INJECTED_BY_LATER_BLOCK);
    let check = workspace.backseat(&["check", "later.bs"]);
    let error = assert_failure(&check, "E0005", "cannot find `answer` in this file");
    insta::assert_snapshot!(error);
    let build = workspace.backseat(&["build", "later.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&build), "");
    assert_eq!(stderr(&build), error, "build and check report the same");
    assert_eq!(workspace.files(), ["later.bs"]);
}

#[test]
fn build_reports_a_denied_capability() {
    // The command line grants no capability, so the read is denied (`E0045`), the block rolls
    // back its injection of `helper`, and `main`'s call of `helper` is `E0005`.
    let workspace = Workspace::with_file("denied.bs", DENIED_CAPABILITY);
    let build = workspace.backseat(&["build", "denied.bs"]);
    let error = assert_failure(
        &build,
        "E0045",
        "reading the environment variable `PORT` at compile time is not permitted",
    );
    insta::assert_snapshot!(error);
    assert_eq!(workspace.files(), ["denied.bs"]);
}

#[test]
fn check_and_build_report_an_extern_call_at_compile_time() {
    // `E0050` with the call chain: the refused call, the site that is evaluated at compile time
    // and the call of `shout` from it, with the note and the help (roadmap §5.1.1, criterion 4;
    // the snapshot is behavior: review every change by hand).
    let workspace = Workspace::with_file("shout.bs", EXTERN_CALL_AT_COMPILE_TIME);
    let check = workspace.backseat(&["check", "shout.bs"]);
    let error = assert_failure(&check, "E0050", "`putchar` can't be called at compile time");
    insta::assert_snapshot!(error);
    let build = workspace.backseat(&["build", "shout.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&build), "");
    assert_eq!(stderr(&build), error, "build and check report the same");
    assert_eq!(workspace.files(), ["shout.bs"]);
}

#[test]
fn check_and_build_report_a_return_type_that_calls_its_own_function() {
    // Regression test for #354: `check` reported nothing and `build` failed with the internal
    // error `E0034`. Now both report the cycle `E0041` on the return type, the static function
    // named qualified (#333; the snapshots are behavior: review every change by hand).
    for (name, text, form) in [
        (
            "make.bs",
            SELF_REFERENTIAL_RETURN_TYPE,
            "self_referential_return_type",
        ),
        (
            "static.bs",
            SELF_REFERENTIAL_STATIC_RETURN_TYPE,
            "self_referential_static_return_type",
        ),
    ] {
        let workspace = Workspace::with_file(name, text);
        let check = workspace.backseat(&["check", name]);
        let error = assert_failure(
            &check,
            "E0041",
            "compile-time evaluation depends on its own result",
        );
        assert!(!error.contains("E0034"), "{error}");
        insta::assert_snapshot!(form, error);
        let build = workspace.backseat(&["build", name]);
        assert_eq!(build.status.code(), Some(EXIT_FAILURE));
        assert_eq!(stdout(&build), "");
        assert_eq!(stderr(&build), error, "build and check report the same");
        assert_eq!(workspace.files(), [name]);
    }
}

#[test]
fn build_reports_a_call_outside_an_unsafe_block() {
    // `E0051` with the label on the extern declaration's `unsafe`, the note and the help
    // (roadmap §5.1.1, criterion 3; the snapshot is behavior: review every change by hand).
    let workspace = Workspace::with_file("outside.bs", EXTERN_CALL_OUTSIDE_UNSAFE_BLOCK);
    let build = workspace.backseat(&["build", "outside.bs"]);
    let error = assert_failure(
        &build,
        "E0051",
        "call of the unsafe function `putchar` requires an `unsafe` block",
    );
    insta::assert_snapshot!(error);
    assert_eq!(workspace.files(), ["outside.bs"]);
}

#[test]
fn check_reports_a_name_that_violates_the_naming_convention() {
    // `E0055` at the name, with the help that converts the first letter and the note with the
    // reason (decision 0020 §10 and §15, #334; the snapshot is behavior: review every change by
    // hand).
    let workspace = Workspace::with_file("box.bs", LOWERCASE_TYPE_PRODUCING_FUNCTION);
    let check = workspace.backseat(&["check", "box.bs"]);
    let error = assert_failure(
        &check,
        "E0055",
        "function `box` must start with an uppercase letter",
    );
    insta::assert_snapshot!(error);
}

/// Runs `check` and `build` on `text` as the file `name`, asserts that both fail with the same
/// error `code` containing `message` and write nothing, and returns the error.
fn check_and_build_fail_alike(name: &str, text: &str, code: &str, message: &str) -> String {
    let workspace = Workspace::with_file(name, text);
    let check = workspace.backseat(&["check", name]);
    let error = assert_failure(&check, code, message);
    let build = workspace.backseat(&["build", name]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&build), "");
    assert_eq!(stderr(&build), error, "build and check report the same");
    assert_eq!(workspace.files(), [name]);
    error
}

#[test]
fn check_and_build_report_a_static_function_of_a_later_block_or_written_later() {
    // `E0059` with the hint of decision 0021 §14: the label on the later block, the note and the
    // help; for a static function written after the block, the label on it, the note and the
    // help (#341; the snapshots are behavior: review every change by hand).
    for (name, text, form, function) in [
        (
            "later.bs",
            STATIC_FUNCTION_INJECTED_LATER,
            "static_function_injected_later",
            "seen",
        ),
        (
            "written.bs",
            STATIC_FUNCTION_WRITTEN_AFTER_BLOCK,
            "static_function_written_after_block",
            "later",
        ),
    ] {
        let error = check_and_build_fail_alike(
            name,
            text,
            "E0059",
            &format!("no static function `{function}` in class `Point`"),
        );
        insta::assert_snapshot!(form, error);
    }
}

#[test]
fn check_and_build_report_a_class_that_contains_itself() {
    // `E0061` with its chain: for declared classes the label on each further field of the cycle
    // and the note with the cycle; for a created type the call-stack and site labels (decision
    // 0022 §5, §11; #341; the snapshots are behavior: review every change by hand).
    for (name, text, form, class) in [
        ("cycle.bs", CONTAINS_ITSELF, "contains_itself", "A"),
        (
            "created.bs",
            CREATED_TYPE_CONTAINS_ITSELF,
            "created_type_contains_itself",
            "class@2:5",
        ),
    ] {
        let error = check_and_build_fail_alike(
            name,
            text,
            "E0061",
            &format!("class `{class}` contains itself"),
        );
        insta::assert_snapshot!(form, error);
    }
}

#[test]
fn check_and_build_report_a_memoized_call_that_reenters_its_own_key() {
    // `E0060` at the inner call, with the label on the call that first used the key (decision
    // 0022 §8, §11; #341; the snapshot is behavior: review every change by hand).
    let error = check_and_build_fail_alike(
        "again.bs",
        MEMOIZE_REENTRY,
        "E0060",
        "the call of `Memoize(Again)` with `(I32)` depends on its own result",
    );
    insta::assert_snapshot!(error);
}

#[test]
fn check_and_build_label_an_error_at_a_spliced_token_at_the_splice() {
    // The token `x` that `field_name` created has no span, so the error in the injected code is
    // labeled at the `$(…)`, with the injection labels (decision 0021 §8; #341; the snapshot is
    // behavior: review every change by hand).
    let error = check_and_build_fail_alike(
        "spliced.bs",
        SPLICED_FIELD_NAME,
        "E0005",
        "cannot find `x` in this file",
    );
    assert!(error.contains("spliced.bs:5:44"), "{error}");
    insta::assert_snapshot!(error);
}

#[test]
fn build_rejects_output_that_is_the_input() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace.backseat(&["build", "answer.bs", "-o", "answer.bs"]);
    assert_failure(&output, "E0030", "is the source file itself");
    assert_eq!(
        std::fs::read_to_string(workspace.path("answer.bs")).unwrap(),
        REFERENCE_PROGRAM
    );
}

#[test]
fn build_uses_linker_from_environment() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace
        .command(&["build", "answer.bs", "--target", "x86_64-unknown-linux-gnu"])
        .env("BACKSEAT_LINKER", "backseat-no-such-linker")
        .output()
        .unwrap();
    assert_failure(
        &output,
        "E0032",
        "linker driver `backseat-no-such-linker` not found; install Clang and LLD or set \
         BACKSEAT_LINKER",
    );
    assert_eq!(workspace.files(), ["answer.bs"]);
}

#[test]
fn empty_linker_variable_selects_default_linker() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace
        .command(&["build", "answer.bs", "--target", "x86_64-unknown-linux-gnu"])
        .env("BACKSEAT_LINKER", "")
        .output()
        .unwrap();
    assert_silent_success(&output);
    assert_eq!(run(&workspace.path("answer")).code(), Some(42));
}

#[test]
fn build_uses_lld_from_environment_for_the_default_target() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    // The glibc linker driver is not used for the default target.
    let output = workspace
        .command(&["build", "answer.bs"])
        .env("BACKSEAT_LINKER", "backseat-no-such-linker")
        .env("BACKSEAT_LLD", "backseat-no-such-lld")
        .output()
        .unwrap();
    assert_failure(
        &output,
        "E0032",
        "linker `backseat-no-such-lld` not found; install LLD or set BACKSEAT_LLD, or reinstall \
         backseat",
    );
    assert_eq!(workspace.files(), ["answer.bs"]);

    let output = workspace
        .command(&["build", "answer.bs"])
        .env("BACKSEAT_LINKER", "backseat-no-such-linker")
        .env("BACKSEAT_LLD", "")
        .output()
        .unwrap();
    assert_silent_success(&output);
    assert_eq!(run(&workspace.path("answer")).code(), Some(42));
}

#[test]
fn missing_or_empty_musl_dir_is_an_error_of_the_default_target_only() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let message = "the target `x86_64-unknown-linux-musl` needs the musl C library; set \
                   BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and \
                   `libc.a`, or reinstall backseat";
    let output = workspace
        .command(&["build", "answer.bs"])
        .env_remove("BACKSEAT_MUSL_DIR")
        .output()
        .unwrap();
    let error = assert_failure(&output, "E0032", message);
    assert!(!error.contains("could not compile"), "{error}");
    let output = workspace
        .command(&[
            "build",
            "answer.bs",
            "--target",
            "x86_64-unknown-linux-musl",
        ])
        .env("BACKSEAT_MUSL_DIR", "")
        .output()
        .unwrap();
    assert_failure(&output, "E0032", message);
    assert_eq!(workspace.files(), ["answer.bs"]);

    let output = workspace
        .command(&["build", "answer.bs", "--target", "x86_64-unknown-linux-gnu"])
        .env_remove("BACKSEAT_MUSL_DIR")
        .output()
        .unwrap();
    assert_silent_success(&output);
    assert_eq!(run(&workspace.path("answer")).code(), Some(42));
}

/// A fake installation of the compiler (decision 0030-distributable-compiler, §4) in a
/// temporary directory below Cargo's target directory: the built `backseat` as `bin/backseat`
/// (a hard link, or a copy where a link is not possible), and, if `bundled`, the `ld.lld` found
/// on `PATH` and the musl directory of `BACKSEAT_MUSL_DIR` as symbolic links in their bundled
/// places `lib/backseat/bin/ld.lld` and `lib/backseat/x86_64-unknown-linux-musl`.
struct FakeInstallation {
    /// The installation directory; removed when the installation is dropped.
    root: TempDir,
}

impl FakeInstallation {
    /// Creates the installation, with the bundled parts if `bundled`.
    fn new(bundled: bool) -> Self {
        let root = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        std::fs::create_dir(root.path().join("bin")).unwrap();
        let backseat = root.path().join("bin/backseat");
        if std::fs::hard_link(env!("CARGO_BIN_EXE_backseat"), &backseat).is_err() {
            std::fs::copy(env!("CARGO_BIN_EXE_backseat"), &backseat).unwrap();
        }
        if bundled {
            let lib = root.path().join("lib/backseat");
            std::fs::create_dir_all(lib.join("bin")).unwrap();
            std::os::unix::fs::symlink(program_on_path("ld.lld"), lib.join("bin/ld.lld")).unwrap();
            let musl = std::env::var_os("BACKSEAT_MUSL_DIR")
                .expect("BACKSEAT_MUSL_DIR is not set; run the tests in the Nix dev shell");
            std::os::unix::fs::symlink(musl, lib.join("x86_64-unknown-linux-musl")).unwrap();
        }
        Self { root }
    }

    /// The path `name` in the installation.
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// A command that runs the `backseat` at `program` with `args` in `workspace`, with
    /// `BACKSEAT_LLD`, `BACKSEAT_MUSL_DIR` and `NO_COLOR` removed and an empty `PATH`, so that
    /// only the bundled parts can be found.
    fn command(program: &Path, workspace: &Workspace, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(workspace.dir.path())
            .env_remove("BACKSEAT_LLD")
            .env_remove("BACKSEAT_MUSL_DIR")
            .env_remove("NO_COLOR")
            .env("PATH", "")
            .stdin(Stdio::null());
        command
    }
}

/// The path of the program `name` in the first directory of `PATH` that contains it.
fn program_on_path(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap();
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("`{name}` is not on PATH; run the tests in the Nix dev shell"))
}

#[test]
fn build_finds_the_bundled_toolchain_relative_to_the_binary() {
    // Decision 0030-distributable-compiler, §4 and §5: without the variables and without
    // `ld.lld` on `PATH`, the default target links with the `ld.lld` and the musl files of the
    // installation in which the binary is, also when it is started through a symbolic link.
    let installation = FakeInstallation::new(true);
    let links = TempDir::new().unwrap();
    let link = links.path().join("backseat");
    std::os::unix::fs::symlink(installation.path("bin/backseat"), &link).unwrap();
    for program in [installation.path("bin/backseat"), link] {
        let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
        let output = FakeInstallation::command(&program, &workspace, &["build", "answer.bs"])
            .output()
            .unwrap();
        assert_silent_success(&output);
        assert_eq!(run(&workspace.path("answer")).code(), Some(42));
    }
}

#[test]
fn build_prefers_the_variables_over_the_bundled_toolchain() {
    let installation = FakeInstallation::new(true);
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = FakeInstallation::command(
        &installation.path("bin/backseat"),
        &workspace,
        &["build", "answer.bs"],
    )
    .env("BACKSEAT_LLD", "backseat-no-such-lld")
    .output()
    .unwrap();
    assert_failure(
        &output,
        "E0032",
        "linker `backseat-no-such-lld` not found; install LLD or set BACKSEAT_LLD, or reinstall \
         backseat",
    );
    let output = FakeInstallation::command(
        &installation.path("bin/backseat"),
        &workspace,
        &["build", "answer.bs"],
    )
    .env("BACKSEAT_MUSL_DIR", workspace.path("no-such-musl"))
    .output()
    .unwrap();
    let error = assert_failure(&output, "E0033", "no-such-musl/rcrt1.o");
    assert!(!error.contains("reinstall"), "{error}");
    assert_eq!(workspace.files(), ["answer.bs"]);
}

#[test]
fn build_without_bundled_toolchain_falls_back_with_the_reinstall_hint() {
    // A binary outside a complete installation finds no bundled parts: `ld.lld` is looked up on
    // the (empty) `PATH`, and the missing musl directory is `E0032` (a part of the toolchain
    // that linking needs is not configured) with the reinstall hint.
    let installation = FakeInstallation::new(false);
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let program = installation.path("bin/backseat");
    let output = FakeInstallation::command(&program, &workspace, &["build", "answer.bs"])
        .output()
        .unwrap();
    assert_failure(
        &output,
        "E0032",
        "the target `x86_64-unknown-linux-musl` needs the musl C library; set BACKSEAT_MUSL_DIR \
         to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, or reinstall \
         backseat",
    );
    let musl = std::env::var_os("BACKSEAT_MUSL_DIR").unwrap();
    let output = FakeInstallation::command(&program, &workspace, &["build", "answer.bs"])
        .env("BACKSEAT_MUSL_DIR", musl)
        .output()
        .unwrap();
    assert_failure(
        &output,
        "E0032",
        "linker `ld.lld` not found; install LLD or set BACKSEAT_LLD, or reinstall backseat",
    );
    assert_eq!(workspace.files(), ["answer.bs"]);
}

#[test]
fn build_rejects_an_unsupported_target_as_usage_error() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace.backseat(&["build", "answer.bs", "--target", "x86_64-linux-musl"]);
    assert_eq!(output.status.code(), Some(EXIT_USAGE));
    let error = stderr(&output);
    assert!(
        error.contains("unsupported target triple \"x86_64-linux-musl\""),
        "{error}"
    );
    assert_eq!(workspace.files(), ["answer.bs"]);
}

#[test]
fn missing_input_file_is_an_error() {
    let workspace = Workspace::new();
    for command in ["check", "build"] {
        let output = workspace.backseat(&[command, "missing.bs"]);
        let error = assert_failure(&output, "E0027", "cannot read the source file missing.bs");
        assert_eq!(error.lines().count(), 1, "{error}");
    }
    assert_eq!(workspace.files(), Vec::<String>::new());
}

#[test]
fn input_without_bs_extension_is_an_error() {
    let workspace = Workspace::with_file("answer.txt", REFERENCE_PROGRAM);
    for command in ["check", "build"] {
        let output = workspace.backseat(&[command, "answer.txt"]);
        assert_eq!(
            assert_failure(&output, "E0026", "answer.txt"),
            "[E0026] Error: expected a Backseat source file with the extension `.bs` or a project \
             directory, found `answer.txt`\n"
        );
    }
    assert_eq!(workspace.files(), ["answer.txt"]);
}

#[test]
fn unreadable_input_is_an_error() {
    let workspace = Workspace::new();
    std::os::unix::fs::symlink(workspace.path("missing.bs"), workspace.path("dangling.bs"))
        .unwrap();
    assert_failure(
        &workspace.backseat(&["check", "dangling.bs"]),
        "E0027",
        "cannot read the source file dangling.bs",
    );
    // A directory is a project, whatever its name (decision 0025 §2).
    std::fs::create_dir(workspace.path("dir.bs")).unwrap();
    assert_failure(
        &workspace.backseat(&["check", "dir.bs"]),
        "E0062",
        "no `project.bs` found in `dir.bs`",
    );
    std::fs::write(workspace.path("binary.bs"), [0xff, 0xfe]).unwrap();
    assert_failure(
        &workspace.backseat(&["check", "binary.bs"]),
        "E0028",
        "the source file binary.bs is not valid UTF-8",
    );
}

#[test]
fn color_always_colors_diagnostics_and_errors() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    for args in [
        ["--color", "always", "check", "invalid.bs"],
        ["check", "invalid.bs", "--color", "always"],
        ["--color", "always", "check", "missing.bs"],
    ] {
        let output = workspace.backseat(&args);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE));
        assert!(stderr(&output).contains(ESCAPE), "{args:?}");
    }
}

#[test]
fn color_always_ignores_no_color() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let output = workspace
        .command(&["check", "--color", "always", "invalid.bs"])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(stderr(&output).contains(ESCAPE));
}

#[test]
fn color_never_and_auto_without_terminal_do_not_color() {
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let plain = stderr(&workspace.backseat(&["check", "invalid.bs"]));
    assert!(!plain.contains(ESCAPE));
    for color in ["never", "auto"] {
        let output = workspace.backseat(&["check", "--color", color, "invalid.bs"]);
        assert_eq!(stderr(&output), plain, "--color {color}");
        let output = workspace.backseat(&["check", "--color", color, "missing.bs"]);
        assert!(!stderr(&output).contains(ESCAPE), "--color {color}");
    }
}

#[test]
fn usage_errors_exit_with_status_2() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    for args in [
        &["check", "answer.bs", "extra.bs"][..],
        &["build", "answer.bs", "-o"],
        &["build", "answer.bs", "--output"],
        &["check", "answer.bs", "-o", "out"],
        &["check", "answer.bs", "--color", "sometimes"],
        &["--color", "check", "answer.bs"],
    ] {
        let output = workspace.backseat(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(stderr(&output).starts_with("error:"), "{args:?}");
    }
    assert_eq!(workspace.files(), ["answer.bs"]);
}

#[test]
fn help_documents_commands_options_and_exit_statuses() {
    let workspace = Workspace::new();
    let help = stdout(&workspace.backseat(&["--help"]));
    for expected in [
        "check",
        "build",
        "--color <WHEN>",
        "Exit status:",
        "  1  compile errors",
    ] {
        assert!(help.contains(expected), "missing `{expected}`:\n{help}");
    }
    for command in ["check", "build"] {
        let output = workspace.backseat(&[command, "--help"]);
        assert_eq!(output.status.code(), Some(0));
        let help = stdout(&output);
        for expected in [
            "[PATH]",
            "project directory",
            "--color",
            "NO_COLOR",
            "Exit status:",
        ] {
            assert!(help.contains(expected), "missing `{expected}`:\n{help}");
        }
    }
    let help = stdout(&workspace.backseat(&["build", "--help"]));
    assert!(help.contains("-o, --output <PATH>"), "{help}");
}

#[test]
fn compile_failure_ends_with_summary_of_error_count() {
    let workspace = Workspace::new();
    std::fs::create_dir(workspace.path("src")).unwrap();
    std::fs::write(
        workspace.path("src/lib.bs"),
        "function answer() ~> I32 { 42 }\n",
    )
    .unwrap();
    for command in ["check", "build"] {
        let output = workspace.backseat(&[command, "src/lib.bs"]);
        assert_eq!(output.status.code(), Some(EXIT_FAILURE), "{command}");
        let error = stderr(&output);
        assert!(error.starts_with("[E0001] Error: "), "{command}:\n{error}");
        assert!(
            error.ends_with("\nError: could not compile `src/lib.bs` due to 1 error\n"),
            "{command}:\n{error}"
        );
    }
    let workspace = Workspace::with_file("invalid.bs", INVALID_PROGRAM);
    let error = stderr(&workspace.backseat(&["build", "invalid.bs"]));
    assert!(
        error.ends_with("\nError: could not compile `invalid.bs` due to 2 errors\n"),
        "{error}"
    );
}

#[test]
fn failures_outside_the_program_print_no_summary() {
    let workspace = Workspace::with_file("answer.bs", REFERENCE_PROGRAM);
    let output = workspace
        .command(&["build", "answer.bs"])
        .env("BACKSEAT_LLD", "backseat-no-such-lld")
        .output()
        .unwrap();
    let error = assert_failure(&output, "E0032", "not found");
    assert!(!error.contains("could not compile"), "{error}");
    let error = assert_failure(
        &workspace.backseat(&["check", "missing.bs"]),
        "E0027",
        "cannot read",
    );
    assert!(!error.contains("could not compile"), "{error}");
}
