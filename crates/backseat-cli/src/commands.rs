//! The subcommands `check`, `build` and `dump`: they call the driver, render diagnostics and
//! errors to a writer (stderr in the executable) and return the [`Outcome`] of the command.
//! `dump` writes its dump text to a second writer (stdout in the executable).
//!
//! Each command takes one optional path, whose kind selects the mode (decision
//! 0025-modules-imports-and-the-scheduler, §2; [`Compilation::open`]): a `.bs` file other than
//! `project.bs` is compiled on its own, a directory or a `project.bs` is a project, and without a
//! path the current directory must hold `project.bs` (`E0062` otherwise). Diagnostics of a
//! project are rendered with the file of their primary label, in the order of the driver:
//! those without location first, then `project.bs`, then the modules in module-path order.
//!
//! Errors that are not diagnostics of the program ([`DriverError`]) are rendered as diagnostics
//! without a source location, with the same renderer and color mode, so all output on stderr
//! has one format. They carry the code of their cause ([`DriverError::code`]); a failure to
//! write the dump to stdout has the code `E0031` of other unwritable outputs.
//!
//! If a command fails because the program has errors, a summary follows the diagnostics, in the
//! same `Error:` format: ``Error: could not compile `<name>` due to <n> error(s)``, where `<name>`
//! is the source file's path as given on the command line, the project's name, or, for a project
//! without a valid `project` declaration, its directory, and `<n>` counts the shown error
//! diagnostics
//! (warnings and notes are not counted; `dump` shows only the diagnostics of its stage). The
//! summary is not a diagnostic of its own and has no code. Successful commands and failures that
//! are not errors in the program print no summary.

use std::io::Write;

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer, Severity};
use backseat_driver::{
    BuildOptions, BuildOutcome, Compilation, DriverError, DumpOutcome, DumpStage, Installation,
};

use crate::args::{self, BuildArgs, CheckArgs, DumpArgs};
use crate::codes;

/// The note attached to internal compiler errors.
const INTERNAL_ERROR_NOTE: &str = concat!(
    "this is a bug in the Backseat compiler; please report it at ",
    env!("CARGO_PKG_REPOSITORY"),
    "/issues"
);

/// How a command ended; the executable maps it to its exit status.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Outcome {
    /// The command succeeded; the program may have warnings.
    Success,
    /// The program has errors, or the command failed (I/O, linking, internal compiler error).
    Failure,
}

/// Runs `backseat check`: loads and analyzes the file or the project and renders its
/// diagnostics to `out`.
pub(crate) fn check(args: &CheckArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let compilation = match Compilation::open(args.path.as_deref()) {
        Ok(compilation) => compilation,
        Err(error) => return report_error(&error, color, out),
    };
    let diagnostics = match compilation.diagnostics() {
        Ok(diagnostics) => diagnostics,
        Err(error) => return report_error(&error, color, out),
    };
    render_diagnostics(&compilation, diagnostics, color, out);
    if has_errors(diagnostics) {
        report_compile_failure(&compilation, diagnostics, color, out)
    } else {
        Outcome::Success
    }
}

/// Runs `backseat build`: loads the file or the project, renders its diagnostics to `out` and,
/// if it has no errors, builds the executable for the target of `--target` with the linkers and
/// the musl directory selected by the environment and the compiler's installation
/// ([`BuildOptions::from_environment`]: `BACKSEAT_LINKER`, `BACKSEAT_LLD`, `BACKSEAT_MUSL_DIR`,
/// then the files bundled in the installation of this binary, [`Installation::from_current_exe`],
/// decision 0030-distributable-compiler, §5). The executable goes to `-o`, or by
/// default to `<project directory>/build/<name>` or next to the source file. Nothing but
/// diagnostics and errors is written.
pub(crate) fn build(args: &BuildArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let compilation = match Compilation::open(args.path.as_deref()) {
        Ok(compilation) => compilation,
        Err(error) => return report_error(&error, color, out),
    };
    let diagnostics = match compilation.diagnostics() {
        Ok(diagnostics) => diagnostics,
        Err(error) => return report_error(&error, color, out),
    };
    render_diagnostics(&compilation, diagnostics, color, out);
    let installation = Installation::from_current_exe();
    let options = BuildOptions {
        output: args.output.clone(),
        ..BuildOptions::from_environment(args.target, installation.as_ref())
    };
    match compilation.build(&options) {
        Ok(BuildOutcome::Executable(_)) => Outcome::Success,
        Ok(BuildOutcome::HasErrors) => {
            report_compile_failure(&compilation, diagnostics, color, out)
        }
        Err(error) => report_error(&error, color, out),
    }
}

