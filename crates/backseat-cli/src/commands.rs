//! The subcommands `check` and `build`: they call the driver, render diagnostics and errors to
//! a writer (stderr in the executable) and return the [`Outcome`] of the command.
//!
//! Errors that are not diagnostics of the program ([`DriverError`]) are rendered as diagnostics
//! without a source location, with the same renderer and color mode, so all output on stderr
//! has one format.
//!
//! If a command fails because the program has errors, a summary follows the diagnostics, in the
//! same `Error:` format: ``Error: could not compile `<file>` due to <n> error(s)``, where `<file>`
//! is the path as given on the command line and `<n>` counts the error diagnostics (warnings and
//! notes are not counted). Successful commands and failures that are not errors in the program
//! print no summary.

use std::io::Write;

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, Renderer, Severity};
use backseat_driver::{BuildOptions, BuildOutcome, Compilation, DriverError, LinkerDriver};

use crate::args::{BuildArgs, CheckArgs};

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

/// Runs `backseat check`: loads and analyzes the file and renders its diagnostics to `out`.
pub(crate) fn check(args: &CheckArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let compilation = match Compilation::load(&args.file) {
        Ok(compilation) => compilation,
        Err(error) => return report_error(&error, color, out),
    };
    render_diagnostics(&compilation, color, out);
    if compilation.has_errors() {
        report_compile_failure(&compilation, color, out)
    } else {
        Outcome::Success
    }
}

/// Runs `backseat build`: loads the file, renders its diagnostics to `out` and, if it has no
/// errors, builds the executable with the linker driver selected by the environment
/// ([`LinkerDriver::from_environment`]). Nothing but diagnostics and errors is written.
pub(crate) fn build(args: &BuildArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let compilation = match Compilation::load(&args.file) {
        Ok(compilation) => compilation,
        Err(error) => return report_error(&error, color, out),
    };
    render_diagnostics(&compilation, color, out);
    let options = BuildOptions {
        linker: LinkerDriver::from_environment(),
        output: args.output.clone(),
        ..BuildOptions::default()
    };
    match compilation.build(&options) {
        Ok(BuildOutcome::Executable(_)) => Outcome::Success,
        Ok(BuildOutcome::HasErrors) => report_compile_failure(&compilation, color, out),
        Err(error) => report_error(&error, color, out),
    }
}

/// Renders all diagnostics of `compilation` to `out`.
fn render_diagnostics(compilation: &Compilation, color: ColorMode, out: &mut impl Write) {
    let renderer = Renderer::new(compilation.sources(), color);
    for diagnostic in compilation.diagnostics() {
        // A failure to write (e.g. a closed pipe) is not reported; the exit status still is.
        let _ = renderer.render(diagnostic, out);
    }
}

/// Renders the summary of a compilation that failed because of errors in the program to `out`
/// and returns [`Outcome::Failure`].
fn report_compile_failure(
    compilation: &Compilation,
    color: ColorMode,
    out: &mut impl Write,
) -> Outcome {
    let errors = compilation
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.severity() == Severity::Error)
        .count();
    let summary = Diagnostic::error(summary_message(
        &compilation.path().display().to_string(),
        errors,
    ));
    let _ = Renderer::new(&SourceMap::new(), color).render(&summary, out);
    Outcome::Failure
}

/// The summary message for `file` with `errors` error diagnostics.
fn summary_message(file: &str, errors: usize) -> String {
    let noun = if errors == 1 { "error" } else { "errors" };
    format!("could not compile `{file}` due to {errors} {noun}")
}

/// Renders `error` to `out` and returns [`Outcome::Failure`].
fn report_error(error: &DriverError, color: ColorMode, out: &mut impl Write) -> Outcome {
    let diagnostic = error_diagnostic(error.to_string(), matches!(error, DriverError::Internal(_)));
    let _ = Renderer::new(&SourceMap::new(), color).render(&diagnostic, out);
    Outcome::Failure
}

/// The diagnostic that reports a driver error with `message`; an internal compiler error gets a
/// note that it is a compiler bug.
fn error_diagnostic(message: String, internal: bool) -> Diagnostic {
    let diagnostic = Diagnostic::error(message);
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
        let diagnostic = error_diagnostic("internal compiler error: oops".to_owned(), true);
        assert_eq!(
            render(&diagnostic),
            "Error: internal compiler error: oops\n  Note: this is a bug in the Backseat \
             compiler; please report it at https://github.com/mgerhold/backseat/issues\n"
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
    fn other_errors_have_no_note() {
        let diagnostic = error_diagnostic("cannot read".to_owned(), false);
        assert_eq!(render(&diagnostic), "Error: cannot read\n");
    }
}
