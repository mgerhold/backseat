//! Tests of checking a source file through the driver API: loading, diagnostics and the source
//! map they refer to, and a canceled analysis as an internal error. Checking does no LLVM work
//! and needs no linker.
#![cfg(test)]

use std::path::{Path, PathBuf};

use backseat_base::Target;
use backseat_diagnostics::DiagnosticCode;
use backseat_driver::{
    BuildOptions, CancellationFlag, Compilation, DriverError, DumpStage, ExecutionPolicy,
    InternalError,
};
use backseat_sema::Canceled;
use tempfile::TempDir;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// Writes `contents` to the file `name` in `dir` and returns its path.
fn write_file(dir: &TempDir, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn valid_file_has_no_diagnostics() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "answer.bs", REFERENCE_PROGRAM);

    let compilation = Compilation::load(&path).unwrap();

    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert!(!compilation.has_errors().unwrap());
    assert_eq!(compilation.path(), path);
    let file = compilation.sources().get(compilation.file()).unwrap();
    assert_eq!(file.name(), path.display().to_string());
    assert_eq!(file.text(), REFERENCE_PROGRAM);
    assert_eq!(compilation.parse().file(), compilation.file());
    assert_eq!(compilation.database().source_text(), REFERENCE_PROGRAM);
}

#[test]
fn invalid_file_reports_syntax_and_semantic_diagnostics() {
    let dir = TempDir::new().unwrap();
    // A syntax error (missing `~>`) and an unresolved call.
    let path = write_file(
        &dir,
        "invalid.bs",
        "function answer() I32 { 42 }\nfunction main() ~> I32 { missing() }\n",
    );

    let compilation = Compilation::load(&path).unwrap();

    assert!(compilation.has_errors().unwrap());
    let diagnostics = compilation.diagnostics().unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message().contains("expected `~>`")),
        "{diagnostics:#?}"
    );
    let unresolved = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message() == "cannot find `missing` in this file")
        .unwrap_or_else(|| panic!("{diagnostics:#?}"));
    assert_eq!(unresolved.code().map(DiagnosticCode::as_str), Some("E0005"));
    // The spans refer to the compilation's source map.
    let span = unresolved.primary_label().unwrap().span();
    assert_eq!(span.file(), compilation.file());
    let file = compilation.sources().get(span.file()).unwrap();
    let range = span.range();
    assert_eq!(
        file.text()
            .get(usize::from(range.start())..usize::from(range.end())),
        Some("missing")
    );
}

/// The path of the example `name` in the repository's `examples/` directory. Tests read the
/// examples from their own paths (not copies), so that changes to them are tested.
fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

#[test]
fn compile_time_examples_check_without_diagnostics() {
    // The reference programs of Milestone 2 (decision 0009), Milestone 3a (decision 0016) and
    // Milestone 3b (decision 0021).
    // Checking evaluates them and runs their compile-time blocks.
    for name in [
        "comptime-answer.bs",
        "comptime-let.bs",
        "inject-answer.bs",
        "inject-helper.bs",
        "reflect.bs",
    ] {
        let compilation = Compilation::load(example(name)).unwrap();
        assert_eq!(compilation.diagnostics().unwrap(), [], "{name}");
    }
}

#[test]
fn check_reports_failed_compile_time_evaluations() {
    // Checking evaluates every compile-time expression, so a failed evaluation is reported
    // without building.
    let dir = TempDir::new().unwrap();
    let path = write_file(
        &dir,
        "recursion.bs",
        "function f() ~> I32 {\n    f()\n}\n\nfunction main() ~> I32 {\n    comptime f()\n}\n",
    );

    let compilation = Compilation::load(&path).unwrap();

    let [diagnostic] = compilation.diagnostics().unwrap() else {
        panic!(
            "expected one diagnostic: {:#?}",
            compilation.diagnostics().unwrap()
        );
    };
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0043"));
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation exceeded the call depth limit of 1024"
    );
    assert!(compilation.has_errors().unwrap());
}

