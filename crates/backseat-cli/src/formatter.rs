//! The subcommand `fmt`: formats source files and projects in place with `backseat-fmt`, or only
//! checks them with `--check` (decision 0008, §7; decision 0025-modules-imports-and-the-scheduler,
//! §2, §18).
//!
//! Each argument is of the kinds that `check` accepts: a `.bs` file other than `project.bs` is
//! formatted on its own; a directory or a `project.bs` formats `project.bs` (with
//! `backseat_fmt::format_project_file`) and every module of the project, which the walk of `src/`
//! finds (`backseat_project::discover`); without an argument, the project in the current
//! directory. So `backseat fmt src/vendor/project.bs` formats the project in `src/vendor/`, not
//! the module `vendor::project` alone. A file named by several arguments is formatted once.
//! Files that the walk leaves out are not formatted; `E0062` and `E0064` are reported and fail
//! the command.
//!
//! Each file is processed on its own, in the order given; a problem with one file does not stop
//! the others. Everything is reported to a writer (stderr in the executable) in the format of
//! the other commands:
//!
//! - An argument that is neither a `.bs` file nor a project, a directory without `project.bs`,
//!   and a file that cannot be read, is not valid UTF-8 or is too large are reported as errors
//!   without a source location and left unchanged, with the message and code of the driver's
//!   error for the same cause (`E0026`–`E0029`, `E0062`).
//! - The lexical and syntax diagnostics of a file are rendered like the compiler's and followed
//!   by the summary ``Error: could not format `<file>` completely due to <n> error(s)``, which
//!   has no code. Only the functions without errors are formatted; the file is still written.
//! - With `--check`, nothing is written, and every file whose formatted text differs is
//!   reported as ``[E0035] Error: `<file>` would be reformatted``.
//! - A file that cannot be written is reported with the code `E0031`.
//!
//! A file is rewritten only if its formatted text differs from its text. The command fails if
//! any file or argument was reported.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer, Severity};
use backseat_driver::DriverError;
use backseat_fmt::OperatorEnvironment;
use backseat_project::{Input, LoadError};

use crate::args::FmtArgs;
use crate::codes;
use crate::commands::{Outcome, report_error};

/// How a file is formatted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FileKind {
    /// A module or a single source file.
    Source,
    /// The project file `project.bs`.
    ProjectFile,
}

/// Runs `backseat fmt`: formats (or with `--check`, checks) every file of every argument and
/// reports to `out`.
pub(crate) fn fmt(args: &FmtArgs, color: ColorMode, out: &mut impl Write) -> Outcome {
    let arguments: Vec<Option<&Path>> = if args.paths.is_empty() {
        vec![None]
    } else {
        args.paths.iter().map(|path| Some(path.as_path())).collect()
    };
    let mut outcome = Outcome::Success;
    let mut formatted = HashSet::new();
    for argument in arguments {
        let files = match files_of(argument, color, out) {
            Ok((files, reported)) => {
                if reported {
                    outcome = Outcome::Failure;
                }
                files
            }
            Err(error) => {
                outcome = report_error(&DriverError::from(error), color, out);
                continue;
            }
        };
        for (path, kind) in files {
            let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !formatted.insert(key) {
                continue;
            }
            if format_file(&path, kind, args.check, color, out) == Outcome::Failure {
                outcome = Outcome::Failure;
            }
        }
    }
    outcome
}

/// The files that `argument` names, with their kinds, and whether `E0064` diagnostics of the
/// project were reported to `out`.
///
/// # Errors
///
/// The [`LoadError`] of an argument that is neither a `.bs` file nor a project (`E0026`), of a
/// directory without `project.bs` (`E0062`) and of a directory below `src/` that cannot be read.
fn files_of(
    argument: Option<&Path>,
    color: ColorMode,
    out: &mut impl Write,
) -> Result<(Vec<(PathBuf, FileKind)>, bool), LoadError> {
    let directory = match Input::select(argument)? {
        Input::SourceFile(path) => return Ok((vec![(path, FileKind::Source)], false)),
        Input::Project(directory) => directory,
    };
    let discovery = backseat_project::discover(&directory)?;
    let sources = SourceMap::new();
    let renderer = Renderer::new(&sources, color);
    for diagnostic in discovery.diagnostics() {
        let _ = renderer.render(diagnostic, out);
    }
    let files = std::iter::once((discovery.project_file(), FileKind::ProjectFile))
        .chain(
            discovery
                .modules()
                .iter()
                .map(|module| (module.file().to_owned(), FileKind::Source)),
        )
        .collect();
    Ok((files, !discovery.diagnostics().is_empty()))
}

/// Formats (or with `check`, checks) the file at `path` of the kind `kind` and reports its
/// problems to `out`.
fn format_file(
    path: &Path,
    kind: FileKind,
    check: bool,
    color: ColorMode,
    out: &mut impl Write,
) -> Outcome {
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
    let formatted = match kind {
        FileKind::Source => backseat_fmt::format(file, &text, &OperatorEnvironment::new()),
        FileKind::ProjectFile => backseat_fmt::format_project_file(file, &text),
    };
    let formatted = match formatted {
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

/// Reads the source file at `path`, which has the extension `.bs`. The errors are those of the
/// driver, with the same messages and codes.
fn read_source(path: &Path) -> Result<String, DriverError> {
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