/// Runs `backseat dump`: loads the file or the project, renders the diagnostics of the requested
/// stage to `err` and writes the dump of the stage to `out`. A project's tokens and CST start
/// with `project.bs`, and its tokens, CST and AST show every module under a heading.
///
/// The driver selects the diagnostics of the stage ([`Compilation::dump_diagnostics`]): lexical
/// for tokens, lexical and syntax for CST and AST, all for BIR and LLVM IR. Only they are shown
/// and counted for the exit status and the summary. Tokens, CST and AST are written also for a
/// file with errors, which still fails with the summary after the diagnostics. BIR and LLVM IR
/// need a file without errors; otherwise nothing is written to `out`. With `--comptime` (only
/// accepted for BIR), the compile-time evaluation units follow the BIR
/// ([`DumpStage::BirWithComptime`]). LLVM IR is lowered for the target of `--target` (default
/// `x86_64-unknown-linux-musl`).
///
/// If `out` is closed early (a broken pipe, e.g. `backseat dump cst a.bs | head`), the rest of
/// the dump is dropped quietly and the outcome is the one the command would otherwise have. Any
/// other failure to write the dump is reported as an error and fails the command.
pub(crate) fn dump(
    args: &DumpArgs,
    color: ColorMode,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Outcome {
    let compilation = match Compilation::open(args.path.as_deref()) {
        Ok(compilation) => compilation,
        Err(error) => return report_error(&error, color, err),
    };
    let stage = driver_stage(args.stage, args.comptime);
    let diagnostics = match compilation.dump_diagnostics(stage) {
        Ok(diagnostics) => diagnostics,
        Err(error) => return report_error(&error, color, err),
    };
    render_diagnostics(&compilation, &diagnostics, color, err);
    let mut outcome = Outcome::Success;
    match compilation.dump(stage, args.target) {
        Ok(DumpOutcome::Text(text)) => {
            let written = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            if let Some(message) = write_error_message(written) {
                let diagnostic = error_diagnostic(message, codes::UNWRITABLE_OUTPUT, false);
                let _ = Renderer::new(&SourceMap::new(), color).render(&diagnostic, err);
                outcome = Outcome::Failure;
            }
        }
        Ok(DumpOutcome::HasErrors) => {}
        Err(error) => return report_error(&error, color, err),
    }
    if has_errors(&diagnostics) {
        report_compile_failure(&compilation, &diagnostics, color, err)
    } else {
        outcome
    }
}

/// The error message for the result of writing the dump to stdout, or `None` if writing
/// succeeded or the reader closed the pipe ([`std::io::ErrorKind::BrokenPipe`]), which ends the
/// dump quietly.
fn write_error_message(written: std::io::Result<()>) -> Option<String> {
    match written {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            Some(format!("cannot write the dump to stdout: {error}"))
        }
        _ => None,
    }
}

/// The driver's dump stage for the command-line value `stage` and the flag `--comptime`
/// (`comptime`), which argument parsing accepts only for `bir`.
const fn driver_stage(stage: args::DumpStage, comptime: bool) -> DumpStage {
    match stage {
        args::DumpStage::Tokens => DumpStage::Tokens,
        args::DumpStage::Cst => DumpStage::Cst,
        args::DumpStage::Ast => DumpStage::Ast,
        args::DumpStage::Bir if comptime => DumpStage::BirWithComptime,
        args::DumpStage::Bir => DumpStage::Bir,
        args::DumpStage::LlvmIr => DumpStage::LlvmIr,
    }
}

/// Renders `diagnostics`, which refer to the sources of `compilation`, to `out`.
fn render_diagnostics(
    compilation: &Compilation,
    diagnostics: &[Diagnostic],
    color: ColorMode,
    out: &mut impl Write,
) {
    let renderer = Renderer::new(compilation.sources(), color);
    for diagnostic in diagnostics {
        // A failure to write (e.g. a closed pipe) is not reported; the exit status still is.
        let _ = renderer.render(diagnostic, out);
    }
}

/// Whether `diagnostics` contain an error.
fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == Severity::Error)
}

/// Renders the summary of a compilation that failed because of the errors in `diagnostics` (the
/// shown diagnostics of the program) to `out` and returns [`Outcome::Failure`].
fn report_compile_failure(
    compilation: &Compilation,
    diagnostics: &[Diagnostic],
    color: ColorMode,
    out: &mut impl Write,
) -> Outcome {
    let errors = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity() == Severity::Error)
        .count();
    let summary = Diagnostic::error(summary_message(&compilation.display_name(), errors));
    let _ = Renderer::new(&SourceMap::new(), color).render(&summary, out);
    Outcome::Failure
}