#[test]
fn a_canceled_analysis_is_an_internal_error() {
    // The driver itself never cancels (decision 0011, §3); its caller cancels through a clone
    // of the flag of the configured policy.
    let dir = TempDir::new().unwrap();
    let mut compilation = Compilation::load(example("comptime-answer.bs")).unwrap();
    let cancellation = CancellationFlag::default();
    compilation.set_execution_policy(ExecutionPolicy {
        cancellation: cancellation.clone(),
        ..ExecutionPolicy::default()
    });
    cancellation.cancel();

    let assert_canceled = |error: DriverError| {
        assert!(
            matches!(
                error,
                DriverError::Internal(InternalError::Canceled(Canceled))
            ),
            "{error:?}"
        );
        assert_eq!(error.code().as_str(), "E0034");
        assert_eq!(
            error.to_string(),
            "internal compiler error: the analysis was canceled"
        );
    };
    assert_canceled(compilation.diagnostics().unwrap_err());
    assert_canceled(compilation.has_errors().unwrap_err());
    assert_canceled(compilation.dump_diagnostics(DumpStage::Bir).unwrap_err());
    assert_canceled(
        compilation
            .dump_diagnostics(DumpStage::BirWithComptime)
            .unwrap_err(),
    );
    let target = Target::x86_64_unknown_linux_gnu();
    assert_canceled(compilation.dump(DumpStage::Bir, target).unwrap_err());
    assert_canceled(
        compilation
            .dump(DumpStage::BirWithComptime, target)
            .unwrap_err(),
    );
    assert_canceled(compilation.dump(DumpStage::LlvmIr, target).unwrap_err());
    let options = BuildOptions {
        output: Some(dir.path().join("comptime-answer")),
        ..BuildOptions::default()
    };
    assert_canceled(compilation.build(&options).unwrap_err());
    assert!(!dir.path().join("comptime-answer").exists());

    // Nothing was memoized: after the reset, the file checks without diagnostics.
    cancellation.reset();
    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert!(!compilation.has_errors().unwrap());
}

#[test]
fn missing_entry_point_is_reported_by_check() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "lib.bs", "function answer() ~> I32 { 42 }\n");

    let compilation = Compilation::load(&path).unwrap();

    let codes: Vec<_> = compilation
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
        .collect();
    assert_eq!(codes, [Some("E0001".to_owned())]);
}

#[test]
fn missing_file_is_read_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("missing.bs");

    let error = Compilation::load(&path).unwrap_err();

    let DriverError::ReadInput {
        path: error_path,
        source,
    } = &error
    else {
        panic!("unexpected error: {error:?}");
    };
    assert_eq!(error_path, &path);
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    assert!(
        error
            .to_string()
            .starts_with(&format!("cannot read the source file {}: ", path.display())),
        "{error}"
    );
}

#[test]
fn directory_is_read_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("directory.bs");
    std::fs::create_dir(&path).unwrap();

    let error = Compilation::load(&path).unwrap_err();

    assert!(
        matches!(&error, DriverError::ReadInput { path: error_path, .. } if *error_path == path),
        "{error:?}"
    );
}

#[test]
fn invalid_utf8_is_reported() {
    let dir = TempDir::new().unwrap();
    let path = write_file(
        &dir,
        "latin1.bs",
        b"function main() ~> I32 { 42 } // \xE4\n",
    );

    let error = Compilation::load(&path).unwrap_err();

    let DriverError::InvalidUtf8 {
        path: error_path,
        source,
    } = &error
    else {
        panic!("unexpected error: {error:?}");
    };
    assert_eq!(error_path, &path);
    assert_eq!(source.valid_up_to(), 33);
    assert_eq!(
        error.to_string(),
        format!(
            "the source file {} is not valid UTF-8: invalid utf-8 sequence of 1 bytes from index 33",
            path.display()
        )
    );
}

#[test]
fn input_without_bs_extension_is_rejected() {
    let dir = TempDir::new().unwrap();
    // A valid program under a name without the exact extension `.bs`. The extension is checked
    // before the file is read, so a missing file is reported the same way.
    for name in [
        "prog.txt",
        "answer",
        "answer.BS",
        "answer.bs.txt",
        ".bs",
        "missing.rs",
    ] {
        let path = dir.path().join(name);
        if name != "missing.rs" {
            std::fs::write(&path, REFERENCE_PROGRAM).unwrap();
        }

        let error = Compilation::load(&path).unwrap_err();

        assert!(
            matches!(&error, DriverError::NotBackseatSource { path: error_path } if *error_path == path),
            "{name}: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "expected a Backseat source file with the extension `.bs` or a project directory, found `{}`",
                path.display()
            )
        );
    }
}

#[test]
fn relative_path_is_reported_as_given() {
    // The manifest directory of this crate is the working directory of integration tests.
    let path = Path::new("tests/prog.txt");

    let error = Compilation::load(path).unwrap_err();

    assert_eq!(
        error.to_string(),
        "expected a Backseat source file with the extension `.bs` or a project directory, found `tests/prog.txt`"
    );
}

