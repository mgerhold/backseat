//! The compilation of one source file or one project: loading and analysis
//! ([`Compilation::load`], [`Compilation::load_project`], [`Compilation::open`]), building an
//! executable ([`Compilation::build`]) and dumping its intermediate representations
//! ([`Compilation::dump`]).

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use backseat_ast::{Ast, ClassId, ClassRun, InitId, ModuleDisplay, NodeId, Provenance};
use backseat_base::{FileId, LineIndex, ModulePath, SourceMap, Span, Target};
use backseat_codegen_llvm::{LlvmContext, lower_program};
use backseat_diagnostics::{Diagnostic, Severity};
use backseat_ir::Program;
use backseat_project::{Input, LoadedModule, LoadedProject, ProjectDirectory, ProjectFiles};
use backseat_sema::{
    CheckedBir, Database, Environment, EvaluationErrorKind, ExecutionPolicy, InterpretError,
    Project, Refusal, Value,
};
use backseat_syntax::Parse;

use crate::config::BuildOptions;
use crate::environment::ProcessEnvironment;
use crate::error::{DriverError, InternalError};
use crate::interpret::{InterpretOutcome, extern_function_name, failure_message};
use crate::link::link;

/// The prefix of the temporary directories that hold object files.
const TEMP_DIR_PREFIX: &str = "backseat-";

/// The name of the object file in the temporary directory.
const OBJECT_FILE_NAME: &str = "program.o";

/// The name of the directory of a project that holds its default output (decision
/// 0025-modules-imports-and-the-scheduler, §2).
const BUILD_DIRECTORY_NAME: &str = "build";

/// A loaded and analyzed source file or project.
///
/// [`Compilation::load`] reads, parses and lowers one source file (single-file mode);
/// [`Compilation::load_project`] and [`Compilation::load_project_in_memory`] load a project with
/// `backseat-project`, and [`Compilation::open`] selects the mode by the kind of a command-line
/// argument. Every constructor sets up the semantic database with the default
/// [`ExecutionPolicy`], which [`set_execution_policy`](Self::set_execution_policy) replaces, and
/// with the [`ProcessEnvironment`], which [`set_environment`](Self::set_environment) replaces;
/// semantic analysis runs on demand (e.g. by [`diagnostics`](Self::diagnostics)). The
/// compilation owns the [`SourceMap`] with every file, so that its diagnostics can be rendered
/// (e.g. with `backseat_diagnostics::Renderer`). Both modes offer the same `check`, `build`,
/// `dump` and `interpret_main`.
#[derive(Debug)]
pub struct Compilation {
    /// The path of the source file, as given to [`Compilation::load`], or the project
    /// directory, as reached from the argument.
    path: PathBuf,
    /// The source file or the project's files.
    input: CompilationInput,
    /// The semantic database whose input is the file or the project.
    database: Database,
    /// The load diagnostics of a project followed by the database's diagnostics, once computed
    /// in the current revision; unused in single-file mode.
    diagnostics: OnceCell<Vec<Diagnostic>>,
}

/// What a [`Compilation`] compiles.
#[derive(Debug)]
enum CompilationInput {
    /// One source file.
    SingleFile {
        /// The source map that holds the file.
        sources: SourceMap,
        /// The CST and the syntax diagnostics of the file.
        parse: Parse,
    },
    /// A project, with its files, their parses and its load diagnostics.
    Project(Box<ProjectFiles>),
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

/// An intermediate representation that [`Compilation::dump`] can print.
///
/// Each stage has its own diagnostics ([`Compilation::dump_diagnostics`]): those of the
/// compiler stages that produce the representation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DumpStage {
    /// The tokens of the lexer (`backseat_syntax::Lexed::dump`).
    Tokens,
    /// The lossless concrete syntax tree (`backseat_syntax::Parse::dump`).
    Cst,
    /// The abstract syntax tree (`backseat_ast::Ast::dump`) of the program's modules, without
    /// the embedded `core` library.
    Ast,
    /// The checked Backseat intermediate representation (`backseat_ir::Program::dump`): `main`
    /// and the functions it reaches at runtime, with the function IDs of the analysis (decision
    /// 0033-core-library-and-prelude, §14).
    Bir,
    /// The checked BIR as in [`Bir`](Self::Bir), followed by the compile-time evaluation units
    /// (`backseat_sema::Database::evaluation_units`, each dumped with
    /// `backseat_ir::Function::dump`): an empty line, the heading
    /// `// compile-time evaluation units` and every unit in source order, each preceded by an
    /// empty line (decision record 0010-interpreter-and-host-interface, §5). A file without
    /// compile-time code ends with the heading. If compile-time evaluations called functions
    /// that the runtime program does not show, an empty line and the heading
    /// `// functions called at compile time` follow, then each such function in ID order
    /// (`backseat_sema::Database::functions_called_at_compile_time`), each preceded by an empty
    /// line (decision 0033-core-library-and-prelude, §14).
    BirWithComptime,
    /// The verified textual LLVM IR (`backseat_codegen_llvm::LlvmModule::llvm_ir`).
    LlvmIr,
}

impl DumpStage {
    /// Whether the stage can only be dumped for a program without errors. Tokens, CST and AST
    /// exist for every file; BIR (with or without the evaluation units) and LLVM IR are only
    /// built for a program without errors.
    #[must_use]
    pub const fn requires_error_free_program(self) -> bool {
        matches!(self, Self::Bir | Self::BirWithComptime | Self::LlvmIr)
    }
}

/// The result of [`Compilation::dump`] for a dump that was produced or that needs an error-free
/// program.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DumpOutcome {
    /// The dump text of the requested stage.
    Text(String),
    /// The stage requires a program without errors
    /// ([`DumpStage::requires_error_free_program`]), but the program has errors, reported by
    /// [`Compilation::diagnostics`]. No BIR or LLVM work was done.
    HasErrors,
}

impl Compilation {
    /// Loads what the command-line argument `argument` names, selecting the mode by its kind
    /// (decision 0025-modules-imports-and-the-scheduler, §2; `backseat_project::Input::select`):
    /// a `.bs` file other than `project.bs` with [`load`](Self::load), a directory or a file
    /// named exactly `project.bs` with [`load_project`](Self::load_project), and no argument as
    /// the project in the current directory. Parent directories are never searched.
    ///
    /// # Errors
    ///
    /// [`DriverError::NotBackseatSource`] (`E0026`) for any other path, and the errors of
    /// [`load`](Self::load) or [`load_project`](Self::load_project).
    pub fn open(argument: Option<&Path>) -> Result<Self, DriverError> {
        match Input::select(argument)? {
            Input::SourceFile(path) => Self::load(path),
            Input::Project(directory) => Self::load_directory(&directory),
        }
    }

