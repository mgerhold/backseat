//! Tests of `backseat run` that run the built executable (decision 0028-ide-semantic-services,
//! §14): it builds like `build`, runs the program with the arguments after `--` and exits with
//! the program's status.
//!
//! Every test works in a fresh temporary directory, which is the working directory of the
//! executable, and names its input by a relative path (or by none). Building needs `clang` and
//! `ld.lld` on `PATH` and `BACKSEAT_MUSL_DIR`, as provided by the Nix dev shell. The tests of
//! arguments, the inherited environment and `E0075` (a built program that cannot be started)
//! link with the fake linker `tests/support/fake-linker`, which writes a shell script as the
//! program.
#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// The reference program of Milestone 3a.1 `examples/hi.bs`: prints `Hi`.
const HI: &str = include_str!("../../../examples/hi.bs");

/// The Milestone 1 reference program `examples/answer.bs`: exits with status 42.
const ANSWER: &str = include_str!("../../../examples/answer.bs");

/// A program with a syntax error and a semantic error.
const INVALID: &str = "function answer() I32 { 42 }\nfunction main() ~> I32 { missing() }\n";

/// A program that ends itself with the signal 15 (`SIGTERM`).
const TERMINATED: &str = "unsafe extern function raise(signal: I32) ~> I32;\n\n\
     function main() ~> I32 {\n    unsafe {\n        raise(15);\n        0\n    }\n}\n";

/// A valid project `shapes_demo` whose program prints `Hi` and exits with status 7: `main`
/// imports `greet` from `census`.
const PROJECT: &[(&str, &str)] = &[
    ("shapes_demo/project.bs", "project shapes_demo;\n"),
    (
        "shapes_demo/src/main.bs",
        "import census::greet;\n\nfunction main() ~> I32 {\n    greet()\n}\n",
    ),
    (
        "shapes_demo/src/census.bs",
        "unsafe extern function putchar(c: I32) ~> I32;\n\n\
         export function greet() ~> I32 {\n    unsafe {\n        putchar(72);\n        \
         putchar(105);\n        putchar(10)\n    };\n    7\n}\n",
    ),
];

/// The fake linker driver of the tests (see the module documentation).
const FAKE_LINKER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/fake-linker");

/// Exit status for compile errors, I/O errors and programs that cannot be started.
const EXIT_FAILURE: i32 = 1;

/// Exit status for an invalid command line.
const EXIT_USAGE: i32 = 2;

/// A temporary working directory for the `backseat` executable.
struct Workspace {
    /// The directory; removed when the workspace is dropped.
    dir: TempDir,
}