/// The code, the one-based line and column of the primary label, and the notes of the only
/// diagnostic of the file `text`; fails if there is not exactly one.
fn single_diagnostic(text: &str) -> (String, (u32, u32), Vec<String>) {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "program.bs", text);
    let compilation = Compilation::load(&path).unwrap();
    let diagnostics = compilation.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic: {diagnostics:#?}");
    };
    let span = diagnostic.primary_label().unwrap().span();
    assert_eq!(span.file(), compilation.file(), "{diagnostic:#?}");
    let position = compilation
        .sources()
        .line_col(span.file(), span.range().start())
        .unwrap();
    (
        diagnostic.code().unwrap().as_str().to_owned(),
        (position.line() + 1, position.column() + 1),
        diagnostic.notes().to_vec(),
    )
}

#[test]
fn errors_in_expanded_code_of_created_static_functions_name_the_function() {
    // Regression test for #533: the function of an evaluation error in a created type was looked
    // up at the primary label before the label moved from the literal of `core`'s transformer to
    // the use, so the note named only the type, "in `class@2:5`".
    const MAKE: &str = "function Make() ~> Type {
    class {
        function get() ~> I32 {
            comptime 2147483647 + 1
        }
    }
}
";
    let callers = [
        // The program's own analysis of the created type.
        "function user() ~> I32 {\n    Make()::get()\n}\n",
        // The diagnostics that construction keeps (#529).
        "comptime {\n    Make()::get();\n}\n",
        "comptime {\n    Memoize(Make)()::get();\n}\n",
        "class Point {\n    comptime {\n        Make()::get();\n    }\n}\n",
        "function on_done(T: Type) ~> Unit {\n    Make()::get();\n}\n\n\
         comptime {\n    on_class_complete(on_done);\n}\n\n\
         class Point {\n    x: I32;\n}\n",
        "function mark(T: Type) ~> Unit {\n    Make()::get();\n}\n\n\
         [[mark]]\nclass Point {\n    x: I32;\n}\n",
    ];
    for caller in callers {
        let text = format!("{MAKE}\n{caller}\nfunction main() ~> I32 {{\n    0\n}}\n");
        assert_eq!(
            single_diagnostic(&text),
            (
                "E0082".to_owned(),
                (4, 22),
                vec!["in `get` of `class@2:5`".to_owned()]
            ),
            "{text}"
        );
    }
    // The expansion of a user-defined operator whose output uses `core`'s `+`: the label stays
    // in the transformer's literal, but the use is in `get`.
    let text = "precedence Joining;

infix operator <+> (Joining, left) = plus;

function plus(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ 2147483647 + $(rhs) }`
}

function Make() ~> Type {
    class {
        function get() ~> I32 {
            comptime 0 <+> 1
        }
    }
}

function user() ~> I32 {
    Make()::get()
}

function main() ~> I32 {
    0
}
";
    assert_eq!(
        single_diagnostic(text),
        (
            "E0082".to_owned(),
            (6, 8),
            vec!["in `get` of `class@10:5`".to_owned()]
        )
    );
}

#[test]
fn errors_outside_the_bodies_of_created_static_functions_keep_their_notes() {
    // Guard for #533: an error in a module-level function that `get` calls at compile time is not
    // in a static function of the type, in expanded code as before (`E0082`, an arithmetic
    // overflow) and in written code (`E0050`, an extern function called at compile time).
    let text = "function overflow(x: I32) ~> I32 {
    2147483647 + x
}

function Make() ~> Type {
    class {
        function get() ~> I32 {
            comptime overflow(1)
        }
    }
}

function user() ~> I32 {
    Make()::get()
}

function main() ~> I32 {
    0
}
";
    assert_eq!(
        single_diagnostic(text),
        (
            "E0082".to_owned(),
            (2, 5),
            vec!["in `class@6:5`".to_owned()]
        )
    );
    let text = "unsafe extern function putchar(c: I32) ~> I32;

function emit() ~> I32 {
    unsafe { putchar(65) }
}

function Make() ~> Type {
    class {
        function get() ~> I32 {
            comptime emit()
        }
    }
}

function user() ~> I32 {
    Make()::get()
}

function main() ~> I32 {
    0
}
";
    let (code, _, notes) = single_diagnostic(text);
    assert_eq!(code, "E0050");
    assert!(notes.contains(&"in `class@8:5`".to_owned()), "{notes:?}");
}