    /// Reads the source file at `path`, parses it and lowers it to the AST (single-file mode).
    ///
    /// The path must have the extension `.bs`, exactly and case-sensitively (`answer.bs`, not
    /// `answer.BS` or `answer`), so `check`, `build` and `dump` accept the same inputs. A module
    /// of a project passed directly is compiled alone, and its imports are `E0065`.
    ///
    /// The file is added to a new source map under its path as given (lossily converted to
    /// UTF-8), which is the name that rendered diagnostics show; the embedded `core` library
    /// follows it as `<core>/core.bs` (decision 0033-core-library-and-prelude, §13).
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
        if !backseat_project::has_source_extension(&path) {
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
        // The embedded `core` library follows the file (decision 0033-core-library-and-prelude,
        // §13), so its diagnostics and locations render as `<core>/core.bs`.
        let core = backseat_library::add_core(&mut sources)?;
        let (parse, syntax_diagnostics) = backseat_project::parse_single_file(file, &text, core)
            .map_err(InternalError::from)?;
        let ast = backseat_ast::lower(&parse).map_err(InternalError::from)?;
        let project = Project::single_file(text, ast, syntax_diagnostics).with_core_file(core);
        let mut database = Database::from_project(project);
        database.set_environment(Rc::new(ProcessEnvironment));
        Ok(Self {
            path,
            input: CompilationInput::SingleFile { sources, parse },
            database,
            diagnostics: OnceCell::new(),
        })
    }

    /// Loads the project whose directory, or whose `project.bs`, is `path` (decision
    /// 0025-modules-imports-and-the-scheduler, §1–§4, §11) with `backseat_project::load`, and
    /// builds the database from its project input.
    ///
    /// The source map holds `project.bs` first, then the modules in module-path order, each named
    /// by its path as reached from `path` (`demo/src/shapes.bs`). Invalid module names (`E0064`)
    /// do not fail the load: they are the first [diagnostics](Self::diagnostics), and the other
    /// modules are analyzed. A malformed `project.bs` does not fail it either.
    ///
    /// # Errors
    ///
    /// - [`DriverError::Project`] with `E0062` if the directory has no `project.bs`, or with
    ///   `E0027` if a directory below `src/` cannot be read.
    /// - [`DriverError::ReadInput`] (`E0027`) or [`DriverError::InvalidUtf8`] (`E0028`) for a
    ///   file that cannot be read or is not valid UTF-8, naming it; nothing is analyzed then.
    /// - [`DriverError::Source`] (`E0029`) for a file that is too large, or more files than the
    ///   source map holds.
    /// - [`DriverError::Internal`] if parsing or AST lowering fails.
    pub fn load_project(path: impl Into<PathBuf>) -> Result<Self, DriverError> {
        Self::load_directory(&ProjectDirectory::new(path))
    }

    /// Loads a project from memory, for tests and the IDE: the text of its `project.bs` and the
    /// path and text of each module (`backseat_project::load_in_memory`), as if they were the
    /// files of a project in `directory`, which only names them.
    ///
    /// The compilation is the one that [`load_project`](Self::load_project) gives for such a
    /// directory on disk, with the same diagnostics, except that the default output path of
    /// [`build`](Self::build) is below `directory`.
    ///
    /// # Errors
    ///
    /// [`DriverError::Source`] (`E0029`) for a text that is too large or more files than the
    /// source map holds, and [`DriverError::Internal`] if parsing or AST lowering fails.
    pub fn load_project_in_memory(
        directory: impl Into<PathBuf>,
        project_text: &str,
        modules: impl IntoIterator<Item = (ModulePath, String)>,
    ) -> Result<Self, DriverError> {
        Ok(Self::from_loaded(backseat_project::load_in_memory(
            directory,
            project_text,
            modules,
        )?))
    }

    /// Loads the project in `directory` from disk.
    fn load_directory(directory: &ProjectDirectory) -> Result<Self, DriverError> {
        Ok(Self::from_loaded(backseat_project::load(directory)?))
    }

    /// The compilation of the loaded project `loaded`.
    fn from_loaded(loaded: LoadedProject) -> Self {
        let (input, files) = loaded.into_parts();
        let mut database = Database::from_project(input);
        database.set_environment(Rc::new(ProcessEnvironment));
        Self {
            path: files.directory().path().to_owned(),
            input: CompilationInput::Project(Box::new(files)),
            database,
            diagnostics: OnceCell::new(),
        }
    }

    /// Replaces the execution policy of the compile-time evaluations of checking, building and
    /// dumping (decision 0011-execution-policy, §2): its budgets, its nesting limit and its
    /// cancellation flag. [`load`](Self::load) starts with [`ExecutionPolicy::default`].
    ///
    /// The policy is an input of the semantic database
    /// (`backseat_sema::Database::set_execution_policy`): setting it starts a new revision and
    /// discards all results computed so far, so the next query, e.g.
    /// [`diagnostics`](Self::diagnostics), analyzes the file again with the new policy. An
    /// evaluation that exceeds a budget or the nesting limit is a diagnostic of the program
    /// (`E0042`, `E0043`, `E0044`). Setting the policy's [`CancellationFlag`] through one of
    /// its clones cancels the analysis: the queries then fail with
    /// [`InternalError::Canceled`], nothing canceled is memoized, and after
    /// [`CancellationFlag::reset`] the same queries compute their results.
    ///
    /// [`CancellationFlag`]: backseat_sema::CancellationFlag
    /// [`CancellationFlag::reset`]: backseat_sema::CancellationFlag::reset
    ///
    /// The policy also holds the capabilities granted to compile-time code (decision
    /// 0015-capability-gate, §1, §9), empty by default: a request for a capability that it does
    /// not grant, such as reading an environment variable with `read_env`, is the diagnostic
    /// `E0045`. Granting `Capability::ReadEnv("PORT")` lets compile-time code read `PORT` from
    /// the [environment](Self::set_environment).
    pub fn set_execution_policy(&mut self, policy: ExecutionPolicy) {
        self.database.set_execution_policy(policy);
        self.diagnostics = OnceCell::new();
    }

