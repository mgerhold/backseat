//! The subcommand `fmt`: formats source files in place with `backseat-fmt`, or only checks them
//! with `--check` (decision 0008, §7).
//!
//! Each file is processed on its own, in the order given; a problem with one file does not stop
//! the others. Everything is reported to a writer (stderr in the executable) in the format of
//! the other commands:
//!
//! - A file that cannot be read, is not valid UTF-8, is too large or does not have the
//!   extension `.bs` is reported as an error without a source location and left unchanged,
//!   with the message and code of the driver's error for the same cause (`E0026`–`E0029`).
//! - The lexical and syntax diagnostics of a file are rendered like the compiler's and followed
//!   by the summary ``Error: could not format `<file>` completely due to <n> error(s)``, which
//!   has no code. Only the functions without errors are formatted; the file is still written.
//! - With `--check`, nothing is written, and every file whose formatted text differs is
//!   reported as ``[E0035] Error: `<file>` would be reformatted``.
//! - A file that cannot be written is reported with the code `E0031`.
//!
//! A file is rewritten only if its formatted text differs from its text. The command fails if
//! any file was reported.

use std::io::Write;
use std::path::Path;

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer, Severity};
use backseat_driver::DriverError;

use crate::args::FmtArgs;
use crate::codes;
use crate::commands::Outcome;

/// The extension of Backseat source files, without the dot.
const SOURCE_EXTENSION: &str = "bs";

/// Runs `backseat fmt`: formats (or with `--check`, checks) every file and reports to `out`.
pub(crate) fn fmt(args: &FmtArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let mut outcome = Outcome::Success;
    for path in &args.files {
        if format_file(path, args.check, color, out) == Outcome::Failure {
            outcome = Outcome::Failure;
        }
    }
    outcome
}

/// Formats (or with `check`, checks) the file at `path` and reports its problems to `out`.
fn format_file(path: &Path, check: bool, color: ColorMode, out: &mut impl Write) -> Outcome {
    let name = path.display().to_string();
    let text = match read_source(path) {
        Ok(text) => text,
        Err(error) => return report(&error.to_string(), error.code(), color, out),
    };
    let mut sources = SourceMap::new();
    let file = match sources.add(name.as_str(), text.as_str()) {
        Ok(file) => file,
        Err(error) => {
            let error = DriverError::Source(error);
            return report(&error.to_string(), error.code(), color, out);
        }
    };
    let formatted = match backseat_fmt::format(file, &text) {
        Ok(formatted) => formatted,
        Err(error) => return report(&error.to_string(), codes::SOURCE_LIMIT, color, out),
    };

    let mut outcome = Outcome::Success;
    let renderer = Renderer::new(&sources, color);
    for diagnostic in formatted.diagnostics() {
        // A failure to write (e.g. a closed pipe) is not reported; the exit status still is.
        let _ = renderer.render(diagnostic, out);
    }
    if formatted.diagnostics().has_errors() {
        let errors = formatted.diagnostics().count(Severity::Error);
        summarize(&summary_message(&name, errors), color, out);
        outcome = Outcome::Failure;
    }
    if formatted.text() != text {
        if check {
            let message = format!("`{name}` would be reformatted");
            report(&message, codes::NOT_FORMATTED, color, out);
            outcome = Outcome::Failure;
        } else if let Err(error) = std::fs::write(path, formatted.text()) {
            let message = format!("cannot write the source file {name}: {error}");
            report(&message, codes::UNWRITABLE_OUTPUT, color, out);
            outcome = Outcome::Failure;
        }
    }
    outcome
}

/// Reads the source file at `path`, which must have the extension `.bs` (exact and
/// case-sensitive, as for `check` and `build`). The errors are those of the driver, with the
/// same messages and codes.
fn read_source(path: &Path) -> Result<String, DriverError> {
    if path
        .extension()
        .is_none_or(|extension| extension != SOURCE_EXTENSION)
    {
        return Err(DriverError::NotBackseatSource {
            path: path.to_owned(),
        });
    }
    let bytes = std::fs::read(path).map_err(|source| DriverError::ReadInput {
        path: path.to_owned(),
        source,
    })?;
    String::from_utf8(bytes).map_err(|error| DriverError::InvalidUtf8 {
        path: path.to_owned(),
        source: error.utf8_error(),
    })
}

/// The summary message for `file` with `errors` error diagnostics.
fn summary_message(file: &str, errors: usize) -> String {
    let noun = if errors == 1 { "error" } else { "errors" };
    format!("could not format `{file}` completely due to {errors} {noun}")
}

/// Renders an error with `message` and `code` and without a source location to `out` and
/// returns [`Outcome::Failure`].
fn report(
    message: &str,
    code: impl Into<DiagnosticCode>,
    color: ColorMode,
    out: &mut impl Write,
) -> Outcome {
    let diagnostic = Diagnostic::error(message).with_code(code);
    let _ = Renderer::new(&SourceMap::new(), color).render(&diagnostic, out);
    Outcome::Failure
}

/// Renders the summary of a file with syntax errors, `message`, to `out`. The summary is not a
/// diagnostic of its own and has no code.
fn summarize(message: &str, color: ColorMode, out: &mut impl Write) {
    let _ = Renderer::new(&SourceMap::new(), color).render(&Diagnostic::error(message), out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_errors_in_singular_and_plural() {
        assert_eq!(
            summary_message("answer.bs", 1),
            "could not format `answer.bs` completely due to 1 error"
        );
        assert_eq!(
            summary_message("src/answer.bs", 2),
            "could not format `src/answer.bs` completely due to 2 errors"
        );
    }
}
