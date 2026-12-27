//! Tests of `backseat fmt` that run the built executable.
//!
//! Every test works in a fresh temporary directory, which is the working directory of the
//! executable, and passes the source files by relative paths, so messages show stable file
//! names.
#![cfg(test)]

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

/// The Milestone 1 reference program `examples/answer.bs`, which is formatted.
const FORMATTED: &str = include_str!("../../../examples/answer.bs");

/// The reference program before formatting.
const UNFORMATTED: &str = "function answer()~>I32{42}\nfunction main() ~> I32 { answer( ) }";

/// One valid and one erroneous function (the example of decision 0008).
const WITH_ERROR: &str = "function answer()~>I32{42}\n\nfunction main() I32 {\n  answer( )\n}\n";

/// [`WITH_ERROR`] after formatting: the erroneous function is kept byte-for-byte.
const WITH_ERROR_FORMATTED: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() I32 {\n  answer( )\n}\n";

/// Exit status for errors.
const EXIT_FAILURE: i32 = 1;

/// Exit status for an invalid command line.
const EXIT_USAGE: i32 = 2;

/// A temporary working directory for the `backseat` executable.
struct Workspace {
    /// The directory; removed when the workspace is dropped.
    dir: TempDir,
}

impl Workspace {
    /// Creates a workspace with the files `files` (name and contents).
    fn with_files(files: &[(&str, &str)]) -> Self {
        let workspace = Self {
            dir: TempDir::new().unwrap(),
        };
        for (name, text) in files {
            std::fs::write(workspace.path(name), text).unwrap();
        }
        workspace
    }

    /// The path `name` in the workspace.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The contents of the file `name`.
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    /// Sets the modification time of the file `name` to an hour ago and returns it.
    fn age(&self, name: &str) -> SystemTime {
        let time = SystemTime::now() - Duration::from_secs(3600);
        let file = std::fs::File::options()
            .write(true)
            .open(self.path(name))
            .unwrap();
        file.set_modified(time).unwrap();
        std::fs::metadata(self.path(name))
            .unwrap()
            .modified()
            .unwrap()
    }

    /// The modification time of the file `name`.
    fn modified(&self, name: &str) -> SystemTime {
        std::fs::metadata(self.path(name))
            .unwrap()
            .modified()
            .unwrap()
    }

    /// Runs `backseat` with `args` in the workspace, with `NO_COLOR` removed from its
    /// environment.
    fn backseat(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_backseat"))
            .args(args)
            .current_dir(self.dir.path())
            .env_remove("NO_COLOR")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

/// The stdout of `output`.
fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// The stderr of `output`.
fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Asserts that `output` succeeded and printed nothing.
fn assert_silent_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    assert_eq!(stdout(output), "");
    assert_eq!(stderr(output), "");
}

/// Asserts that `output` failed with exit status 1 and printed nothing to stdout, and returns
/// stderr.
fn assert_failure(output: &Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(EXIT_FAILURE),
        "{}",
        stderr(output)
    );
    assert_eq!(stdout(output), "");
    let error = stderr(output);
    assert!(!error.contains("panicked"), "unexpected panic:\n{error}");
    error
}

#[test]
fn fmt_rewrites_files_in_place_only_if_they_change() {
    let workspace = Workspace::with_files(&[("a.bs", UNFORMATTED), ("b.bs", FORMATTED)]);
    let unchanged = workspace.age("b.bs");
    assert_silent_success(&workspace.backseat(&["fmt", "a.bs", "b.bs"]));
    assert_eq!(workspace.read("a.bs"), FORMATTED);
    assert_eq!(workspace.read("b.bs"), FORMATTED);
    assert_eq!(
        workspace.modified("b.bs"),
        unchanged,
        "b.bs must not be rewritten"
    );
}

#[test]
fn fmt_check_reports_files_that_would_change_and_writes_nothing() {
    let workspace = Workspace::with_files(&[
        ("a.bs", UNFORMATTED),
        ("b.bs", FORMATTED),
        ("c.bs", "function main() ~> I32 {42}"),
    ]);
    let error = assert_failure(&workspace.backseat(&["fmt", "--check", "a.bs", "b.bs", "c.bs"]));
    assert_eq!(
        error,
        "[E0035] Error: `a.bs` would be reformatted\n\
         [E0035] Error: `c.bs` would be reformatted\n"
    );
    assert_eq!(workspace.read("a.bs"), UNFORMATTED);
    assert_eq!(workspace.read("b.bs"), FORMATTED);
}

#[test]
fn fmt_check_of_formatted_files_succeeds_silently() {
    let workspace = Workspace::with_files(&[("a.bs", FORMATTED), ("b.bs", "\n")]);
    assert_silent_success(&workspace.backseat(&["fmt", "a.bs", "--check", "b.bs"]));
}

#[test]
fn fmt_formats_valid_functions_of_file_with_syntax_errors() {
    let workspace = Workspace::with_files(&[("invalid.bs", WITH_ERROR)]);
    let error = assert_failure(&workspace.backseat(&["fmt", "invalid.bs"]));
    assert_eq!(workspace.read("invalid.bs"), WITH_ERROR_FORMATTED);
    insta::assert_snapshot!(error);
}