    /// Replaces the provider of the environment variables that compile-time code reads through
    /// granted capabilities (decision 0015-capability-gate, §3, §9). [`load`](Self::load)
    /// installs the [`ProcessEnvironment`]; tests pass a fixed map
    /// (`BTreeMap<String, String>`). The provider sets what the reads see, not what is granted:
    /// a variable is read only if the [execution policy](Self::set_execution_policy) grants its
    /// `Capability::ReadEnv`.
    ///
    /// The provider is an input of the semantic database
    /// (`backseat_sema::Database::set_environment`): setting it starts a new revision, which
    /// discards all results computed so far and the record of the variables read, so the next
    /// query analyzes the file again and reads anew.
    pub fn set_environment(&mut self, environment: Rc<dyn Environment>) {
        self.database.set_environment(environment);
        self.diagnostics = OnceCell::new();
    }

    /// Restores conservative invalidation if `conservative`: every event of the construction
    /// discards every derived result of the construction (decision
    /// 0027-dependency-tracking-and-invalidation, §13;
    /// `backseat_sema::Database::set_conservative_invalidation`). Like a new execution policy,
    /// it starts a new revision.
    ///
    /// Dependency tracking is not observable, so both modes give the same diagnostics, dumps and
    /// results; the differential test `conservative` of this crate checks that over every
    /// fixture and example. The option is that test's safety net and not part of the
    /// interface: neither the command-line interface nor the language server sets it.
    #[doc(hidden)]
    pub fn set_conservative_invalidation(&mut self, conservative: bool) {
        self.database.set_conservative_invalidation(conservative);
        self.diagnostics = OnceCell::new();
    }

    /// The path of the source file, as given to [`load`](Self::load), or the project
    /// directory as reached from the argument (empty for the current directory).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the compilation is a project, not a single file.
    #[must_use]
    pub const fn is_project(&self) -> bool {
        matches!(self.input, CompilationInput::Project(_))
    }

    /// The project's name from its `project` declaration, or `None` for a single file and for a
    /// project without a valid declaration.
    #[must_use]
    pub fn project_name(&self) -> Option<&str> {
        match &self.input {
            CompilationInput::SingleFile { .. } => None,
            CompilationInput::Project(files) => files.name(),
        }
    }

    /// The name of the compilation in the error summary (decision 0025 §1): the source file's
    /// path as given, the project's name, or for a project without a name its directory as
    /// reached from the argument (`.` for the current directory).
    #[must_use]
    pub fn display_name(&self) -> String {
        match &self.input {
            CompilationInput::SingleFile { .. } => self.path.display().to_string(),
            CompilationInput::Project(files) => files
                .name()
                .map_or_else(|| files.directory().display_name(), str::to_owned),
        }
    }

    /// The source map that holds the file, or `project.bs` and every module of the project; the
    /// diagnostics' spans refer to it.
    #[must_use]
    pub fn sources(&self) -> &SourceMap {
        match &self.input {
            CompilationInput::SingleFile { sources, .. } => sources,
            CompilationInput::Project(files) => files.sources(),
        }
    }

    /// The ID of the source file in [`sources`](Self::sources), or of `project.bs` for a
    /// project.
    #[must_use]
    pub fn file(&self) -> FileId {
        self.parse().file()
    }

    /// The CST of the file and its syntax diagnostics, or those of `project.bs` for a project
    /// (whose modules' parses are `backseat_project::ProjectFiles::modules`).
    #[must_use]
    pub fn parse(&self) -> &Parse {
        match &self.input {
            CompilationInput::SingleFile { parse, .. } => parse,
            CompilationInput::Project(files) => files.project_parse().as_parse(),
        }
    }

    /// The files of the project: its directory, its `project.bs`, its modules with their parses
    /// and its load diagnostics; `None` for a single file.
    #[must_use]
    pub fn project_files(&self) -> Option<&ProjectFiles> {
        match &self.input {
            CompilationInput::SingleFile { .. } => None,
            CompilationInput::Project(files) => Some(files),
        }
    }

    /// The semantic database whose input is the file or the project.
    #[must_use]
    pub const fn database(&self) -> &Database {
        &self.database
    }

    /// All diagnostics of the file or the project, syntax and semantic (see
    /// `backseat_sema::Database::diagnostics`). This is the result of checking: it includes
    /// the entry-point diagnostics, so the program has an error exactly when
    /// [`build`](Self::build) would stop with [`BuildOutcome::HasErrors`].
    ///
    /// The order is that of decision 0025-modules-imports-and-the-scheduler, §12: the
    /// diagnostics without location of loading a project (`E0064`) first, then those of
    /// `project.bs`, then those of the modules in module-path order, each by source position.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] with [`InternalError::Canceled`] if semantic analysis was
    /// canceled through the flag of the [execution policy](Self::set_execution_policy).
    pub fn diagnostics(&self) -> Result<&[Diagnostic], DriverError> {
        let analyzed = self.database.diagnostics().map_err(InternalError::from)?;
        let load = self.load_diagnostics();
        if load.is_empty() {
            return Ok(analyzed);
        }
        Ok(self
            .diagnostics
            .get_or_init(|| load.iter().chain(analyzed).cloned().collect()))
    }

    /// Whether the file or the project has any error diagnostic.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] with [`InternalError::Canceled`] if semantic analysis was
    /// canceled (see [`diagnostics`](Self::diagnostics)).
    pub fn has_errors(&self) -> Result<bool, DriverError> {
        Ok(has_error(self.load_diagnostics())
            || self.database.has_errors().map_err(InternalError::from)?)
    }

    /// The diagnostics without location of loading a project (`E0064`); none for a single file.
    fn load_diagnostics(&self) -> &[Diagnostic] {
        match &self.input {
            CompilationInput::SingleFile { .. } => &[],
            CompilationInput::Project(files) => files.diagnostics(),
        }
    }

