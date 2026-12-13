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
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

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

#[test]
fn compile_time_programs_check_without_diagnostics() {
    // The reference programs of Milestone 2 (decision 0009). Checking evaluates them.
    let dir = TempDir::new().unwrap();
    for (name, text) in [
        (
            "comptime-answer.bs",
            "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer()\n}\n",
        ),
        (
            "comptime-let.bs",
            "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n",
        ),
    ] {
        let compilation = Compilation::load(write_file(&dir, name, text)).unwrap();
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
    let path = write_file(
        &dir,
        "comptime-answer.bs",
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer()\n}\n",
    );
    let mut compilation = Compilation::load(&path).unwrap();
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
                "expected a Backseat source file with the extension `.bs`, found `{}`",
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
        "expected a Backseat source file with the extension `.bs`, found `tests/prog.txt`"
    );
}
