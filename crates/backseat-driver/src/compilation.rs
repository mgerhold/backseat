//! The compilation of one source file: loading and analysis ([`Compilation::load`]) and
//! building an executable ([`Compilation::build`]).

use std::path::{Path, PathBuf};

use backseat_base::{FileId, SourceMap};
use backseat_codegen_llvm::{LlvmContext, lower_program};
use backseat_diagnostics::Diagnostic;
use backseat_sema::{CheckedBir, Database};
use backseat_syntax::Parse;

use crate::config::BuildOptions;
use crate::error::{DriverError, InternalError};
use crate::link::link;

/// The extension of Backseat source files, without the dot.
const SOURCE_EXTENSION: &str = "bs";

/// The prefix of the temporary directories that hold object files.
const TEMP_DIR_PREFIX: &str = "backseat-";

/// The name of the object file in the temporary directory.
const OBJECT_FILE_NAME: &str = "program.o";

/// A loaded and analyzed source file.
///
/// [`Compilation::load`] reads, parses and lowers the file and sets up the semantic database;
/// semantic analysis runs on demand (e.g. by [`diagnostics`](Self::diagnostics)). The
/// compilation owns the [`SourceMap`] with the file, so that its diagnostics can be rendered
/// (e.g. with `backseat_diagnostics::Renderer`).
#[derive(Debug)]
pub struct Compilation {
    /// The path of the source file, as given to [`Compilation::load`].
    path: PathBuf,
    /// The source map that holds the file.
    sources: SourceMap,
    /// The ID of the file in `sources`.
    file: FileId,
    /// The CST and the syntax diagnostics of the file.
    parse: Parse,
    /// The semantic database whose input is the file.
    database: Database,
}

/// The result of [`Compilation::build`] for a program that could be compiled or that has errors.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BuildOutcome {
    /// The executable was written to this path (the configured or default output path).
    Executable(PathBuf),
    /// The program has errors, reported by
    /// [`Compilation::diagnostics`]. No LLVM work was done and no file was written.
    HasErrors,
}

