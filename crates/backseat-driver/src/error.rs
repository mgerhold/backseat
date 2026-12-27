//! The errors of the driver: problems with the environment, the input or the output, and
//! internal compiler errors. Problems of the program itself are diagnostics, not errors.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use backseat_ast::AstError;
use backseat_base::AddFileError;
use backseat_codegen_llvm::{LoweringError, ObjectEmissionError};
use backseat_diagnostics::DiagnosticCode;
use backseat_ir::Type;
use backseat_project::LoadError;
use backseat_sema::{BirBuildError, Canceled, EvaluationInternalError};
use backseat_syntax::TextTooLargeError;

use backseat_base::Target;

use crate::config::{LINKER_OVERRIDE_VARIABLE, LLD_OVERRIDE_VARIABLE, MUSL_DIR_VARIABLE};

/// A compilation could not be carried out.
///
/// Errors in the program (syntax and semantic errors) are not reported as a `DriverError`
/// but as diagnostics (see [`Compilation::diagnostics`](crate::Compilation::diagnostics)).
/// A `DriverError` means that the input could not be read, the output could not be produced,
/// the linker or the musl C library is missing, linking failed, or the compiler has a bug ([`DriverError::Internal`]).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DriverError {
    /// The input path does not have the extension `.bs` of Backseat source files (exact and
    /// case-sensitive; decision 0006-entry-point-and-linking, §8) and is not a project directory
    /// (decision 0025-modules-imports-and-the-scheduler, §2).
    #[error(
        "expected a Backseat source file with the extension `.bs` or a project directory, found `{}`",
        path.display()
    )]
    NotBackseatSource {
        /// The path of the input.
        path: PathBuf,
    },
    /// The source file could not be read.
    #[error("cannot read the source file {}: {source}", path.display())]
    ReadInput {
        /// The path of the source file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The source file is not valid UTF-8.
    #[error("the source file {} is not valid UTF-8: {source}", path.display())]
    InvalidUtf8 {
        /// The path of the source file.
        path: PathBuf,
        /// Where the first invalid byte sequence starts.
        source: std::str::Utf8Error,
    },
    /// The source file cannot be added to the source map, e.g. because it is larger than the
    /// maximum source file size.
    #[error(transparent)]
    Source(#[from] AddFileError),
    /// No output path can be derived from the path of the source file, because it has no file
    /// name (e.g. `..`).
    #[error("cannot derive an output file name from {}; specify the output path", input.display())]
    NoOutputName {
        /// The path of the source file.
        input: PathBuf,
    },
    /// The output path is the source file itself, which would be overwritten.
    #[error("the output path {} is the source file itself; specify a different output path", path.display())]
    OutputIsInput {
        /// The output path.
        path: PathBuf,
    },
    /// The output path is `project.bs` or a module of the project, which would be overwritten
    /// (decision 0025-modules-imports-and-the-scheduler, §2).
    #[error("the output path {} is a source file of the project; specify a different output path", path.display())]
    OutputIsProjectFile {
        /// The output path.
        path: PathBuf,
    },
    /// The default output path is an existing directory (decision
    /// 0025-modules-imports-and-the-scheduler, §2).
    #[error("the output path {} is an existing directory", path.display())]
    OutputIsDirectory {
        /// The derived output path.
        path: PathBuf,
    },
    /// The directory `build` of a project, which holds its default output, is a file (decision
    /// 0025-modules-imports-and-the-scheduler, §2).
    #[error("the build directory {} is a file", path.display())]
    BuildDirectoryIsFile {
        /// The path of `build` in the project directory.
        path: PathBuf,
    },
    /// The directory `build` of a project could not be created (owner, #388).
    #[error("cannot create the build directory {}: {source}", path.display())]
    CreateBuildDirectory {
        /// The path of `build` in the project directory.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// A project could not be loaded for a reason that single files do not have: the directory
    /// has no `project.bs` (`E0062`), or a directory below `src/` cannot be read (`E0027`).
    #[error(transparent)]
    Project(LoadError),
    /// The temporary directory for the object file could not be created.
    #[error("cannot create a temporary directory in {}: {source}", root.display())]
    CreateTempDir {
        /// The directory in which the temporary directory was to be created.
        root: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The object file could not be written to the temporary directory.
    #[error("cannot write the object file {}: {source}", path.display())]
    WriteObject {
        /// The path of the object file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The linker driver program does not exist.
    #[error(
        "linker driver `{}` not found; install Clang and LLD or set {LINKER_OVERRIDE_VARIABLE}",
        program.display()
    )]
    LinkerNotFound {
        /// The program that was tried (a program name looked up on `PATH`, or a path).
        program: OsString,
    },
    /// The LLD linker, which links executables for a musl target, does not exist (decision
    /// 0023-portable-executables, §3). The message ends with the reinstall hint of decision
    /// 0030-distributable-compiler (§14), since an installation may bundle `ld.lld`.
    #[error(
        "linker `{}` not found; install LLD or set {LLD_OVERRIDE_VARIABLE}, or reinstall backseat",
        program.display()
    )]
    LldNotFound {
        /// The program that was tried (a program name looked up on `PATH`, or a path).
        program: OsString,
    },
    /// The build is for a musl target, but no directory with the musl C library is configured
    /// ([`BuildOptions::musl_dir`](crate::BuildOptions::musl_dir) is `None`, e.g. because
    /// `BACKSEAT_MUSL_DIR` is not set and the compiler's installation bundles no musl directory;
    /// decision 0023-portable-executables, §3, and decision 0030-distributable-compiler, §5). The
    /// message ends with the reinstall hint of decision 0030 (§14).
    #[error(
        "the target `{target}` needs the musl C library; set {MUSL_DIR_VARIABLE} to the \
         directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, or reinstall backseat"
    )]
    MuslDirNotSet {
        /// The target of the build.
        target: Target,
    },
    /// The linker driver of a glibc target could not be started for a reason other than a
    /// missing program, e.g. missing permissions.
    #[error("cannot run the linker `{}`: {source}", program.display())]
    LinkerSpawn {
        /// The program that was tried.
        program: OsString,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The LLD linker of a musl target could not be started for a reason other than a missing
    /// program, e.g. a bundled `ld.lld` of a damaged installation without execute permission.
    /// The message ends with the reinstall hint of decision 0030-distributable-compiler (§14).
    #[error("cannot run the linker `{}`: {source}; reinstall backseat", program.display())]
    LldSpawn {
        /// The program that was tried.
        program: OsString,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The linker driver or the LLD linker ran but did not succeed.
    #[error("linking failed ({status}): {command}\n{stderr}")]
    LinkerFailed {
        /// The linker command line, for display (arguments separated by spaces, non-UTF-8
        /// characters replaced).
        command: String,
        /// The exit status of the linker.
        status: ExitStatus,
        /// The standard error output of the linker (non-UTF-8 bytes replaced).
        stderr: String,
    },
    /// The compiler violated one of its own invariants. This is a compiler bug, not a problem of
    /// the program or the environment.
    #[error(transparent)]
    Internal(#[from] InternalError),
}

/// The input path is not a Backseat source file (development guide §6.1).
const NOT_BACKSEAT_SOURCE: &str = "E0026";
/// The source file cannot be read.
const UNREADABLE_SOURCE: &str = "E0027";
/// The source file is not valid UTF-8.
const INVALID_UTF8: &str = "E0028";
/// The source file exceeds a limit of the compiler (its size or the number of files).
const SOURCE_LIMIT: &str = "E0029";
/// The output path is invalid.
const INVALID_OUTPUT_PATH: &str = "E0030";
/// The help of an output path that cannot be derived because of a directory or file in its way.
const CHOOSE_OUTPUT_HELP: &str = "choose the output path with `-o`";
/// An output or temporary file cannot be written.
const UNWRITABLE_OUTPUT: &str = "E0031";
/// The linker cannot be run, or a part of the toolchain that linking needs is not configured.
const LINKER_UNAVAILABLE: &str = "E0032";
/// The linker driver ran but failed.
const LINKING_FAILED: &str = "E0033";
/// An internal compiler error.
const INTERNAL_COMPILER_ERROR: &str = "E0034";

impl DriverError {
    /// The diagnostic code under which applications report this error (development guide
    /// §6.1). The codes are grouped by cause: e.g. [`DriverError::NoOutputName`] and
    /// [`DriverError::OutputIsInput`] are both an invalid output path (`E0030`).
    #[must_use]
    pub fn code(&self) -> DiagnosticCode {
        let code = match self {
            Self::NotBackseatSource { .. } => NOT_BACKSEAT_SOURCE,
            Self::ReadInput { .. } => UNREADABLE_SOURCE,
            Self::InvalidUtf8 { .. } => INVALID_UTF8,
            Self::Source(_) => SOURCE_LIMIT,
            Self::NoOutputName { .. }
            | Self::OutputIsInput { .. }
            | Self::OutputIsProjectFile { .. }
            | Self::OutputIsDirectory { .. }
            | Self::BuildDirectoryIsFile { .. }
            | Self::CreateBuildDirectory { .. } => INVALID_OUTPUT_PATH,
            Self::Project(error) => return error.code(),
            Self::CreateTempDir { .. } | Self::WriteObject { .. } => UNWRITABLE_OUTPUT,
            Self::LinkerNotFound { .. }
            | Self::LldNotFound { .. }
            | Self::MuslDirNotSet { .. }
            | Self::LinkerSpawn { .. }
            | Self::LldSpawn { .. } => LINKER_UNAVAILABLE,
            Self::LinkerFailed { .. } => LINKING_FAILED,
            Self::Internal(_) => INTERNAL_COMPILER_ERROR,
        };
        DiagnosticCode::new(code)
    }

    /// The note of the error's diagnostic, if it has one: for `E0062`, what a project is.
    #[must_use]
    pub const fn note(&self) -> Option<&'static str> {
        if let Self::Project(error) = self {
            error.note()
        } else {
            None
        }
    }

    /// The help of the error's diagnostic, if it has one: for `E0062` without an argument, to
    /// pass a source file; for a default output path with a directory or file in its way, to
    /// choose the output path with `-o`.
    #[must_use]
    pub const fn help(&self) -> Option<&'static str> {
        if let Self::Project(error) = self {
            error.help()
        } else if matches!(
            self,
            Self::OutputIsDirectory { .. } | Self::BuildDirectoryIsFile { .. }
        ) {
            Some(CHOOSE_OUTPUT_HELP)
        } else {
            None
        }
    }
}