    /// Compiles the file or the project to a native executable with `options`.
    ///
    /// The pipeline is: checked BIR, LLVM lowering (including the LLVM verifier), object
    /// emission to memory, writing the object to a fresh temporary directory and linking it
    /// (decision 0006-entry-point-and-linking, §5–§8): statically against musl with `ld.lld`
    /// for a musl target, dynamically against glibc with the linker driver for a glibc target
    /// (decision 0023-portable-executables). If the program has errors, it stops before
    /// any LLVM work and returns [`BuildOutcome::HasErrors`]; the diagnostics are available from
    /// [`diagnostics`](Self::diagnostics), also after a successful build (e.g. warnings). A
    /// project without a name always has errors (`E0063` or `E0021` in `project.bs`).
    ///
    /// The executable is written to [`BuildOptions::output`], or by default (decision
    /// 0025-modules-imports-and-the-scheduler, §2) to `<project directory>/build/<name>` for a
    /// project, creating `build/` if it is missing, and next to the source file, named by its
    /// stem, for a single file ([`default_output_path`]). The LLVM module is named by the
    /// project's name or the source file's name. The temporary directory is removed after
    /// linking, whether linking succeeded or failed; nothing else is written. A failed link
    /// leaves no partial executable, because LLD writes the output through a temporary file and
    /// a rename.
    ///
    /// # Errors
    ///
    /// - [`DriverError::NoOutputName`] if no output path is configured and the source path has
    ///   no file name.
    /// - [`DriverError::OutputIsDirectory`] if the default output path is an existing
    ///   directory, and [`DriverError::BuildDirectoryIsFile`] or
    ///   [`DriverError::CreateBuildDirectory`] if a project's `build` is a file or cannot be
    ///   created.
    /// - [`DriverError::OutputIsInput`] if the output path is the source file itself, and
    ///   [`DriverError::OutputIsProjectFile`] if it is `project.bs` or a module of the project.
    /// - [`DriverError::CreateTempDir`] or [`DriverError::WriteObject`] if the object file cannot
    ///   be written.
    /// - [`DriverError::MuslDirNotSet`] for a musl target without
    ///   [`BuildOptions::musl_dir`].
    /// - [`DriverError::LinkerNotFound`], [`DriverError::LldNotFound`],
    ///   [`DriverError::LinkerSpawn`], [`DriverError::LldSpawn`] or [`DriverError::LinkerFailed`]
    ///   if linking fails.
    /// - [`DriverError::Internal`] for a compiler bug in BIR construction, LLVM lowering or
    ///   object emission, and if semantic analysis was canceled ([`InternalError::Canceled`],
    ///   see [`set_execution_policy`](Self::set_execution_policy)).
    pub fn build(&self, options: &BuildOptions) -> Result<BuildOutcome, DriverError> {
        if has_error(self.load_diagnostics()) {
            return Ok(BuildOutcome::HasErrors);
        }
        let Some(program) = self.checked_bir()? else {
            return Ok(BuildOutcome::HasErrors);
        };
        let Some(module_name) = self.module_name() else {
            return Ok(BuildOutcome::HasErrors);
        };
        let output = self.output_path(options, &module_name)?;

        let context = LlvmContext::new();
        let module = lower_program(&context, program, options.target, &module_name)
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
        link(options, &object, &output)?;
        // Dropping `temp_dir` removes it on every path above. Removal is best effort: a
        // leftover directory under the temporary directory does not fail a successful build.
        drop(temp_dir);
        Ok(BuildOutcome::Executable(output))
    }

    /// The output path of [`build`](Self::build): the configured one, or the default one,
    /// whose directory `build/` is created for a project. `name` is the project's name.
    ///
    /// # Errors
    ///
    /// The errors of an invalid output path (`E0030`) listed in [`build`](Self::build).
    fn output_path(&self, options: &BuildOptions, name: &str) -> Result<PathBuf, DriverError> {
        let output = match (&options.output, &self.input) {
            (Some(output), _) => output.clone(),
            (None, CompilationInput::SingleFile { .. }) => {
                derived_output(default_output_path(&self.path)?)?
            }
            (None, CompilationInput::Project(files)) => {
                let build = files.directory().path().join(BUILD_DIRECTORY_NAME);
                if build.exists() {
                    if !build.is_dir() {
                        return Err(DriverError::BuildDirectoryIsFile { path: build });
                    }
                } else {
                    std::fs::create_dir(&build).map_err(|source| {
                        DriverError::CreateBuildDirectory {
                            path: build.clone(),
                            source,
                        }
                    })?;
                }
                derived_output(build.join(name))?
            }
        };
        match &self.input {
            CompilationInput::SingleFile { .. } => {
                if is_same_file(&output, &self.path) {
                    return Err(DriverError::OutputIsInput { path: output });
                }
            }
            CompilationInput::Project(files) => {
                let mut inputs = std::iter::once(files.project_path())
                    .chain(files.modules().iter().map(LoadedModule::file_path));
                if inputs.any(|input| is_same_file(&output, input)) {
                    return Err(DriverError::OutputIsProjectFile { path: output });
                }
            }
        }
        Ok(output)
    }

    /// The dump text of the intermediate representation `stage` of the file or the project, as
    /// printed by `backseat dump`. The formats are those of the crates that own the
    /// representations (see [`DumpStage`]); they are meant for debugging and tests, not as a
    /// stable interface.
    ///
    /// The AST is that of the constructed program (`backseat_sema::Database::program`), after
    /// every compile-time block has run: the line of each block ends with its outcome
    /// (`committed`, `rolled back` or `not performed`), and each injected function follows its
    /// block, its line ending with `injected by comptime@L:C at L:C`, the block and the
    /// position of the `inject` call. The BIR marks the header of an injected function with the
    /// comment `// injected by comptime@L:C at L:C`. The line of an initialization ends with its
    /// registrations, and each declared class ends with one line per hook run, its unit, handler
    /// and outcome (`hook: shapes::Point::hook@6:5 derive::add_tag committed`; decision
    /// 0026-initialization-hooks-and-edit-ownership, §14). Code that a hook run injected is
    /// marked with the hook unit; if the `inject` call lies in another module's file, its
    /// position starts with the file's path (`at src/derive.bs:2:5`).
    ///
    /// For a project (decision 0025-modules-imports-and-the-scheduler, §17), the tokens and the
    /// CST start with `project.bs` under the heading `// project file (project.bs)`, followed by
    /// every module in module-path order under `// module shapes (src/shapes.bs)`, with a blank
    /// line between two sections; the AST has the modules with their headings
    /// (`backseat_ast::Ast::dump_project`); BIR and LLVM IR are one program. A single file is
    /// dumped without a heading.
    ///
    /// Tokens, CST and AST are dumped for every program, also if it has errors: they contain the
    /// error nodes that recovery produced. The diagnostics that belong to a dump are returned by
    /// [`dump_diagnostics`](Self::dump_diagnostics). BIR (also with the compile-time evaluation
    /// units) and LLVM IR exist only for a program without errors; for a program with errors the
    /// result is [`DumpOutcome::HasErrors`] and no BIR or LLVM work is done. The LLVM IR is
    /// lowered for `target` with the module name of [`build`](Self::build), and has passed the
    /// LLVM verifier.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] for a compiler bug in lexing, BIR construction or LLVM
    /// lowering, and if semantic analysis or the construction of the program was canceled
    /// ([`InternalError::Canceled`], see
    /// [`set_execution_policy`](Self::set_execution_policy)).
    pub fn dump(&self, stage: DumpStage, target: Target) -> Result<DumpOutcome, DriverError> {
        let text = match stage {
            DumpStage::Tokens => self.dump_files(|file, text| {
                Ok(backseat_syntax::lex(file, text)
                    .map_err(InternalError::from)?
                    .dump())
            })?,
            DumpStage::Cst => {
                let parses: HashMap<FileId, &Parse> = self.parses().into_iter().collect();
                self.dump_files(|file, _| {
                    Ok(parses
                        .get(&file)
                        .map(|parse| parse.dump())
                        .unwrap_or_default())
                })?
            }
            DumpStage::Ast => self.dump_ast()?,
            DumpStage::Bir | DumpStage::BirWithComptime | DumpStage::LlvmIr => {
                if has_error(self.load_diagnostics()) {
                    return Ok(DumpOutcome::HasErrors);
                }
                let Some(program) = self.checked_bir()? else {
                    return Ok(DumpOutcome::HasErrors);
                };
                if stage == DumpStage::LlvmIr {
                    let Some(module_name) = self.module_name() else {
                        return Ok(DumpOutcome::HasErrors);
                    };
                    let context = LlvmContext::new();
                    lower_program(&context, program, target, &module_name)
                        .map_err(InternalError::from)?
                        .llvm_ir()
                } else {
                    let mut text = self.dump_bir(program)?;
                    if stage == DumpStage::BirWithComptime {
                        self.append_evaluation_units(&mut text)?;
                    }
                    text
                }
            }
        };
        Ok(DumpOutcome::Text(text))
    }