impl Workspace {
    /// Creates a workspace with the files `files` (relative path and contents).
    fn with_files(files: &[(&str, &str)]) -> Self {
        let workspace = Self {
            dir: TempDir::new().unwrap(),
        };
        for (name, text) in files {
            let path = workspace.path(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        workspace
    }

    /// The path `name` in the workspace.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// A command that runs `backseat` with `args` in the directory `cwd` of the workspace, with
    /// `BACKSEAT_LINKER`, `BACKSEAT_LLD` and `NO_COLOR` removed from its environment.
    fn command_in(&self, cwd: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_backseat"));
        command
            .args(args)
            .current_dir(self.path(cwd))
            .env_remove("BACKSEAT_LINKER")
            .env_remove("BACKSEAT_LLD")
            .env_remove("NO_COLOR")
            .stdin(Stdio::null());
        command
    }

    /// Runs `backseat` with `args` in the workspace.
    fn backseat(&self, args: &[&str]) -> Output {
        self.command_in("", args).output().unwrap()
    }

    /// A command that runs `backseat run --target x86_64-unknown-linux-gnu` with `args` in the
    /// workspace and links with the fake linker.
    fn run_with_fake_linker(&self, args: &[&str]) -> Command {
        let mut command = self.command_in("", &["run", "--target", "x86_64-unknown-linux-gnu"]);
        command
            .args(args)
            .env("BACKSEAT_LINKER", FAKE_LINKER)
            .env_remove("BACKSEAT_FAKE_NO_EXEC");
        command
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Asserts that `output` printed `Hi` and nothing on stderr, and exited with `status`.
fn assert_hi(output: &Output, status: i32) {
    assert_eq!(output.status.code(), Some(status), "{}", stderr(output));
    assert_eq!(stdout(output), "Hi\n");
    assert_eq!(stderr(output), "");
}

/// Asserts that the file `path` exists.
fn assert_exists(path: &Path) {
    assert!(path.is_file(), "{} was not built", path.display());
}

#[test]
fn run_builds_and_runs_a_single_file() {
    let workspace = Workspace::with_files(&[("examples/hi.bs", HI)]);
    assert_hi(&workspace.backseat(&["run", "examples/hi.bs"]), 0);
    // The output path of `build`: next to the source file.
    assert_exists(&workspace.path("examples/hi"));
}

#[test]
fn run_exits_with_the_status_of_the_program() {
    let workspace = Workspace::with_files(&[("answer.bs", ANSWER)]);
    let output = workspace.backseat(&["run", "answer.bs"]);
    assert_eq!(output.status.code(), Some(42), "{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "");
}

#[test]
fn run_exits_with_128_plus_the_signal_that_ended_the_program() {
    let workspace = Workspace::with_files(&[("terminated.bs", TERMINATED)]);
    let output = workspace.backseat(&["run", "terminated.bs"]);
    assert_eq!(output.status.code(), Some(128 + 15), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
}

#[test]
fn run_builds_and_runs_a_project_by_directory_by_project_file_and_without_argument() {
    let workspace = Workspace::with_files(PROJECT);
    assert_hi(&workspace.backseat(&["run", "shapes_demo"]), 7);
    assert_exists(&workspace.path("shapes_demo/build/shapes_demo"));
    std::fs::remove_dir_all(workspace.path("shapes_demo/build")).unwrap();

    assert_hi(&workspace.backseat(&["run", "shapes_demo/project.bs"]), 7);
    assert_exists(&workspace.path("shapes_demo/build/shapes_demo"));
    std::fs::remove_dir_all(workspace.path("shapes_demo/build")).unwrap();

    assert_hi(
        &workspace
            .command_in("shapes_demo", &["run"])
            .output()
            .unwrap(),
        7,
    );
    assert_exists(&workspace.path("shapes_demo/build/shapes_demo"));
}

#[test]
fn run_selects_its_input_like_build() {
    let workspace = Workspace::with_files(&[("prog.txt", "")]);
    let output = workspace.backseat(&["run"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert!(
        stderr(&output)
            .starts_with("[E0062] Error: no `project.bs` found in the current directory"),
        "{}",
        stderr(&output)
    );
    let output = workspace.backseat(&["run", "prog.txt"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(
        stderr(&output),
        "[E0026] Error: expected a Backseat source file with the extension `.bs` or a project \
         directory, found `prog.txt`\n"
    );
}

#[test]
fn run_passes_the_arguments_after_the_separator_and_its_environment() {
    let workspace = Workspace::with_files(&[("hi.bs", HI)]);
    let output = workspace
        .run_with_fake_linker(&["hi.bs", "--", "first", "two words", "--target", ""])
        .env("BACKSEAT_RUN_TEST", "inherited")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let cwd = workspace.dir.path().canonicalize().unwrap();
    assert_eq!(
        stdout(&output),
        format!(
            "cwd: {}\nvariable: inherited\n[first]\n[two words]\n[--target]\n[]\n",
            cwd.display()
        )
    );
}

#[test]
fn a_failed_build_runs_nothing() {
    // An executable of an earlier build must not run either.
    let workspace = Workspace::with_files(&[("hi.bs", HI)]);
    assert_hi(&workspace.backseat(&["run", "hi.bs"]), 0);
    std::fs::write(workspace.path("hi.bs"), INVALID).unwrap();
    let output = workspace.backseat(&["run", "hi.bs", "--", "argument"]);
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&output), "");
    let error = stderr(&output);
    assert!(
        error.ends_with("\nError: could not compile `hi.bs` due to 2 errors\n"),
        "{error}"
    );
    // The diagnostics and the summary are those of `build`.
    let build = workspace.backseat(&["build", "hi.bs"]);
    assert_eq!(build.status.code(), Some(EXIT_FAILURE));
    assert_eq!(error, stderr(&build));
}

#[test]
fn run_writes_to_and_runs_the_output_path() {
    let workspace = Workspace::with_files(&[("hi.bs", HI)]);
    // A path without a directory is run in the working directory, not searched on `PATH`.
    assert_hi(&workspace.backseat(&["run", "hi.bs", "-o", "program"]), 0);
    assert_exists(&workspace.path("program"));
    assert!(!workspace.path("hi").exists());
    std::fs::create_dir(workspace.path("out")).unwrap();
    assert_hi(
        &workspace.backseat(&["run", "--output", "out/program", "hi.bs"]),
        0,
    );
    assert_exists(&workspace.path("out/program"));
}

#[test]
fn run_builds_for_the_target() {
    let workspace = Workspace::with_files(&[("hi.bs", HI)]);
    assert_hi(
        &workspace.backseat(&["run", "hi.bs", "--target", "x86_64-unknown-linux-gnu"]),
        0,
    );
    let output = workspace.backseat(&["run", "hi.bs", "--target", "aarch64-unknown-linux-gnu"]);
    assert_eq!(output.status.code(), Some(EXIT_USAGE));
    assert!(
        stderr(&output).contains("supported target triples"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_program_that_cannot_be_started_is_e0075() {
    let workspace = Workspace::with_files(PROJECT);
    let output = workspace
        .run_with_fake_linker(&["shapes_demo"])
        .env("BACKSEAT_FAKE_NO_EXEC", "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(EXIT_FAILURE));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "[E0075] Error: could not start `shapes_demo/build/shapes_demo`: Permission denied (os \
         error 13)\n"
    );
}