#[test]
fn fmt_check_reports_syntax_errors_and_changes() {
    let workspace = Workspace::with_files(&[("invalid.bs", WITH_ERROR)]);
    let error = assert_failure(&workspace.backseat(&["fmt", "--check", "invalid.bs"]));
    assert_eq!(workspace.read("invalid.bs"), WITH_ERROR);
    assert!(
        error.starts_with("[E0021] Error: expected `~>`, found `I32`\n"),
        "{error}"
    );
    assert!(
        error.ends_with(
            "Error: could not format `invalid.bs` completely due to 1 error\n\
             [E0035] Error: `invalid.bs` would be reformatted\n"
        ),
        "{error}"
    );

    // Once the valid functions are formatted, only the error is reported.
    std::fs::write(workspace.path("invalid.bs"), WITH_ERROR_FORMATTED).unwrap();
    let error = assert_failure(&workspace.backseat(&["fmt", "--check", "invalid.bs"]));
    assert!(!error.contains("would be reformatted"), "{error}");
    assert!(error.contains("could not format"), "{error}");
}

/// The reference program of Milestone 3b, `examples/reflect.bs`, which is formatted.
const REFLECT: &str = include_str!("../../../examples/reflect.bs");

#[test]
fn fmt_formats_classes() {
    // The reference program with its literal on one line and its class and field compressed.
    let compressed = "class Point{x:I32;\ncomptime { inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`); }\ny : I32 ;}\nfunction main() ~> I32 { Point :: seen() }";
    let workspace = Workspace::with_files(&[("reflect.bs", compressed)]);
    let error = assert_failure(&workspace.backseat(&["fmt", "--check", "reflect.bs"]));
    assert_eq!(error, "[E0035] Error: `reflect.bs` would be reformatted\n");
    assert_silent_success(&workspace.backseat(&["fmt", "reflect.bs"]));
    assert_eq!(workspace.read("reflect.bs"), REFLECT);
    assert_silent_success(&workspace.backseat(&["fmt", "--check", "reflect.bs"]));
}

#[test]
fn fmt_keeps_only_erroneous_class_members() {
    // Decision 0020, §12: the field with an initializer is kept as written, the rest of the
    // class is formatted.
    let workspace =
        Workspace::with_files(&[("point.bs", "class Point {\n  x : I32 = 0;\n  y:I32;\n}\n")]);
    let error = assert_failure(&workspace.backseat(&["fmt", "point.bs"]));
    assert_eq!(
        workspace.read("point.bs"),
        "class Point {\n  x : I32 = 0;\n  y: I32;\n}\n"
    );
    assert!(
        error.starts_with("[E0021] Error: expected `;`, found `=`\n"),
        "{error}"
    );
    assert!(
        error.ends_with("Error: could not format `point.bs` completely due to 1 error\n"),
        "{error}"
    );
}

#[test]
fn fmt_reports_files_it_cannot_format_and_continues() {
    let workspace = Workspace::with_files(&[
        ("answer.txt", UNFORMATTED),
        ("binary.bs", ""),
        ("a.bs", UNFORMATTED),
    ]);
    std::fs::write(workspace.path("binary.bs"), [0xff, 0xfe]).unwrap();
    std::fs::create_dir(workspace.path("dir.bs")).unwrap();
    let output = workspace.backseat(&[
        "fmt",
        "answer.txt",
        "missing.bs",
        "binary.bs",
        "dir.bs",
        "a.bs",
    ]);
    let error = assert_failure(&output);
    let lines: Vec<&str> = error.lines().collect();
    assert_eq!(lines.len(), 5, "{error}");
    assert_eq!(
        lines[0],
        "[E0026] Error: expected a Backseat source file with the extension `.bs` or a project \
         directory, found `answer.txt`"
    );
    assert!(lines[1].starts_with("[E0027] Error: cannot read the source file missing.bs: "));
    assert!(lines[2].starts_with("[E0028] Error: the source file binary.bs is not valid UTF-8: "));
    // A directory is a project, whatever its name (decision 0025 §2).
    assert_eq!(lines[3], "[E0062] Error: no `project.bs` found in `dir.bs`");
    assert_eq!(
        lines[4],
        "  Note: a project is a directory with `project.bs` and its modules in `src/`"
    );
    assert_eq!(workspace.read("answer.txt"), UNFORMATTED);
    assert_eq!(
        workspace.read("a.bs"),
        FORMATTED,
        "the valid file is still formatted"
    );
}

#[test]
fn fmt_reports_files_it_cannot_write() {
    let workspace = Workspace::with_files(&[("a.bs", UNFORMATTED)]);
    let path = workspace.path("a.bs");
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
        // Running with privileges that ignore file permissions (e.g. as root).
        return;
    }
    let error = assert_failure(&workspace.backseat(&["fmt", "a.bs"]));
    assert!(
        error.starts_with("[E0031] Error: cannot write the source file a.bs: "),
        "{error}"
    );
    assert_eq!(workspace.read("a.bs"), UNFORMATTED);
}

#[test]
fn fmt_with_an_unknown_option_is_a_usage_error() {
    let workspace = Workspace::with_files(&[]);
    for args in [&["fmt", "--unknown", "a.bs"][..], &["fmt", "--check=yes"]] {
        let output = workspace.backseat(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(stderr(&output).starts_with("error:"), "{args:?}");
    }
}

#[test]
fn fmt_help_documents_files_and_check() {
    let workspace = Workspace::with_files(&[]);
    let output = workspace.backseat(&["fmt", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = stdout(&output);
    for expected in [
        "[PATH]...",
        "project directories",
        "--check",
        "Exit status:",
    ] {
        assert!(help.contains(expected), "missing `{expected}`:\n{help}");
    }
    let help = stdout(&workspace.backseat(&["--help"]));
    assert!(help.contains("fmt"), "{help}");
}
