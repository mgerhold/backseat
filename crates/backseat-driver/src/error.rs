//! The errors of the driver: problems with the environment, the input or the output, and
//! internal compiler errors. Problems of the program itself are diagnostics, not errors.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use backseat_ast::AstError;
use backseat_base::AddFileError;
use backseat_codegen_llvm::{LoweringError, ObjectEmissionError};
use backseat_sema::BirBuildError;
use backseat_syntax::TextTooLargeError;

use crate::config::LINKER_OVERRIDE_VARIABLE;

/// A compilation could not be carried out.
///
/// Errors in the program (syntax and semantic errors) are not reported as a `DriverError`
/// but as diagnostics (see [`Compilation::diagnostics`](crate::Compilation::diagnostics)).
/// A `DriverError` means that the input could not be read, the output could not be produced,
/// the linker driver is missing or failed, or the compiler has a bug ([`DriverError::Internal`]).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DriverError {
    /// The input path does not have the extension `.bs` of Backseat source files (exact and
    /// case-sensitive; decision 0006-entry-point-and-linking, §8).
    #[error("expected a Backseat source file with the extension `.bs`, found `{}`", path.display())]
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
    /// The linker driver could not be started for a reason other than a missing program, e.g.
    /// missing permissions.
    #[error("cannot run the linker driver `{}`: {source}", program.display())]
    LinkerSpawn {
        /// The program that was tried.
        program: OsString,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The linker driver ran but did not succeed.
    #[error("linking failed ({status}): {command}\n{stderr}")]
    LinkerFailed {
        /// The linker command line, for display (arguments separated by spaces, non-UTF-8
        /// characters replaced).
        command: String,
        /// The exit status of the linker driver.
        status: ExitStatus,
        /// The standard error output of the linker driver (non-UTF-8 bytes replaced).
        stderr: String,
    },
    /// The compiler violated one of its own invariants. This is a compiler bug, not a problem of
    /// the program or the environment.
    #[error(transparent)]
    Internal(#[from] InternalError),
}

/// A compiler bug detected by one of the compilation stages.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InternalError {
    /// Parsing rejected a text that the source map accepted.
    #[error("internal compiler error while parsing: {0}")]
    Parse(#[from] TextTooLargeError),
    /// Lowering the CST to the AST failed.
    #[error("internal compiler error while building the AST: {0}")]
    Ast(#[from] AstError),
    /// BIR construction found a violated invariant. Its message already says that it is an
    /// internal error.
    #[error(transparent)]
    Bir(#[from] BirBuildError),
    /// Lowering the checked BIR to LLVM IR failed.
    #[error("internal compiler error during LLVM lowering: {0}")]
    Lowering(#[from] LoweringError),
    /// LLVM failed to emit the object code of a verified module.
    #[error("internal compiler error during object emission: {0}")]
    ObjectEmission(#[from] ObjectEmissionError),
}