/// The errors of loading a project, as the errors of the driver: those that a single file has
/// too keep their variants (`E0026`–`E0029`), a compiler bug is an internal error, and the
/// others are [`DriverError::Project`].
impl From<LoadError> for DriverError {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`LoadError` is non-exhaustive; every other load error is a project error"
    )]
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::NotBackseatSource { path } => Self::NotBackseatSource { path },
            LoadError::ReadInput { path, source } => Self::ReadInput { path, source },
            LoadError::InvalidUtf8 { path, source } => Self::InvalidUtf8 { path, source },
            LoadError::Source(error) => Self::Source(error),
            LoadError::Parse(error) => Self::Internal(InternalError::Parse(error)),
            LoadError::Ast(error) => Self::Internal(InternalError::Ast(error)),
            other => Self::Project(other),
        }
    }
}

/// A compiler bug detected by one of the compilation stages.
///
/// This is where the driver reports an internal error, so each message has the form
/// `internal compiler error: <description>`, naming the stage that found the bug where the
/// wrapped error does not, e.g. `internal compiler error: LLVM lowering: …`. The errors of the
/// stages that it wraps describe the violated invariant without that prefix, so it appears once.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InternalError {
    /// Parsing rejected a text that the source map accepted.
    #[error("internal compiler error: parsing: {0}")]
    Parse(#[from] TextTooLargeError),
    /// Indexing the lines of a text that the source map accepted failed.
    #[error("internal compiler error: indexing the lines of the source text: {0}")]
    LineIndex(#[from] backseat_base::TextTooLargeError),
    /// Lowering the CST to the AST failed.
    #[error("internal compiler error: building the AST: {0}")]
    Ast(#[from] AstError),
    /// BIR construction found a violated invariant.
    #[error("internal compiler error: {0}")]
    Bir(#[from] BirBuildError),
    /// Lowering the checked BIR to LLVM IR failed.
    #[error("internal compiler error: LLVM lowering: {0}")]
    Lowering(#[from] LoweringError),
    /// LLVM failed to emit the object code of a verified module.
    #[error("internal compiler error: object emission: {0}")]
    ObjectEmission(#[from] ObjectEmissionError),
    /// Interpreting `main` ([`Compilation::interpret_main`](crate::Compilation::interpret_main))
    /// found a violated compiler invariant, in building the BIR of a function or in the
    /// interpreter or its host.
    #[error("internal compiler error: interpreting `main`: {0}")]
    Interpretation(EvaluationInternalError),
    /// The interpreted `main` returned a value that is not an `I32`, although entry-point
    /// validation requires `main` to return `I32`.
    #[error("internal compiler error: the interpreted `main` returned a value of type {ty}")]
    MainResult {
        /// The type of the returned value.
        ty: Type,
    },
    /// Semantic analysis was canceled through the cancellation flag of the compilation's
    /// execution policy ([`Compilation::set_execution_policy`]). Cancellation is not a
    /// diagnostic (decision 0011-execution-policy, §3). The driver itself never cancels, so for
    /// a compilation whose flag nobody sets, such as the CLI's, this is a compiler bug.
    ///
    /// [`Compilation::set_execution_policy`]: crate::Compilation::set_execution_policy
    #[error("internal compiler error: {0}")]
    Canceled(#[from] Canceled),
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;

    use super::*;

    #[test]
    fn errors_have_the_code_of_their_cause() {
        let path = || PathBuf::from("a.bs");
        let io_error = || io::Error::other("failure");
        let utf8_error = String::from_utf8(vec![0xFF]).unwrap_err().utf8_error();
        let cases = [
            (DriverError::NotBackseatSource { path: path() }, "E0026"),
            (
                DriverError::ReadInput {
                    path: path(),
                    source: io_error(),
                },
                "E0027",
            ),
            (
                DriverError::InvalidUtf8 {
                    path: path(),
                    source: utf8_error,
                },
                "E0028",
            ),
            (
                DriverError::Source(AddFileError::FileTooLarge {
                    name: "a.bs".to_owned(),
                    len: 1 << 32,
                }),
                "E0029",
            ),
            (DriverError::Source(AddFileError::TooManyFiles), "E0029"),
            (DriverError::NoOutputName { input: path() }, "E0030"),
            (DriverError::OutputIsInput { path: path() }, "E0030"),
            (
                DriverError::CreateTempDir {
                    root: path(),
                    source: io_error(),
                },
                "E0031",
            ),
            (
                DriverError::WriteObject {
                    path: path(),
                    source: io_error(),
                },
                "E0031",
            ),
            (
                DriverError::LinkerNotFound {
                    program: "clang".into(),
                },
                "E0032",
            ),
            (
                DriverError::LldNotFound {
                    program: "ld.lld".into(),
                },
                "E0032",
            ),
            (
                DriverError::MuslDirNotSet {
                    target: Target::x86_64_unknown_linux_musl(),
                },
                "E0032",
            ),
            (
                DriverError::LinkerSpawn {
                    program: "clang".into(),
                    source: io_error(),
                },
                "E0032",
            ),
            (
                DriverError::LinkerFailed {
                    command: "clang".to_owned(),
                    status: ExitStatus::from_raw(1 << 8),
                    stderr: String::new(),
                },
                "E0033",
            ),
            (
                DriverError::Internal(InternalError::ObjectEmission(
                    ObjectEmissionError::Emission {
                        message: "failure".to_owned(),
                    },
                )),
                "E0034",
            ),
            (
                DriverError::Internal(InternalError::Canceled(Canceled)),
                "E0034",
            ),
            (
                DriverError::Internal(InternalError::MainResult {
                    ty: Type::Function(backseat_ir::FuncId::new(0)),
                }),
                "E0034",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.code().as_str(), expected, "{error}");
        }
    }

    #[test]
    fn linker_messages_of_the_musl_target_end_with_the_reinstall_hint() {
        // Decision 0030-distributable-compiler, §14: every `E0032` (the linker cannot be run, or
        // a part of the toolchain that linking needs is not configured) message of the musl
        // target ends with the hint; those of the glibc target are unchanged.
        let permission_denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let cases = [
            (
                DriverError::LldNotFound {
                    program: "ld.lld".into(),
                },
                "linker `ld.lld` not found; install LLD or set BACKSEAT_LLD, or reinstall backseat"
                    .to_owned(),
            ),
            (
                DriverError::MuslDirNotSet {
                    target: Target::x86_64_unknown_linux_musl(),
                },
                "the target `x86_64-unknown-linux-musl` needs the musl C library; set \
                 BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and \
                 `libc.a`, or reinstall backseat"
                    .to_owned(),
            ),
            (
                DriverError::LldSpawn {
                    program: "/opt/backseat/lib/backseat/bin/ld.lld".into(),
                    source: permission_denied(),
                },
                format!(
                    "cannot run the linker `/opt/backseat/lib/backseat/bin/ld.lld`: {}; reinstall \
                     backseat",
                    permission_denied()
                ),
            ),
            (
                DriverError::LinkerNotFound {
                    program: "clang".into(),
                },
                "linker driver `clang` not found; install Clang and LLD or set BACKSEAT_LINKER"
                    .to_owned(),
            ),
            (
                DriverError::LinkerSpawn {
                    program: "clang".into(),
                    source: permission_denied(),
                },
                format!("cannot run the linker `clang`: {}", permission_denied()),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.code().as_str(), "E0032", "{error}");
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn internal_errors_say_internal_compiler_error_once() {
        let text = "function main() ~> I32 { comptime 0 }";
        let mut sources = backseat_base::SourceMap::new();
        let file = sources.add("main.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let ast = backseat_ast::lower(&parse).unwrap();
        let module = ast.modules().next().unwrap();
        let (main, function) = ast.functions(module).next().unwrap();
        let tail = ast.block(function.body()).unwrap().tail().unwrap();
        let bug = || BirBuildError::MissingTailExpression { function: main };
        let node = backseat_ast::NodeId::from(main);

        // `InternalError::Parse` is not listed: a `TextTooLargeError` cannot be created without
        // a text of more than 4 GiB.
        let cases = [
            (
                InternalError::Ast(AstError::UnknownNode { node }),
                format!(
                    "internal compiler error: building the AST: {node} does not exist in this AST"
                ),
            ),
            (
                InternalError::Bir(bug()),
                format!("internal compiler error: the body of {main} has no tail expression"),
            ),
            (
                InternalError::Bir(BirBuildError::Evaluation {
                    site: backseat_sema::EvaluationSite::Transfer(tail),
                    error: EvaluationInternalError::UnitBuild {
                        unit: "comptime@1:26".to_owned(),
                        error: Box::new(bug()),
                    },
                }),
                format!(
                    "internal compiler error: the compile-time evaluation unit comptime@1:26 \
                     cannot be built: the body of {main} has no tail expression"
                ),
            ),
            (
                InternalError::Lowering(LoweringError::Internal {
                    message: "cannot store const fn0 in %0: types differ".to_owned(),
                }),
                "internal compiler error: LLVM lowering: cannot store const fn0 in %0: types \
                 differ"
                    .to_owned(),
            ),
            (
                InternalError::Lowering(LoweringError::MissingMain),
                "internal compiler error: LLVM lowering: cannot lower a program without a `main` \
                 function"
                    .to_owned(),
            ),
            (
                InternalError::ObjectEmission(ObjectEmissionError::Emission {
                    message: "failure".to_owned(),
                }),
                "internal compiler error: object emission: LLVM failed to emit the object file: \
                 failure"
                    .to_owned(),
            ),
            (
                InternalError::Interpretation(EvaluationInternalError::FunctionBuild {
                    function: main,
                    error: Box::new(bug()),
                }),
                format!(
                    "internal compiler error: interpreting `main`: the function {main} cannot be \
                     interpreted: the body of {main} has no tail expression"
                ),
            ),
            (
                InternalError::MainResult {
                    ty: Type::Function(backseat_ir::FuncId::new(0)),
                },
                "internal compiler error: the interpreted `main` returned a value of type function fn0"
                    .to_owned(),
            ),
            (
                InternalError::Canceled(Canceled),
                "internal compiler error: the analysis was canceled".to_owned(),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
            assert_eq!(DriverError::Internal(error).to_string(), expected);
        }
    }
}
