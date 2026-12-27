//! The observed outcome of a fixture, produced by the caller's outcome
//! function.

use std::fmt;

use backseat_base::{FileId, SourceMap};
use backseat_diagnostics::Diagnostics;

use crate::CompileOutcome;

/// What happened when a fixture was compiled and, if requested, run.
///
/// The outcome function of the consuming test target creates it; the harness
/// compares it against the fixture's [`Expectations`](crate::Expectations).
/// Diagnostic positions are resolved through `sources`, so the source map
/// must contain the fixture's files and every file referenced by a
/// diagnostic's primary label.
#[derive(Debug)]
pub struct ObservedOutcome {
    /// Whether the compiler reported success or failure.
    compile: CompileOutcome,
    /// The source files the diagnostics refer to.
    sources: SourceMap,
    /// The fixture's files within `sources`.
    files: ObservedFiles,
    /// The top-level diagnostics in emission order.
    diagnostics: Diagnostics,
    /// The program execution, if the program was run.
    run: Option<ObservedRun>,
    /// The interpretation of `main`, if it was interpreted.
    interpretation: Option<ObservedInterpretation>,
}

/// The files of a fixture within the source map of an [`ObservedOutcome`].
#[derive(Debug)]
enum ObservedFiles {
    /// The `.bs` file of a single-file fixture.
    SingleFile(FileId),
    /// Every file of the compilation of a multi-file fixture, with its path
    /// relative to the fixture directory (`project.bs`, `src/a.bs`).
    Project(Vec<(FileId, String)>),
}

impl ObservedOutcome {
    /// Creates the outcome of compiling a single-file fixture, without a
    /// run of the program.
    ///
    /// `file` is the fixture's source file within `sources`; expected
    /// diagnostic positions refer to it.
    #[must_use]
    pub const fn new(
        compile: CompileOutcome,
        sources: SourceMap,
        file: FileId,
        diagnostics: Diagnostics,
    ) -> Self {
        Self::with_files(
            compile,
            sources,
            ObservedFiles::SingleFile(file),
            diagnostics,
        )
    }

    /// Creates the outcome of compiling a multi-file fixture, without a run
    /// of the program.
    ///
    /// `files` names every file of the compilation within `sources` by its
    /// path relative to the fixture directory, with `/` separators
    /// (`project.bs`, `src/a.bs`); the `file` keys of the expected
    /// diagnostics refer to these paths.
    #[must_use]
    pub fn for_project(
        compile: CompileOutcome,
        sources: SourceMap,
        files: impl IntoIterator<Item = (FileId, String)>,
        diagnostics: Diagnostics,
    ) -> Self {
        Self::with_files(
            compile,
            sources,
            ObservedFiles::Project(files.into_iter().collect()),
            diagnostics,
        )
    }

    /// Creates an outcome without a run of the program.
    const fn with_files(
        compile: CompileOutcome,
        sources: SourceMap,
        files: ObservedFiles,
        diagnostics: Diagnostics,
    ) -> Self {
        Self {
            compile,
            sources,
            files,
            diagnostics,
            run: None,
            interpretation: None,
        }
    }

    /// Adds the observed execution of the compiled program.
    #[must_use]
    pub fn with_run(mut self, run: ObservedRun) -> Self {
        self.run = Some(run);
        self
    }

    /// Adds the observed interpretation of the program's `main` function, the interpreted half
    /// of the differential check.
    #[must_use]
    pub fn with_interpretation(mut self, interpretation: ObservedInterpretation) -> Self {
        self.interpretation = Some(interpretation);
        self
    }

    /// Whether the compiler reported success or failure.
    #[must_use]
    pub const fn compile(&self) -> CompileOutcome {
        self.compile
    }

    /// The source files the diagnostics refer to.
    #[must_use]
    pub const fn sources(&self) -> &SourceMap {
        &self.sources
    }

    /// The source file of a single-file fixture within
    /// [`sources`](Self::sources), or `None` for a multi-file fixture.
    #[must_use]
    pub const fn file(&self) -> Option<FileId> {
        match self.files {
            ObservedFiles::SingleFile(file) => Some(file),
            ObservedFiles::Project(_) => None,
        }
    }