    /// The diagnostics that belong to the dump of `stage`:
    ///
    /// - [`DumpStage::Tokens`]: the lexical diagnostics, from lexing every file again with
    ///   `backseat_syntax::lex`.
    /// - [`DumpStage::Cst`] and [`DumpStage::Ast`]: the lexical and syntax diagnostics (of the
    ///   structural parser and the expression stage), i.e. `backseat_syntax::Parse::diagnostics`
    ///   of every file. Lowering to the AST adds no diagnostics, and neither do the
    ///   compile-time blocks whose outcomes the AST dump shows.
    /// - [`DumpStage::Bir`], [`DumpStage::BirWithComptime`] and [`DumpStage::LlvmIr`]: all
    ///   diagnostics ([`diagnostics`](Self::diagnostics)), including the semantic ones, because
    ///   these stages need a program without errors.
    ///
    /// For a project, every stage starts with the load diagnostics (`E0064`), and the
    /// diagnostics of tokens, CST and AST are those of `project.bs` followed by those of the
    /// modules in module-path order. So a program whose only errors are semantic (e.g. an
    /// unresolved name) has no errors in the diagnostics of tokens, CST and AST.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if lexing rejects a text that the source map accepted, or if
    /// semantic analysis was canceled ([`InternalError::Canceled`], see
    /// [`set_execution_policy`](Self::set_execution_policy)).
    pub fn dump_diagnostics(&self, stage: DumpStage) -> Result<Cow<'_, [Diagnostic]>, DriverError> {
        if stage.requires_error_free_program() {
            return Ok(Cow::Borrowed(self.diagnostics()?));
        }
        let mut diagnostics = self.load_diagnostics().to_vec();
        for (file, parse) in self.parses() {
            if stage == DumpStage::Tokens {
                let text = self.source_text(file);
                diagnostics.extend(
                    backseat_syntax::lex(file, text)
                        .map_err(InternalError::from)?
                        .diagnostics()
                        .iter()
                        .cloned(),
                );
            } else {
                diagnostics.extend(parse.diagnostics().iter().cloned());
            }
        }
        Ok(Cow::Owned(diagnostics))
    }

    /// Runs the program's `main` function with the compile-time interpreter and the database's
    /// execution policy, by default the full budgets (decision
    /// 0010-interpreter-and-host-interface, §9, and decision 0011-execution-policy, §1). This is
    /// the interpreted half of the differential tests, which compare the low 8 bits of the
    /// result with the exit status of the native executable (decision
    /// 0006-entry-point-and-linking, §1).
    ///
    /// The run uses `backseat_sema::Database::interpret`. It is not part of the program's
    /// analysis and adds nothing to [`diagnostics`](Self::diagnostics). The program may have
    /// errors in functions that `main` does not call; only the errors of `main` and of the
    /// functions it calls prevent the run ([`InterpretOutcome::NotPerformed`]), as does a
    /// missing `main`. The run starts at the entry function that semantic analysis determines
    /// (`backseat_sema::Database::entry_function`), the one that the checked BIR program
    /// records for code generation: `main` of the module `main` in a project, the file's `main`
    /// in a single file (decision 0025-modules-imports-and-the-scheduler, §9). A run that exhausts
    /// the step budget, exceeds the call-depth limit or overflows in an arithmetic intrinsic is
    /// [`InterpretOutcome::Failed`] with the code of the program error and a
    /// message that names the error and the call stack. A run that reaches a call of an extern
    /// function stops there, since the interpreter cannot call C functions (decision
    /// 0017-first-output-slice, §7, §8), and is [`InterpretOutcome::ExternCall`] with the
    /// function's name; an extern call in a function that the run never reaches does not stop
    /// it.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the analysis or the run was canceled
    /// ([`InternalError::Canceled`]), which the driver never does, for a violated compiler
    /// invariant while building the BIR or interpreting it ([`InternalError::Interpretation`]),
    /// and if `main` returned a value that is not an `I32` ([`InternalError::MainResult`]).
    pub fn interpret_main(&self) -> Result<InterpretOutcome, DriverError> {
        // The entry function that sema determines, the same that the checked BIR program
        // records for code generation (decision 0025-modules-imports-and-the-scheduler, §9).
        let main = self
            .database
            .entry_function()
            .map_err(InternalError::from)?;
        let Some(main) = main else {
            return Ok(InterpretOutcome::NotPerformed);
        };
        let result = self.database.interpret(main).map_err(InternalError::from)?;
        match result {
            Ok(Value::I32(value)) => Ok(InterpretOutcome::Returned(value)),
            Ok(
                value @ (Value::Unit
                | Value::TokenSequence(_)
                | Value::Type(_)
                | Value::Function(_)
                | Value::Memoized(_)),
            ) => Err(InternalError::MainResult { ty: value.ty() }.into()),
            Err(failure) => {
                let code = failure.program_error_code();
                match failure {
                    InterpretError::NotPerformed => Ok(InterpretOutcome::NotPerformed),
                    InterpretError::Failed(error) => match error.kind {
                        EvaluationErrorKind::Host(Refusal::Extern(function)) => {
                            Ok(InterpretOutcome::ExternCall {
                                function: extern_function_name(&self.database, function),
                            })
                        }
                        EvaluationErrorKind::Host(_)
                        | EvaluationErrorKind::Internal(_)
                        | EvaluationErrorKind::StepBudgetExhausted { .. }
                        | EvaluationErrorKind::CallDepthExceeded { .. }
                        | EvaluationErrorKind::Mismatch { .. }
                        | EvaluationErrorKind::PathCallArgumentCount { .. }
                        | EvaluationErrorKind::PathCallArgumentType { .. }
                        | EvaluationErrorKind::ArithmeticOverflow { .. } => {
                            Ok(InterpretOutcome::Failed {
                                message: failure_message(&self.database, &error),
                                code,
                            })
                        }
                    },
                    InterpretError::Internal(error) => {
                        Err(InternalError::Interpretation(error).into())
                    }
                }
            }
        }
    }

    /// The parses of every file with their IDs: the single file, or `project.bs` followed by
    /// the modules in module-path order.
    fn parses(&self) -> Vec<(FileId, &Parse)> {
        match &self.input {
            CompilationInput::SingleFile { parse, .. } => vec![(parse.file(), parse)],
            CompilationInput::Project(files) => {
                std::iter::once((files.project_file(), files.project_parse().as_parse()))
                    .chain(
                        files
                            .modules()
                            .iter()
                            .map(|module| (module.file(), module.parse())),
                    )
                    .collect()
            }
        }
    }

    /// The text of the file `file` of the source map; empty for an unknown file.
    fn source_text(&self, file: FileId) -> &str {
        self.sources()
            .get(file)
            .map_or("", backseat_base::SourceFile::text)
    }

    /// The dump of every file by `dump_file`, which gets the file's ID and text: a single file
    /// without a heading, or `project.bs` and the modules of a project, each after its heading
    /// and with a blank line between two of them.
    ///
    /// # Errors
    ///
    /// The errors of `dump_file`.
    fn dump_files(
        &self,
        mut dump_file: impl FnMut(FileId, &str) -> Result<String, DriverError>,
    ) -> Result<String, DriverError> {
        let CompilationInput::Project(files) = &self.input else {
            let file = self.file();
            return dump_file(file, self.source_text(file));
        };
        let project_file = files.project_file();
        let mut text = format!(
            "// project file ({})\n",
            backseat_project::PROJECT_FILE_NAME
        );
        text.push_str(&dump_file(project_file, self.source_text(project_file))?);
        for module in files.modules() {
            let _ = write!(
                text,
                "\n// module {} ({})\n",
                module.path(),
                module.relative_file()
            );
            text.push_str(&dump_file(module.file(), self.source_text(module.file()))?);
        }
        Ok(text)
    }

    /// The dump of the constructed program (`backseat_sema::Database::program`) for
    /// [`DumpStage::Ast`]: the line of each compile-time block ends with its outcome, and the
    /// line of each injected function with its origin. A project's modules have their headings.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn dump_ast(&self) -> Result<String, DriverError> {
        let program = self.database.program().map_err(InternalError::from)?;
        let mut notes: HashMap<NodeId, String> = self
            .database
            .block_outcomes()
            .map_err(InternalError::from)?
            .iter()
            .map(|outcome| {
                (
                    outcome.block().into(),
                    outcome.result().description().to_owned(),
                )
            })
            .collect();
        notes.extend(self.registration_notes(program)?);
        let notes = |node| notes.get(&node).cloned();
        let runs = self.hook_runs(program)?;
        let hooks = |class| runs.get(&class).cloned().unwrap_or_default();
        // The embedded `core` library is not part of the dumped program.
        let core = self.database.core_module();
        let shown = |module| Some(module) != core;
        let CompilationInput::Project(files) = &self.input else {
            let lines = self.line_index(self.file())?;
            return Ok(program.dump_modules_with_notes(shown, &lines, notes, hooks));
        };
        let mut displays = HashMap::new();
        for module in files.modules() {
            displays.insert(
                module.path().clone(),
                (module.relative_file(), self.line_index(module.file())?),
            );
        }
        Ok(program.dump_project_modules(
            shown,
            |module| {
                let (file, lines) = displays.get(program.module_path(module)?)?;
                Some(ModuleDisplay { file, lines })
            },
            notes,
            hooks,
        ))
    }

    /// The attribute and hook runs of each class of the constructed program `program`, in the
    /// order they ran, which end the class in the dump of the AST (decision
    /// 0026-initialization-hooks-and-edit-ownership, §14; decision 0036-attributes, §16): the
    /// run's unit, its handler by its name (its path in a project) and its outcome,
    /// `attribute: shapes::Point::attribute@1:3 derive::add_fields committed`, `hook:
    /// shapes::Point::hook@6:5 derive::add_tag committed`. The attribute runs come first, as
    /// they run first; an attribute whose path named no handler shows its path as written.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn hook_runs(&self, program: &Ast) -> Result<HashMap<ClassId, Vec<ClassRun>>, DriverError> {
        let files = self.module_files()?;
        let lines_of = |span: Option<Span>| {
            span.and_then(|span| files.get(&span.file()))
                .map(|(_, lines)| lines)
        };
        let mut runs: HashMap<ClassId, Vec<ClassRun>> = HashMap::new();
        for outcome in self.database.hook_outcomes().map_err(InternalError::from)? {
            let class = outcome.class();
            let handler = match outcome.handler() {
                Some(handler) => self
                    .database
                    .function_name(handler)
                    .map_err(InternalError::from)?,
                None => None,
            };
            let outcome_text = outcome.result().description();
            let run = match (outcome.call(), outcome.attribute()) {
                (Some(call), _) => {
                    let lines = lines_of(program.provenance(call).and_then(Provenance::span));
                    let unit = program.hook_unit_name(call, class, lines);
                    let handler = handler.unwrap_or_else(|| "?".to_owned());
                    ClassRun::Hook(format!("{unit} {handler} {outcome_text}"))
                }
                (None, Some(attribute)) => {
                    let lines = lines_of(program.attribute_path_start(attribute));
                    let unit = program.attribute_unit_name(attribute, class, lines);
                    let handler = handler.unwrap_or_else(|| {
                        program
                            .attribute(attribute)
                            .map_or_else(|| "?".to_owned(), backseat_ast::Attribute::path_text)
                    });
                    ClassRun::Attribute(format!("{unit} {handler} {outcome_text}"))
                }
                (None, None) => continue,
            };
            runs.entry(class).or_default().push(run);
        }
        Ok(runs)
    }

    /// The dump of the checked BIR `program` for [`DumpStage::Bir`]: the header of each
    /// function, and the line of each extern function, that a compile-time block or a hook run
    /// injected ends with the comment `// injected by comptime@L:C at L:C`, the name of the
    /// block or the hook unit (`shapes::Point::hook@7:5`) and the position of the `inject`
    /// call, after the path of its file if it lies in another module's file
    /// (`at src/derive.bs:6:5`).
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn dump_bir(&self, program: &Program) -> Result<String, DriverError> {
        let constructed = self.database.program().map_err(InternalError::from)?;
        let files = self.module_files()?;
        let mut origins = HashMap::new();
        for (id, _) in program.entries() {
            let Some(decl) = self
                .database
                .declaration_of(id)
                .map_err(InternalError::from)?
            else {
                continue;
            };
            let note = constructed.injection_note_in(
                decl,
                |file| files.get(&file).map(|(_, lines)| lines),
                |file| files.get(&file).and_then(|(name, _)| name.as_deref()),
            );
            if let Some(note) = note {
                origins.insert(id, note);
            }
        }
        Ok(program.dump_with_header_notes(|id| origins.get(&id).cloned()))
    }

    /// The note that ends the line of each initialization with registrations in the dump of
    /// the constructed program `program` (decision 0026 §14): `registers add_tag (6:5),
    /// add_fields (7:5)`, each handler by its name (its path in a project) and the position of
    /// its registration's statement.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn registration_notes(&self, program: &Ast) -> Result<HashMap<NodeId, String>, DriverError> {
        let mut lines: HashMap<FileId, LineIndex> = HashMap::new();
        let mut registered: Vec<(InitId, Vec<String>)> = Vec::new();
        for module in program.modules() {
            let table = self
                .database
                .hook_table(module)
                .map_err(InternalError::from)?;
            for registration in table {
                // Only the registrations of an initialization end its line.
                let Some(init) = registration.init() else {
                    continue;
                };
                let name = self
                    .database
                    .function_name(registration.handler())
                    .map_err(InternalError::from)?
                    .unwrap_or_else(|| "?".to_owned());
                let mut position = "?:?".to_owned();
                if let Some(span) = program
                    .provenance(registration.call())
                    .and_then(Provenance::span)
                {
                    let lines = match lines.entry(span.file()) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => entry.insert(self.line_index(span.file())?),
                    };
                    if let Ok(line_col) = lines.line_col(span.range().start()) {
                        position = line_col.to_string();
                    }
                }
                let entry = format!("{name} ({position})");
                match registered.last_mut() {
                    Some((last, entries)) if *last == init => entries.push(entry),
                    Some(_) | None => registered.push((init, vec![entry])),
                }
            }
        }
        Ok(registered
            .into_iter()
            .map(|(init, entries)| (init.into(), format!("registers {}", entries.join(", "))))
            .collect())
    }

    /// The line index of the file of every module, with the file's path relative to the
    /// project directory (`src/derive.bs`) in a project; the single file has no path.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if a text is too large for a line index ([`line_index`]).
    ///
    /// [`line_index`]: Self::line_index
    fn module_files(&self) -> Result<HashMap<FileId, (Option<String>, LineIndex)>, DriverError> {
        let CompilationInput::Project(files) = &self.input else {
            let file = self.file();
            return Ok(HashMap::from([(file, (None, self.line_index(file)?))]));
        };
        files
            .modules()
            .iter()
            .map(|module| {
                Ok((
                    module.file(),
                    (
                        Some(module.relative_file()),
                        self.line_index(module.file())?,
                    ),
                ))
            })
            .collect()
    }

    /// The line index of the text of `file`, which names compile-time blocks `comptime@L:C`.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the text is too large for a line index, which the source
    /// map, having accepted it, rules out.
    fn line_index(&self, file: FileId) -> Result<LineIndex, DriverError> {
        Ok(LineIndex::new(self.source_text(file)).map_err(InternalError::from)?)
    }

    /// Appends the compile-time evaluation units of the program and the functions that they
    /// called to `text`, the dump of its runtime program, in the format of
    /// [`DumpStage::BirWithComptime`].
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] with [`InternalError::Canceled`] if semantic analysis was
    /// canceled.
    fn append_evaluation_units(&self, text: &mut String) -> Result<(), DriverError> {
        let units = self
            .database
            .evaluation_units()
            .map_err(InternalError::from)?;
        text.push_str("\n// compile-time evaluation units\n");
        for unit in units {
            text.push('\n');
            // Type constants are printed by the names of their types, and
            // memoized factories by the names of their functions.
            text.push_str(&unit.dump_with_names(
                |handle| self.database.type_name(handle),
                |id| {
                    self.database
                        .function_of(id)
                        .ok()
                        .flatten()
                        .and_then(|function| self.database.function_name(function).ok().flatten())
                },
            ));
        }
        // The functions that the evaluations called and that the runtime
        // program does not show (decision 0033-core-library-and-prelude, §14).
        let called = self
            .database
            .functions_called_at_compile_time()
            .map_err(InternalError::from)?
            .map_err(InternalError::from)?;
        if !called.is_empty() {
            text.push_str("\n// functions called at compile time\n");
        }
        for (id, function) in called {
            text.push('\n');
            text.push_str(&function.dump_with_id(
                id,
                |handle| self.database.type_name(handle),
                |id| {
                    self.database
                        .function_of(id)
                        .ok()
                        .flatten()
                        .and_then(|function| self.database.function_name(function).ok().flatten())
                },
            ));
        }
        Ok(())
    }

    /// The checked BIR of the program, or `None` if it has errors.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if BIR construction found a violated invariant or semantic
    /// analysis was canceled.
    fn checked_bir(&self) -> Result<Option<&Program>, DriverError> {
        match self.database.bir().map_err(InternalError::from)? {
            CheckedBir::Built(program) => Ok(Some(program)),
            CheckedBir::HasErrors => Ok(None),
            CheckedBir::InternalError(error) => Err(InternalError::from(error).into()),
        }
    }

    /// The LLVM module name (decision 0006, §5; decision 0025, §1): the source file's name
    /// without directories, or the project's name; `None` for a project without a name.
    fn module_name(&self) -> Option<String> {
        match &self.input {
            CompilationInput::SingleFile { .. } => Some(
                self.path
                    .file_name()
                    .unwrap_or(self.path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
            ),
            CompilationInput::Project(files) => files.name().map(str::to_owned),
        }
    }
}