/// The summary message for `file` with `errors` error diagnostics.
fn summary_message(file: &str, errors: usize) -> String {
    let noun = if errors == 1 { "error" } else { "errors" };
    format!("could not compile `{file}` due to {errors} {noun}")
}

/// Renders `error` to `out` and returns [`Outcome::Failure`].
pub(crate) fn report_error(error: &DriverError, color: ColorMode, out: &mut impl Write) -> Outcome {
    let _ = Renderer::new(&SourceMap::new(), color).render(&driver_error_diagnostic(error), out);
    Outcome::Failure
}

/// The diagnostic without location that reports `error`, with its code, note and help; an
/// internal compiler error gets a note that it is a compiler bug.
fn driver_error_diagnostic(error: &DriverError) -> Diagnostic {
    let mut diagnostic = error_diagnostic(
        error.to_string(),
        error.code(),
        matches!(error, DriverError::Internal(_)),
    );
    if let Some(note) = error.note() {
        diagnostic = diagnostic.with_note(note);
    }
    if let Some(help) = error.help() {
        diagnostic = diagnostic.with_help(help);
    }
    diagnostic
}

/// The diagnostic that reports an error with `message` and `code`; an internal compiler error
/// gets a note that it is a compiler bug.
fn error_diagnostic(
    message: String,
    code: impl Into<DiagnosticCode>,
    internal: bool,
) -> Diagnostic {
    let diagnostic = Diagnostic::error(message).with_code(code);
    if internal {
        diagnostic.with_note(INTERNAL_ERROR_NOTE)
    } else {
        diagnostic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders `diagnostic` without color.
    fn render(diagnostic: &Diagnostic) -> String {
        let mut out = Vec::new();
        Renderer::new(&SourceMap::new(), ColorMode::Disabled)
            .render(diagnostic, &mut out)
            .unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn internal_error_is_reported_as_compiler_bug() {
        let diagnostic =
            error_diagnostic("internal compiler error: oops".to_owned(), "E0034", true);
        assert_eq!(
            render(&diagnostic),
            "[E0034] Error: internal compiler error: oops\n  Note: this is a bug in the Backseat \
             compiler; please report it at https://github.com/mgerhold/backseat/issues\n"
        );
    }

    #[test]
    fn internal_errors_of_the_driver_say_internal_compiler_error_once() {
        // The CLI never cancels; a canceled analysis is the internal error that a library
        // caller can provoke through the driver.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/comptime-answer.bs"
        );
        let mut compilation = Compilation::load(path).unwrap();
        let cancellation = backseat_driver::CancellationFlag::default();
        compilation.set_execution_policy(backseat_driver::ExecutionPolicy {
            cancellation: cancellation.clone(),
            ..backseat_driver::ExecutionPolicy::default()
        });
        cancellation.cancel();
        let error = compilation.diagnostics().unwrap_err();

        let mut out = Vec::new();
        assert_eq!(
            report_error(&error, ColorMode::Disabled, &mut out),
            Outcome::Failure
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "[E0034] Error: internal compiler error: the analysis was canceled\n  Note: this is a \
             bug in the Backseat compiler; please report it at \
             https://github.com/mgerhold/backseat/issues\n"
        );
    }

    #[test]
    fn summary_counts_errors_in_singular_and_plural() {
        assert_eq!(
            summary_message("answer.bs", 1),
            "could not compile `answer.bs` due to 1 error"
        );
        assert_eq!(
            summary_message("src/answer.bs", 2),
            "could not compile `src/answer.bs` due to 2 errors"
        );
    }

    #[test]
    fn broken_pipe_ends_the_dump_quietly() {
        assert_eq!(write_error_message(Ok(())), None);
        let broken_pipe = std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        assert_eq!(write_error_message(Err(broken_pipe)), None);
    }

    #[test]
    fn other_write_errors_are_reported() {
        let error = std::io::Error::new(std::io::ErrorKind::StorageFull, "no space left");
        assert_eq!(
            write_error_message(Err(error)).as_deref(),
            Some("cannot write the dump to stdout: no space left")
        );
    }

    #[test]
    fn other_errors_have_no_note() {
        let diagnostic = error_diagnostic("cannot read".to_owned(), "E0027", false);
        assert_eq!(render(&diagnostic), "[E0027] Error: cannot read\n");
    }
}