    /// Whether this is the outcome of a multi-file fixture
    /// ([`for_project`](Self::for_project)).
    #[must_use]
    pub const fn is_project(&self) -> bool {
        matches!(self.files, ObservedFiles::Project(_))
    }

    /// The path relative to the fixture directory of `file`, a file of a
    /// multi-file fixture; `None` for a single-file fixture and for a file
    /// that is not one of the fixture's.
    #[must_use]
    pub fn relative_path(&self, file: FileId) -> Option<&str> {
        match &self.files {
            ObservedFiles::SingleFile(_) => None,
            ObservedFiles::Project(files) => files
                .iter()
                .find(|(id, _)| *id == file)
                .map(|(_, path)| path.as_str()),
        }
    }

    /// The top-level diagnostics in emission order.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// The observed execution, or `None` if the program was not run.
    #[must_use]
    pub const fn run(&self) -> Option<&ObservedRun> {
        self.run.as_ref()
    }

    /// The observed interpretation of `main`, or `None` if it was not interpreted.
    #[must_use]
    pub const fn interpretation(&self) -> Option<&ObservedInterpretation> {
        self.interpretation.as_ref()
    }
}

/// The observed execution of a compiled program.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedRun {
    /// How the program terminated.
    termination: Termination,
    /// Everything the program wrote to standard output.
    stdout: String,
}

impl ObservedRun {
    /// Creates an observed execution.
    pub fn new(termination: Termination, stdout: impl Into<String>) -> Self {
        Self {
            termination,
            stdout: stdout.into(),
        }
    }

    /// How the program terminated.
    #[must_use]
    pub const fn termination(&self) -> &Termination {
        &self.termination
    }

    /// Everything the program wrote to standard output.
    #[must_use]
    pub fn stdout(&self) -> &str {
        &self.stdout
    }
}

/// How a program run by an outcome function terminated.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Termination {
    /// The program exited with the given status.
    Exited(i32),
    /// The program exceeded the fixture's timeout and was stopped.
    TimedOut,
    /// The program terminated in another way, e.g. by a signal; the string
    /// describes how.
    Abnormal(String),
}

impl fmt::Display for Termination {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(status) => write!(formatter, "exit status {status}"),
            Self::TimedOut => formatter.write_str("timeout"),
            Self::Abnormal(description) => {
                write!(formatter, "abnormal termination ({description})")
            }
        }
    }
}

/// How the interpretation of a program's `main` function by the compile-time interpreter ended
/// (differential execution, decision record 0010-interpreter-and-host-interface, §9).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObservedInterpretation {
    /// `main` returned this `I32` value. Its low 8 bits must equal the expected exit status.
    Returned(i32),
    /// `main` was not interpreted because it or a function it calls has errors, or because the
    /// program has no `main`.
    NotPerformed,
    /// The interpretation failed, e.g. because it exhausted its step budget; the string
    /// describes the error and its call stack.
    Failed(String),
    /// The interpretation stopped at a call of an extern function, which the interpreter
    /// cannot call (decision record 0017-first-output-slice, §8): the differential comparison is
    /// not applicable and passes, and only the native result is checked.
    NotApplicable,
}

impl ObservedInterpretation {
    /// The exit status that the interpreted `main` corresponds to: the low 8 bits of its
    /// result in two's complement (`result & 0xFF`, decision record
    /// 0006-entry-point-and-linking, §1), or `None` if it returned no value.
    #[must_use]
    pub const fn exit_status(&self) -> Option<i32> {
        match self {
            Self::Returned(value) => Some(*value & 0xFF),
            Self::NotPerformed | Self::Failed(_) | Self::NotApplicable => None,
        }
    }
}

impl fmt::Display for ObservedInterpretation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Returned(value) => {
                write!(
                    formatter,
                    "returned {value} (exit status {})",
                    *value & 0xFF
                )
            }
            Self::NotPerformed => formatter.write_str("was not performed"),
            Self::Failed(message) => write!(formatter, "failed: {message}"),
            Self::NotApplicable => formatter.write_str("stopped at a call of an extern function"),
        }
    }
}
