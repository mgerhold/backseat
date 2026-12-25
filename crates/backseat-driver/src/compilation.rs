//! The compilation of one source file: loading and analysis ([`Compilation::load`]), building
//! an executable ([`Compilation::build`]) and dumping its intermediate representations
//! ([`Compilation::dump`]).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use backseat_base::{FileId, LineIndex, SourceMap, Target};
use backseat_codegen_llvm::{LlvmContext, lower_program};
use backseat_diagnostics::Diagnostic;
use backseat_ir::Program;
use backseat_sema::{
    CheckedBir, Database, Definition, Environment, EvaluationErrorKind, ExecutionPolicy,
    InterpretError, Refusal, Value,
};
use backseat_syntax::Parse;

use crate::config::BuildOptions;
use crate::environment::ProcessEnvironment;
use crate::error::{DriverError, InternalError};
use crate::interpret::{InterpretOutcome, extern_function_name, failure_message};
use crate::link::link;

/// The extension of Backseat source files, without the dot.
const SOURCE_EXTENSION: &str = "bs";

/// The prefix of the temporary directories that hold object files.
const TEMP_DIR_PREFIX: &str = "backseat-";

/// The name of the object file in the temporary directory.
const OBJECT_FILE_NAME: &str = "program.o";

/// A loaded and analyzed source file.
///
/// [`Compilation::load`] reads, parses and lowers the file and sets up the semantic database
/// with the default [`ExecutionPolicy`], which
/// [`set_execution_policy`](Self::set_execution_policy) replaces, and with the
/// [`ProcessEnvironment`], which [`set_environment`](Self::set_environment) replaces; semantic
/// analysis runs on demand (e.g. by [`diagnostics`](Self::diagnostics)). The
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
    /// The abstract syntax tree (`backseat_ast::Ast::dump`).
    Ast,
    /// The checked Backseat intermediate representation (`backseat_ir::Program::dump`).
    Bir,
    /// The checked BIR as in [`Bir`](Self::Bir), followed by the compile-time evaluation units
    /// (`backseat_sema::Database::evaluation_units`, each dumped with
    /// `backseat_ir::Function::dump`): an empty line, the heading
    /// `// compile-time evaluation units` and every unit in source order, each preceded by an
    /// empty line (decision record 0010-interpreter-and-host-interface, §5). A file without
    /// compile-time code ends with the heading.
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
        let mut database = Database::new(text, ast, parse.diagnostics().clone());
        database.set_environment(Rc::new(ProcessEnvironment));
        Ok(Self {
            path,
            sources,
            file,
            parse,
            database,
        })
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
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] with [`InternalError::Canceled`] if semantic analysis was
    /// canceled through the flag of the [execution policy](Self::set_execution_policy).
    pub fn diagnostics(&self) -> Result<&[Diagnostic], DriverError> {
        Ok(self.database.diagnostics().map_err(InternalError::from)?)
    }

    /// Whether the file has any error diagnostic.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] with [`InternalError::Canceled`] if semantic analysis was
    /// canceled (see [`diagnostics`](Self::diagnostics)).
    pub fn has_errors(&self) -> Result<bool, DriverError> {
        Ok(self.database.has_errors().map_err(InternalError::from)?)
    }

    /// Compiles the file to a native executable with `options`.
    ///
    /// The pipeline is: checked BIR, LLVM lowering (including the LLVM verifier), object
    /// emission to memory, writing the object to a fresh temporary directory and linking it
    /// (decision 0006-entry-point-and-linking, §5–§8): statically against musl with `ld.lld`
    /// for a musl target, dynamically against glibc with the linker driver for a glibc target
    /// (decision 0023-portable-executables). If the file has errors, it stops before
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
    /// - [`DriverError::MuslDirNotSet`] for a musl target without
    ///   [`BuildOptions::musl_dir`].
    /// - [`DriverError::LinkerNotFound`], [`DriverError::LldNotFound`],
    ///   [`DriverError::LinkerSpawn`] or [`DriverError::LinkerFailed`] if linking fails.
    /// - [`DriverError::Internal`] for a compiler bug in BIR construction, LLVM lowering or
    ///   object emission, and if semantic analysis was canceled ([`InternalError::Canceled`],
    ///   see [`set_execution_policy`](Self::set_execution_policy)).
    pub fn build(&self, options: &BuildOptions) -> Result<BuildOutcome, DriverError> {
        let Some(program) = self.checked_bir()? else {
            return Ok(BuildOutcome::HasErrors);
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
        link(options, &object, &output)?;
        // Dropping `temp_dir` removes it on every path above. Removal is best effort: a
        // leftover directory under the temporary directory does not fail a successful build.
        drop(temp_dir);
        Ok(BuildOutcome::Executable(output))
    }

    /// The dump text of the intermediate representation `stage` of the file, as printed by
    /// `backseat dump`. The formats are those of the crates that own the representations (see
    /// [`DumpStage`]); they are meant for debugging and tests, not as a stable interface.
    ///
    /// The AST is that of the constructed program (`backseat_sema::Database::program`), after
    /// every compile-time block has run: the line of each block ends with its outcome
    /// (`committed`, `rolled back` or `not performed`), and each injected function follows its
    /// block, its line ending with `injected by comptime@L:C at L:C`, the block and the
    /// position of the `inject` call. The BIR marks the header of an injected function with the
    /// comment `// injected by comptime@L:C at L:C`.
    ///
    /// Tokens, CST and AST are dumped for every file, also if it has errors: they contain the
    /// error nodes that recovery produced. The diagnostics that belong to a dump are returned by
    /// [`dump_diagnostics`](Self::dump_diagnostics). BIR (also with the compile-time evaluation
    /// units) and LLVM IR exist only for a program without errors; for a file with errors the
    /// result is [`DumpOutcome::HasErrors`] and no BIR or LLVM work is done. The LLVM IR is lowered for `target` with the source file's name as
    /// module name, as [`build`](Self::build) does, and has passed the LLVM verifier.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] for a compiler bug in lexing, BIR construction or LLVM
    /// lowering, and if semantic analysis or the construction of the program was canceled
    /// ([`InternalError::Canceled`], see
    /// [`set_execution_policy`](Self::set_execution_policy)).
    pub fn dump(&self, stage: DumpStage, target: Target) -> Result<DumpOutcome, DriverError> {
        let text = match stage {
            DumpStage::Tokens => backseat_syntax::lex(self.file, self.database.source_text())
                .map_err(InternalError::from)?
                .dump(),
            DumpStage::Cst => self.parse.dump(),
            DumpStage::Ast => self.dump_ast()?,
            DumpStage::Bir | DumpStage::BirWithComptime | DumpStage::LlvmIr => {
                let Some(program) = self.checked_bir()? else {
                    return Ok(DumpOutcome::HasErrors);
                };
                if stage == DumpStage::LlvmIr {
                    let context = LlvmContext::new();
                    lower_program(&context, program, target, &self.module_name())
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

    /// The diagnostics that belong to the dump of `stage`, in source order:
    ///
    /// - [`DumpStage::Tokens`]: the lexical diagnostics, from lexing the file again with
    ///   `backseat_syntax::lex`.
    /// - [`DumpStage::Cst`] and [`DumpStage::Ast`]: the lexical and syntax diagnostics (of the
    ///   structural parser and the expression stage), i.e. `backseat_syntax::Parse::diagnostics`
    ///   of [`parse`](Self::parse). Lowering to the AST adds no diagnostics, and neither do the
    ///   compile-time blocks whose outcomes the AST dump shows.
    /// - [`DumpStage::Bir`], [`DumpStage::BirWithComptime`] and [`DumpStage::LlvmIr`]: all
    ///   diagnostics of the file
    ///   ([`diagnostics`](Self::diagnostics)), including the semantic ones, because these stages
    ///   need a program without errors.
    ///
    /// So a file whose only errors are semantic (e.g. an unresolved name) has no errors in the
    /// diagnostics of tokens, CST and AST.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if lexing rejects the text that the source map accepted, or if
    /// semantic analysis was canceled ([`InternalError::Canceled`], see
    /// [`set_execution_policy`](Self::set_execution_policy)).
    pub fn dump_diagnostics(&self, stage: DumpStage) -> Result<Cow<'_, [Diagnostic]>, DriverError> {
        Ok(match stage {
            DumpStage::Tokens => Cow::Owned(
                backseat_syntax::lex(self.file, self.database.source_text())
                    .map_err(InternalError::from)?
                    .diagnostics()
                    .as_slice()
                    .to_vec(),
            ),
            DumpStage::Cst | DumpStage::Ast => Cow::Borrowed(self.parse.diagnostics().as_slice()),
            DumpStage::Bir | DumpStage::BirWithComptime | DumpStage::LlvmIr => {
                Cow::Borrowed(self.diagnostics()?)
            }
        })
    }

    /// Runs the program's `main` function with the compile-time interpreter and the database's
    /// execution policy, by default the full budgets (decision
    /// 0010-interpreter-and-host-interface, §9, and decision 0011-execution-policy, §1). This is
    /// the interpreted half of the differential tests, which compare the low 8 bits of the
    /// result with the exit status of the native executable (decision
    /// 0006-entry-point-and-linking, §1).
    ///
    /// The run uses `backseat_sema::Database::interpret`. It is not part of the program's
    /// analysis and adds nothing to [`diagnostics`](Self::diagnostics). The file may have errors
    /// in functions that `main` does not call; only the errors of `main` and of the functions
    /// it calls prevent the run ([`InterpretOutcome::NotPerformed`]), as does a missing `main`.
    /// A run that exhausts the step budget or exceeds the call-depth limit is
    /// [`InterpretOutcome::Failed`] with a message that names the error and the call stack. A
    /// run that reaches a call of an extern function stops there, since the interpreter cannot
    /// call C functions (decision 0017-first-output-slice, §7, §8), and is
    /// [`InterpretOutcome::ExternCall`] with the function's name; an extern call in a function
    /// that the run never reaches does not stop it.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the analysis or the run was canceled
    /// ([`InternalError::Canceled`]), which the driver never does, for a violated compiler
    /// invariant while building the BIR or interpreting it ([`InternalError::Interpretation`]),
    /// and if `main` returned a value that is not an `I32` ([`InternalError::MainResult`]).
    pub fn interpret_main(&self) -> Result<InterpretOutcome, DriverError> {
        let main = self.database.lookup("main").map_err(InternalError::from)?;
        let Some(Definition::Function(main)) = main else {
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
            Err(InterpretError::NotPerformed) => Ok(InterpretOutcome::NotPerformed),
            Err(InterpretError::Failed(error)) => match error.kind {
                EvaluationErrorKind::Host(Refusal::Extern(function)) => {
                    Ok(InterpretOutcome::ExternCall {
                        function: extern_function_name(&self.database, function),
                    })
                }
                EvaluationErrorKind::Host(_)
                | EvaluationErrorKind::Internal(_)
                | EvaluationErrorKind::StepBudgetExhausted { .. }
                | EvaluationErrorKind::CallDepthExceeded { .. } => Ok(InterpretOutcome::Failed(
                    failure_message(&self.database, &error),
                )),
            },
            Err(InterpretError::Internal(error)) => {
                Err(InternalError::Interpretation(error).into())
            }
        }
    }

    /// The dump of the constructed program (`backseat_sema::Database::program`) for
    /// [`DumpStage::Ast`]: the line of each compile-time block ends with its outcome, and the
    /// line of each injected function with its origin.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn dump_ast(&self) -> Result<String, DriverError> {
        let program = self.database.program().map_err(InternalError::from)?;
        let outcomes: HashMap<_, _> = self
            .database
            .block_outcomes()
            .map_err(InternalError::from)?
            .iter()
            .map(|outcome| (outcome.block(), outcome.result().description()))
            .collect();
        let lines = self.line_index()?;
        Ok(program.dump_with_block_notes(&lines, |block| {
            outcomes.get(&block).map(|&outcome| outcome.to_owned())
        }))
    }

    /// The dump of the checked BIR `program` for [`DumpStage::Bir`]: the header of each
    /// function, and the line of each extern function, that a compile-time block injected ends
    /// with the comment `// injected by comptime@L:C at L:C`.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the construction was canceled.
    fn dump_bir(&self, program: &Program) -> Result<String, DriverError> {
        let constructed = self.database.program().map_err(InternalError::from)?;
        let lines = self.line_index()?;
        let mut origins = HashMap::new();
        for (id, _) in program.entries() {
            if let Some(decl) = self
                .database
                .declaration_of(id)
                .map_err(InternalError::from)?
                && let Some(note) = constructed.injection_note(decl, &lines)
            {
                origins.insert(id, note);
            }
        }
        Ok(program.dump_with_header_notes(|id| origins.get(&id).cloned()))
    }

    /// The line index of the source text, which names compile-time blocks `comptime@L:C`.
    ///
    /// # Errors
    ///
    /// [`DriverError::Internal`] if the text is too large for a line index, which the source
    /// map, having accepted it, rules out.
    fn line_index(&self) -> Result<LineIndex, DriverError> {
        Ok(LineIndex::new(self.database.source_text()).map_err(InternalError::from)?)
    }

    /// Appends the compile-time evaluation units of the file to `text`, the dump of its
    /// runtime program, in the format of [`DumpStage::BirWithComptime`].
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
        Ok(())
    }

    /// The checked BIR of the file, or `None` if the file has errors.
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
            InterpretOutcome::Failed(
                "interpreting `main` exceeded its budget of 2 steps \
                 (in `g`, called from `f`, called from `main`)"
                    .to_owned()
            )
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
            InterpretOutcome::Failed(
                "interpreting `main` exceeded the call depth limit of 3 \
                 (in `f` (3 times), called from `main`)"
                    .to_owned()
            )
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