impl Compilation {
    /// Reads the source file at `path`, parses it and lowers it to the AST.
    ///
    /// The path must have the extension `.bs`, exactly and case-sensitively (`answer.bs`, not
    /// `answer.BS` or `answer`), so `check`, `build` and `dump` accept the same inputs.
    ///
    /// The file is added to a new source map under its path as given (lossily converted to
    /// UTF-8), which is the name that rendered diagnostics show.
    ///
    /// # Errors
    ///
    /// - [`DriverError::NotBackseatSource`] if `path` does not have the extension `.bs` (exact
    ///   and case-sensitive). This is checked before the file is read.
    /// - [`DriverError::ReadInput`] if the file cannot be read.
    /// - [`DriverError::InvalidUtf8`] if it is not valid UTF-8.
    /// - [`DriverError::Source`] if it is too large for a source file.
    /// - [`DriverError::Internal`] if parsing or AST lowering fails.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, DriverError> {
        let path = path.into();
        if path
            .extension()
            .is_none_or(|extension| extension != SOURCE_EXTENSION)
        {
            return Err(DriverError::NotBackseatSource { path });
        }
        let bytes = std::fs::read(&path).map_err(|source| DriverError::ReadInput {
            path: path.clone(),
            source,
        })?;
        let text = String::from_utf8(bytes).map_err(|error| DriverError::InvalidUtf8 {
            path: path.clone(),
            source: error.utf8_error(),
        })?;
        let mut sources = SourceMap::new();
        let file = sources.add(path.display().to_string(), text.as_str())?;
        let parse = backseat_syntax::parse(file, &text).map_err(InternalError::from)?;
        let ast = backseat_ast::lower(&parse).map_err(InternalError::from)?;
        let database = Database::new(text, ast, parse.diagnostics().clone());
        Ok(Self {
            path,
            sources,
            file,
            parse,
            database,
        })
    }

    /// The path of the source file, as given to [`load`](Self::load).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The source map that holds the file; the diagnostics' spans refer to it.
    #[must_use]
    pub const fn sources(&self) -> &SourceMap {
        &self.sources
    }

    /// The ID of the source file in [`sources`](Self::sources).
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.file
    }

    /// The CST of the file and its syntax diagnostics.
    #[must_use]
    pub const fn parse(&self) -> &Parse {
        &self.parse
    }

    /// The semantic database whose input is the file.
    #[must_use]
    pub const fn database(&self) -> &Database {
        &self.database
    }

    /// All diagnostics of the file, syntax and semantic, in source order
    /// (see `backseat_sema::Database::diagnostics`). This is the result of checking the file:
    /// it includes the entry-point diagnostics, so the file has an error exactly when
    /// [`build`](Self::build) would stop with [`BuildOutcome::HasErrors`].
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.database.diagnostics()
    }

    /// Whether the file has any error diagnostic.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.database.has_errors()
    }

    /// Compiles the file to a native executable with `options`.
    ///
    /// The pipeline is: checked BIR, LLVM lowering (including the LLVM verifier), object
    /// emission to memory, writing the object to a fresh temporary directory and linking it
    /// (decision 0006-entry-point-and-linking, §5–§8). If the file has errors, it stops before
    /// any LLVM work and returns [`BuildOutcome::HasErrors`]; the diagnostics are available from
    /// [`diagnostics`](Self::diagnostics), also after a successful build (e.g. warnings).
    ///
    /// The executable is written to [`BuildOptions::output`], or by default to the source file's
    /// name without `.bs` in the current working directory. The temporary directory is
    /// removed after linking, whether linking succeeded or failed; nothing else is written. A
    /// failed link leaves no partial executable, because LLD writes the output through a
    /// temporary file and a rename.
    ///
    /// # Errors
    ///
    /// - [`DriverError::NoOutputName`] if no output path is configured and the source path has
    ///   no file name.
    /// - [`DriverError::OutputIsInput`] if the output path is the source file itself.
    /// - [`DriverError::CreateTempDir`] or [`DriverError::WriteObject`] if the object file cannot
    ///   be written.
    /// - [`DriverError::LinkerNotFound`], [`DriverError::LinkerSpawn`] or
    ///   [`DriverError::LinkerFailed`] if linking fails.
    /// - [`DriverError::Internal`] for a compiler bug in BIR construction, LLVM lowering or
    ///   object emission.
    pub fn build(&self, options: &BuildOptions) -> Result<BuildOutcome, DriverError> {
        let program = match self.database.bir() {
            CheckedBir::Built(program) => program,
            CheckedBir::HasErrors => return Ok(BuildOutcome::HasErrors),
            CheckedBir::InternalError(error) => return Err(InternalError::from(error).into()),
        };
        let output = match &options.output {
            Some(output) => output.clone(),
            None => default_output_path(&self.path)?,
        };
        if is_same_file(&output, &self.path) {
            return Err(DriverError::OutputIsInput { path: output });
        }

        let context = LlvmContext::new();
        let module = lower_program(&context, program, options.target, &self.module_name())
            .map_err(InternalError::from)?;
        let object_code = module.object_code().map_err(InternalError::from)?;

        let root = options.temp_root.clone().unwrap_or_else(std::env::temp_dir);
        let temp_dir = tempfile::Builder::new()
            .prefix(TEMP_DIR_PREFIX)
            .tempdir_in(&root)
            .map_err(|source| DriverError::CreateTempDir { root, source })?;
        let object = temp_dir.path().join(OBJECT_FILE_NAME);
        std::fs::write(&object, object_code).map_err(|source| DriverError::WriteObject {
            path: object.clone(),
            source,
        })?;
        link(&options.linker, options.target, &object, &output)?;
        // Dropping `temp_dir` removes it on every path above. Removal is best effort: a
        // leftover directory under the temporary directory does not fail a successful build.
        drop(temp_dir);
        Ok(BuildOutcome::Executable(output))
    }

    /// The LLVM module name: the source file's name without directories (decision 0006, §5).
    fn module_name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

/// The default output path for the source file `input`.
///
/// It is the file name of `input` without its extension (`.bs` for every file that
/// [`Compilation::load`] accepts), relative to the current working
/// directory (`examples/answer.bs` → `answer`; decision 0006-entry-point-and-linking, §8).
///
/// # Errors
///
/// Returns [`DriverError::NoOutputName`] if `input` has no file name (e.g. `..` or `/`).
pub fn default_output_path(input: &Path) -> Result<PathBuf, DriverError> {
    input
        .file_stem()
        .map(PathBuf::from)
        .ok_or_else(|| DriverError::NoOutputName {
            input: input.to_owned(),
        })
}

/// Whether `output` names the existing file `input` (also through a different spelling or a
/// symbolic link). A path that does not exist is never the same file.
fn is_same_file(output: &Path, input: &Path) -> bool {
    match (std::fs::canonicalize(output), std::fs::canonicalize(input)) {
        (Ok(output), Ok(input)) => output == input,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_path_strips_directories_and_extension() {
        let output = |input: &str| default_output_path(Path::new(input)).unwrap();
        assert_eq!(output("examples/answer.bs"), Path::new("answer"));
        assert_eq!(output("/abs/dir/answer.bs"), Path::new("answer"));
        assert_eq!(output("answer.bs"), Path::new("answer"));
        assert_eq!(output("dir/answer.tar.bs"), Path::new("answer.tar"));
    }

    #[test]
    fn default_output_path_requires_file_name() {
        for input in ["..", "/", "dir/.."] {
            let error = default_output_path(Path::new(input)).unwrap_err();
            assert!(
                matches!(&error, DriverError::NoOutputName { input: path } if path == Path::new(input)),
                "{error:?}"
            );
            assert_eq!(
                error.to_string(),
                format!("cannot derive an output file name from {input}; specify the output path")
            );
        }
    }
}
