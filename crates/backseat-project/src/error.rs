//! The errors that fail a load: problems with the argument or the files, and internal errors.
//! Problems of the program, and invalid module names (`E0064`), are diagnostics instead.

use std::io;
use std::path::PathBuf;

use backseat_ast::AstError;
use backseat_base::AddFileError;
use backseat_diagnostics::DiagnosticCode;
use backseat_syntax::TextTooLargeError;

/// A project or source file could not be loaded; nothing is analyzed then (decision
/// 0025-modules-imports-and-the-scheduler, §2, §11).
///
/// Each error has the code of its cause ([`LoadError::code`]), the codes that the driver reports
/// for the same causes (development guide §6.1).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The argument is neither a directory nor a file with the extension `.bs` (exact and
    /// case-sensitive), `E0026`.
    #[error(
        "expected a Backseat source file with the extension `.bs` or a project directory, found `{}`",
        path.display()
    )]
    NotBackseatSource {
        /// The argument.
        path: PathBuf,
    },
    /// The project directory has no `project.bs`, `E0062`.
    #[error("no `project.bs` found in {}", directory_display(directory))]
    NoProjectFile {
        /// The project directory as reached from the argument; empty for the current directory.
        directory: PathBuf,
        /// Whether no argument was given, so the current directory was checked.
        implicit: bool,
    },
    /// A file could not be read, `E0027`.
    #[error("cannot read the source file {}: {source}", path.display())]
    ReadInput {
        /// The path of the file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// A directory below `src/` could not be read, `E0027`.
    #[error("cannot read the directory {}: {source}", path.display())]
    ReadDirectory {
        /// The path of the directory.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// A file is not valid UTF-8, `E0028`.
    #[error("the source file {} is not valid UTF-8: {source}", path.display())]
    InvalidUtf8 {
        /// The path of the file.
        path: PathBuf,
        /// Where the first invalid byte sequence starts.
        source: std::str::Utf8Error,
    },
    /// A file is too large, or the source map holds no more files, `E0029`.
    #[error(transparent)]
    Source(#[from] AddFileError),
    /// Parsing rejected a text that the source map accepted (a compiler bug).
    #[error("internal compiler error: parsing: {0}")]
    Parse(#[from] TextTooLargeError),
    /// Lowering the modules into the program store failed (a compiler bug).
    #[error("internal compiler error: building the AST: {0}")]
    Ast(#[from] AstError),
}

/// The note of `E0062`.
const NO_PROJECT_FILE_NOTE: &str =
    "a project is a directory with `project.bs` and its modules in `src/`";

/// The help of `E0062` without an argument.
const NO_PROJECT_FILE_HELP: &str = "pass a source file, for example `backseat check main.bs`";

impl LoadError {
    /// The diagnostic code of the error (development guide §6.1): `E0026`, `E0062`, `E0027`,
    /// `E0028` or `E0029`, and `E0034` for an internal compiler error.
    #[must_use]
    pub fn code(&self) -> DiagnosticCode {
        DiagnosticCode::new(match self {
            Self::NotBackseatSource { .. } => "E0026",
            Self::NoProjectFile { .. } => "E0062",
            Self::ReadInput { .. } | Self::ReadDirectory { .. } => "E0027",
            Self::InvalidUtf8 { .. } => "E0028",
            Self::Source(_) => "E0029",
            Self::Parse(_) | Self::Ast(_) => "E0034",
        })
    }

    /// The note of the error's diagnostic, if it has one: for `E0062`, what a project is.
    #[must_use]
    pub const fn note(&self) -> Option<&'static str> {
        match self {
            Self::NoProjectFile { .. } => Some(NO_PROJECT_FILE_NOTE),
            Self::NotBackseatSource { .. }
            | Self::ReadInput { .. }
            | Self::ReadDirectory { .. }
            | Self::InvalidUtf8 { .. }
            | Self::Source(_)
            | Self::Parse(_)
            | Self::Ast(_) => None,
        }
    }

    /// The help of the error's diagnostic, if it has one: for `E0062` without an argument, to
    /// pass a source file.
    #[must_use]
    pub const fn help(&self) -> Option<&'static str> {
        match self {
            Self::NoProjectFile { implicit: true, .. } => Some(NO_PROJECT_FILE_HELP),
            Self::NoProjectFile {
                implicit: false, ..
            }
            | Self::NotBackseatSource { .. }
            | Self::ReadInput { .. }
            | Self::ReadDirectory { .. }
            | Self::InvalidUtf8 { .. }
            | Self::Source(_)
            | Self::Parse(_)
            | Self::Ast(_) => None,
        }
    }
}

/// How `E0062` names the directory `directory`: `` `shapes_demo` ``, or `the current
/// directory` for the empty path.
fn directory_display(directory: &std::path::Path) -> String {
    if directory.as_os_str().is_empty() {
        "the current directory".to_owned()
    } else {
        format!("`{}`", directory.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_project_file_names_the_directory_or_the_current_directory() {
        let named = LoadError::NoProjectFile {
            directory: PathBuf::from("shapes_demo"),
            implicit: false,
        };
        assert_eq!(named.to_string(), "no `project.bs` found in `shapes_demo`");
        assert_eq!(named.code().as_str(), "E0062");
        assert_eq!(named.note(), Some(NO_PROJECT_FILE_NOTE));
        assert_eq!(named.help(), None);
        let current = LoadError::NoProjectFile {
            directory: PathBuf::new(),
            implicit: true,
        };
        assert_eq!(
            current.to_string(),
            "no `project.bs` found in the current directory"
        );
        assert_eq!(current.help(), Some(NO_PROJECT_FILE_HELP));
    }

    #[test]
    fn errors_have_the_codes_of_their_causes() {
        let path = || PathBuf::from("a.bs");
        let utf8_error = String::from_utf8(vec![0xFF]).unwrap_err().utf8_error();
        let cases = [
            (LoadError::NotBackseatSource { path: path() }, "E0026"),
            (
                LoadError::ReadInput {
                    path: path(),
                    source: io::Error::other("failure"),
                },
                "E0027",
            ),
            (
                LoadError::ReadDirectory {
                    path: path(),
                    source: io::Error::other("failure"),
                },
                "E0027",
            ),
            (
                LoadError::InvalidUtf8 {
                    path: path(),
                    source: utf8_error,
                },
                "E0028",
            ),
            (LoadError::Source(AddFileError::TooManyFiles), "E0029"),
        ];
        for (error, code) in cases {
            assert_eq!(error.code().as_str(), code, "{error}");
            assert_eq!(error.note(), None, "{error}");
            assert_eq!(error.help(), None, "{error}");
        }
    }
}