/// The default output path for the source file `input` in single-file mode.
///
/// It is the file name of `input` without its extension (`.bs` for every file that
/// [`Compilation::load`] accepts), next to the source file (`examples/answer.bs` →
/// `examples/answer`, `answer.bs` → `answer`; decision 0025-modules-imports-and-the-scheduler,
/// §2, which amends decision 0006-entry-point-and-linking, §8).
///
/// # Errors
///
/// Returns [`DriverError::NoOutputName`] if `input` has no file name (e.g. `..` or `/`).
pub fn default_output_path(input: &Path) -> Result<PathBuf, DriverError> {
    let stem = input.file_stem().ok_or_else(|| DriverError::NoOutputName {
        input: input.to_owned(),
    })?;
    Ok(input.with_file_name(stem))
}

/// The derived output path `output`, unless it is an existing directory.
///
/// # Errors
///
/// [`DriverError::OutputIsDirectory`] if `output` is an existing directory.
fn derived_output(output: PathBuf) -> Result<PathBuf, DriverError> {
    if output.is_dir() {
        Err(DriverError::OutputIsDirectory { path: output })
    } else {
        Ok(output)
    }
}

/// Whether `diagnostics` contain an error.
fn has_error(diagnostics: &[Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == Severity::Error)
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
    use backseat_sema::ExecutionPolicy;

    use super::*;

    /// Loads `text` as the source file `main.bs` in a new temporary directory, which is
    /// returned with the compilation so that it lives as long as the test needs it.
    fn compilation(text: &str) -> (tempfile::TempDir, Compilation) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main.bs");
        std::fs::write(&path, text).unwrap();
        let compilation = Compilation::load(path).unwrap();
        (dir, compilation)
    }

    #[test]
    fn interpret_main_returns_the_result_of_main() {
        let (_dir, compilation) = compilation(
            "function answer() ~> I32 { comptime 300 }\nfunction main() ~> I32 { answer() }\n",
        );
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::Returned(300)
        );
        // Interpreting adds no diagnostics.
        assert_eq!(compilation.diagnostics().unwrap(), []);
    }

    #[test]
    fn interpret_main_ignores_errors_outside_main_and_its_callees() {
        let (_dir, compilation) =
            compilation("function unused() ~> I32 { missing() }\nfunction main() ~> I32 { 7 }\n");
        assert!(compilation.has_errors().unwrap());
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::Returned(7)
        );
    }

    #[test]
    fn interpret_main_is_not_performed_for_errors_or_a_missing_main() {
        for text in [
            "function main() ~> I32 { missing() }\n",
            "function f() ~> I32 { missing() }\nfunction main() ~> I32 { f() }\n",
            "function main() ~> answer { 1 }\nfunction answer() ~> I32 { 1 }\n",
            "function answer() ~> I32 { 42 }\n",
            "",
        ] {
            let (_dir, compilation) = compilation(text);
            assert!(compilation.has_errors().unwrap(), "{text:?}");
            assert_eq!(
                compilation.interpret_main().unwrap(),
                InterpretOutcome::NotPerformed,
                "{text:?}"
            );
        }
    }

    #[test]
    fn interpret_main_reports_an_exhausted_budget_with_the_stack() {
        let (_dir, mut compilation) = compilation(
            "function g() ~> I32 { 1 }\nfunction f() ~> I32 { g() }\nfunction main() ~> I32 { f() }\n",
        );
        compilation.database.set_execution_policy(ExecutionPolicy {
            max_steps: 2,
            ..ExecutionPolicy::default()
        });
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::Failed {
                message: "interpreting `main` exceeded its budget of 2 steps \
                          (in `g`, called from `f`, called from `main`)"
                    .to_owned(),
                code: Some("E0042"),
            }
        );
    }

    #[test]
    fn interpret_main_reports_an_exceeded_call_depth() {
        let (_dir, mut compilation) =
            compilation("function f() ~> I32 { f() }\nfunction main() ~> I32 { f() }\n");
        compilation.database.set_execution_policy(ExecutionPolicy {
            max_call_depth: 3,
            ..ExecutionPolicy::default()
        });
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::Failed {
                message: "interpreting `main` exceeded the call depth limit of 3 \
                          (in `f` (3 times), called from `main`)"
                    .to_owned(),
                code: Some("E0043"),
            }
        );
    }

    #[test]
    fn interpret_main_stops_at_an_extern_call() {
        // `main` reaches `putchar` through `shout`: the run stops at the call, and the
        // comparison with the native run is not applicable (decision 0017-first-output-slice,
        // §8). Interpreting adds no diagnostics.
        let (_dir, compilation) = compilation(
            "unsafe extern function putchar(c: I32) ~> I32;
             function shout() ~> I32 { unsafe { putchar(33) } }
             function main() ~> I32 { shout(); 0 }
",
        );
        assert_eq!(compilation.diagnostics().unwrap(), []);
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::ExternCall {
                function: "putchar".to_owned()
            }
        );
        assert_eq!(compilation.diagnostics().unwrap(), []);
    }

    #[test]
    fn interpret_main_names_an_injected_extern_function() {
        let (_dir, injected) = compilation(
            "comptime { inject(`{ unsafe extern function putchar(c: I32) ~> I32; }`); }\n\
             function main() ~> I32 { unsafe { putchar(72) } }\n",
        );
        assert_eq!(
            injected.interpret_main().unwrap(),
            InterpretOutcome::ExternCall {
                function: "putchar".to_owned()
            }
        );
    }

    #[test]
    fn interpret_main_runs_past_an_unreached_extern_call() {
        // Only `shout` calls `putchar`, and `main` never calls `shout`: `main` is interpreted
        // completely, so the comparison with the native run still applies.
        let (_dir, compilation) = compilation(
            "unsafe extern function putchar(c: I32) ~> I32;
             function shout() ~> I32 { unsafe { putchar(33) } }
             function main() ~> I32 { 7 }
",
        );
        assert_eq!(
            compilation.interpret_main().unwrap(),
            InterpretOutcome::Returned(7)
        );
    }

    #[test]
    fn interpret_main_reports_cancellation_as_an_internal_error() {
        let (_dir, mut compilation) = compilation("function main() ~> I32 { 1 }\n");
        let policy = ExecutionPolicy::default();
        policy.cancellation.cancel();
        compilation.database.set_execution_policy(policy);
        let error = compilation.interpret_main().unwrap_err();
        assert!(
            matches!(error, DriverError::Internal(InternalError::Canceled(_))),
            "{error:?}"
        );
    }

    #[test]
    fn default_output_path_is_next_to_the_source_without_extension() {
        let output = |input: &str| default_output_path(Path::new(input)).unwrap();
        assert_eq!(output("examples/answer.bs"), Path::new("examples/answer"));
        assert_eq!(output("/abs/dir/answer.bs"), Path::new("/abs/dir/answer"));
        assert_eq!(output("answer.bs"), Path::new("answer"));
        assert_eq!(output("./answer.bs"), Path::new("./answer"));
        assert_eq!(output("dir/answer.tar.bs"), Path::new("dir/answer.tar"));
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
