//! The expectation file format of a fixture (decision record 0002, §3).

use std::fmt;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::Path;
use std::time::Duration;

use backseat_diagnostics::Severity;
use serde::{Deserialize, Deserializer};

/// Default value of `timeout-seconds` in a `[run]` table.
const DEFAULT_TIMEOUT_SECONDS: NonZeroU64 = match NonZeroU64::new(10) {
    Some(seconds) => seconds,
    None => NonZeroU64::MIN,
};

/// Severities that expectation files can name, in the order they are listed
/// in error messages.
const SEVERITIES: [Severity; 3] = [Severity::Error, Severity::Warning, Severity::Note];

/// Whether compilation succeeds or fails, as expected by a fixture or as
/// observed by an outcome function.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CompileOutcome {
    /// The compiler reported success.
    Success,
    /// The compiler reported failure.
    Failure,
}

impl CompileOutcome {
    /// The name used in expectation files (`"success"` or `"failure"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }
}

impl fmt::Display for CompileOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The parsed and validated expectations of one fixture.
///
/// Created by [`Expectations::parse`] from the contents of a fixture's
/// `.toml` file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Expectations {
    /// Expected compile outcome (`[compile] outcome`).
    compile: CompileOutcome,
    /// Expected program execution (`[run]`), if the program is to be run.
    run: Option<RunExpectation>,
    /// Expected top-level diagnostics (`[[diagnostics]]`), in file order.
    diagnostics: Vec<ExpectedDiagnostic>,
}

impl Expectations {
    /// Parses and validates the contents of an expectation file.
    ///
    /// # Errors
    ///
    /// Returns an [`ExpectationError`] if the text is not valid TOML, has
    /// unknown keys, missing required keys or values of the wrong type or
    /// range, or if the expectations contradict each other.
    pub fn parse(text: &str) -> Result<Self, ExpectationError> {
        let raw: RawExpectations = toml::from_str(text)?;
        let expectations = Self {
            compile: raw.compile.outcome.into(),
            run: raw.run.map(RunExpectation::try_from).transpose()?,
            diagnostics: raw.diagnostics,
        };
        expectations.validate()?;
        Ok(expectations)
    }

    /// Checks the rules that span several keys.
    fn validate(&self) -> Result<(), ExpectationError> {
        if let Some(index) = self
            .diagnostics
            .iter()
            .position(|diagnostic| diagnostic.message.is_empty())
        {
            return Err(ExpectationError::EmptyMessage { index });
        }
        let expects_error = self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error);
        match self.compile {
            CompileOutcome::Failure if self.run.is_some() => Err(ExpectationError::RunAfterFailure),
            CompileOutcome::Failure if !expects_error => Err(ExpectationError::FailureWithoutError),
            CompileOutcome::Success if expects_error => Err(ExpectationError::ErrorWithSuccess),
            CompileOutcome::Failure | CompileOutcome::Success => Ok(()),
        }
    }

    /// Checks the `file` keys of the expected diagnostics against the kind
    /// of the fixture (decision 0025 §16): `directory` is the fixture
    /// directory of a multi-file fixture, or `None` for a single-file one.
    ///
    /// In a single-file fixture no entry may have a `file` key. In a
    /// multi-file fixture every entry needs one, and it must be a relative
    /// path with `/` separators to a file inside `directory`.
    pub(crate) fn check_files(&self, directory: Option<&Path>) -> Result<(), ExpectationError> {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            match (directory, diagnostic.file.as_deref()) {
                (None, None) => {}
                (None, Some(_)) => return Err(ExpectationError::FileInSingleFile { index }),
                (Some(_), None) => return Err(ExpectationError::MissingFileKey { index }),
                (Some(directory), Some(file)) => {
                    if file.starts_with('/') || Path::new(file).is_absolute() {
                        return Err(ExpectationError::AbsoluteFile {
                            index,
                            file: file.to_owned(),
                        });
                    }
                    let canonical = file.split('/').all(|component| {
                        !component.is_empty()
                            && component != "."
                            && component != ".."
                            && !component.contains('\\')
                    });
                    if !canonical || !directory.join(file).is_file() {
                        return Err(ExpectationError::UnknownFile {
                            index,
                            file: file.to_owned(),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Expected compile outcome.
    #[must_use]
    pub const fn compile(&self) -> CompileOutcome {
        self.compile
    }

    /// Expected program execution, or `None` if the fixture is only
    /// compiled.
    ///
    /// An outcome function builds and runs the program if and only if this
    /// returns `Some`, with the given timeout.
    #[must_use]
    pub const fn run(&self) -> Option<&RunExpectation> {
        self.run.as_ref()
    }

    /// Expected top-level diagnostics in the order of the expectation file.
    #[must_use]
    pub fn diagnostics(&self) -> &[ExpectedDiagnostic] {
        &self.diagnostics
    }
}

/// Error returned by [`Expectations::parse`].
#[derive(Debug, thiserror::Error)]
pub enum ExpectationError {
    /// The text is not valid TOML or does not match the schema (unknown
    /// key, missing key, wrong type or invalid value).
    #[error("{0}")]
    Syntax(#[from] toml::de::Error),
    /// A `[run]` table is given with `outcome = "failure"`.
    #[error("`[run]` is only allowed with `outcome = \"success\"`")]
    RunAfterFailure,
    /// `outcome = "failure"` without an expected error diagnostic.
    #[error(
        "`outcome = \"failure\"` requires at least one `[[diagnostics]]` entry with `severity = \"error\"`"
    )]
    FailureWithoutError,
    /// An expected error diagnostic with `outcome = "success"`.
    #[error(
        "`outcome = \"success\"` contradicts the expected `[[diagnostics]]` entry with `severity = \"error\"`"
    )]
    ErrorWithSuccess,
    /// An expected diagnostic has an empty `message`, which would match
    /// every message.
    #[error("`message` of `[[diagnostics]]` entry {} must not be empty", .index + 1)]
    EmptyMessage {
        /// Zero-based index of the entry in the file.
        index: usize,
    },
    /// An expected diagnostic of a single-file fixture has a `file` key.
    #[error(
        "`[[diagnostics]]` entry {} has a `file` key, which only multi-file fixtures allow",
        .index + 1
    )]
    FileInSingleFile {
        /// Zero-based index of the entry in the file.
        index: usize,
    },
    /// An expected diagnostic of a multi-file fixture has no `file` key.
    #[error(
        "`[[diagnostics]]` entry {} has no `file` key, which every diagnostic of a multi-file \
         fixture needs",
        .index + 1
    )]
    MissingFileKey {
        /// Zero-based index of the entry in the file.
        index: usize,
    },
    /// The `file` key of an expected diagnostic is an absolute path.
    #[error(
        "`file = {file:?}` of `[[diagnostics]]` entry {} is absolute; give the path relative to \
         the fixture directory",
        .index + 1
    )]
    AbsoluteFile {
        /// Zero-based index of the entry in the file.
        index: usize,
        /// The value of the key.
        file: String,
    },
    /// A `[run]` table has neither `exit-status` nor `trap = true`.
    #[error("`[run]` requires either `exit-status` or `trap = true`")]
    MissingRunEnd,
    /// A `[run]` table has both `exit-status` and `trap`.
    #[error("`exit-status` and `trap` exclude each other in `[run]`")]
    ExitStatusAndTrap,
    /// A `[run]` table has `trap = false`.
    #[error("`trap = false` is not allowed; leave `trap` out and give `exit-status` instead")]
    TrapFalse,
    /// A `[run]` table has `program-error` without `trap = true`.
    #[error("`program-error` is only allowed with `trap = true`")]
    ProgramErrorWithoutTrap,
    /// The `file` key of an expected diagnostic names no file of the
    /// fixture directory, or is not a plain relative path with `/`
    /// separators.
    #[error(
        "`file = {file:?}` of `[[diagnostics]]` entry {} names no file of the fixture directory",
        .index + 1
    )]
    UnknownFile {
        /// Zero-based index of the entry in the file.
        index: usize,
        /// The value of the key.
        file: String,
    },
}

/// How the run of a program is expected to end (`[run]`, decision record
/// 0002 §3, amended by decision 0033-core-library-and-prelude, §7).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ExpectedEnd {
    /// The program exits with this status (`exit-status`), and the low 8
    /// bits of the interpreted `main`'s result equal it.
    ExitStatus(i32),
    /// The program ends by the trap signal of the target (`trap = true`),
    /// and the interpretation of `main` fails with a program error.
    Trap {
        /// The code that the program error must have (`program-error`), if
        /// given.
        program_error: Option<String>,
    },
}

/// The expected execution of a successfully compiled program (`[run]`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RunExpectation {
    /// How the run is expected to end.
    end: ExpectedEnd,
    /// Expected standard output, compared exactly, if given.
    stdout: Option<String>,
    /// Time limit of the execution in seconds.
    timeout_seconds: NonZeroU64,
}

impl RunExpectation {
    /// How the run is expected to end: with `exit-status`, or by a trap
    /// (`trap = true`) with the optional `program-error`.
    #[must_use]
    pub const fn end(&self) -> &ExpectedEnd {
        &self.end
    }

    /// Expected exit status (`exit-status`), or `None` if the program is
    /// expected to trap.
    #[must_use]
    pub const fn exit_status(&self) -> Option<i32> {
        match self.end {
            ExpectedEnd::ExitStatus(status) => Some(status),
            ExpectedEnd::Trap { .. } => None,
        }
    }

    /// Expected standard output (`stdout`), or `None` if it is not compared.
    #[must_use]
    pub fn stdout(&self) -> Option<&str> {
        self.stdout.as_deref()
    }

    /// Time limit of the execution (`timeout-seconds`, default 10 seconds).
    ///
    /// The outcome function enforces it and reports
    /// [`Termination::TimedOut`](crate::Termination::TimedOut) when it is
    /// exceeded.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds.get())
    }
}

impl TryFrom<RawRun> for RunExpectation {
    type Error = ExpectationError;

    /// Checks that exactly one of `exit-status` and `trap = true` is given,
    /// and `program-error` only with `trap = true`.
    fn try_from(raw: RawRun) -> Result<Self, Self::Error> {
        let end = match (raw.exit_status, raw.trap, raw.program_error) {
            (Some(_), Some(_), _) => return Err(ExpectationError::ExitStatusAndTrap),
            (_, Some(false), _) => return Err(ExpectationError::TrapFalse),
            (_, None, Some(_)) => return Err(ExpectationError::ProgramErrorWithoutTrap),
            (Some(status), None, None) => ExpectedEnd::ExitStatus(status),
            (None, Some(true), program_error) => ExpectedEnd::Trap { program_error },
            (None, None, None) => return Err(ExpectationError::MissingRunEnd),
        };
        Ok(Self {
            end,
            stdout: raw.stdout,
            timeout_seconds: raw.timeout_seconds,
        })
    }
}

/// The `[run]` table, before validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawRun {
    /// Expected exit status.
    #[serde(default)]
    exit_status: Option<i32>,
    /// Whether the program is expected to trap.
    #[serde(default)]
    trap: Option<bool>,
    /// The expected code of the interpretation's program error.
    #[serde(default)]
    program_error: Option<String>,
    /// Expected standard output, compared exactly, if given.
    #[serde(default)]
    stdout: Option<String>,
    /// Time limit of the execution in seconds.
    #[serde(default = "default_timeout_seconds")]
    timeout_seconds: NonZeroU64,
}

/// Returns the default of `timeout-seconds` for `serde`.
const fn default_timeout_seconds() -> NonZeroU64 {
    DEFAULT_TIMEOUT_SECONDS
}

/// One expected top-level diagnostic (`[[diagnostics]]`).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedDiagnostic {
    /// Expected severity.
    #[serde(deserialize_with = "deserialize_severity")]
    severity: Severity,
    /// Expected diagnostic code, compared exactly, if given.
    #[serde(default)]
    code: Option<String>,
    /// Case-sensitive substring of the expected message.
    message: String,
    /// The file of the primary label relative to the fixture directory, with
    /// `/` separators; required in multi-file fixtures, forbidden in
    /// single-file ones.
    #[serde(default)]
    file: Option<String>,
    /// One-based line of the start of the primary label.
    line: NonZeroU32,
    /// One-based column (in Unicode scalar values) of the start of the
    /// primary label.
    column: NonZeroU32,
}

impl ExpectedDiagnostic {
    /// Expected severity.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// Expected diagnostic code, or `None` if the code is not compared.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// Case-sensitive substring that the observed message must contain.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The file of the primary label relative to the fixture directory
    /// (`src/a.bs`, `project.bs`), or `None` in a single-file fixture.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    /// One-based line of the start of the primary label.
    #[must_use]
    pub const fn line(&self) -> NonZeroU32 {
        self.line
    }

    /// One-based column of the start of the primary label, counted in
    /// Unicode scalar values.
    #[must_use]
    pub const fn column(&self) -> NonZeroU32 {
        self.column
    }
}

impl fmt::Display for ExpectedDiagnostic {
    /// Formats the expectation as `severity[code] containing "message" at
    /// line:column`, with `file:` before the line in a multi-file fixture.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.severity.as_str())?;
        if let Some(code) = &self.code {
            write!(formatter, "[{code}]")?;
        }
        write!(formatter, " containing {:?} at ", self.message)?;
        if let Some(file) = &self.file {
            write!(formatter, "{file}:")?;
        }
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

/// Deserializes a severity from its name (see [`Severity::as_str`]).
fn deserialize_severity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Severity, D::Error> {
    let name = String::deserialize(deserializer)?;
    SEVERITIES
        .into_iter()
        .find(|severity| severity.as_str() == name)
        .ok_or_else(|| {
            let expected: Vec<String> = SEVERITIES
                .iter()
                .map(|severity| format!("`{}`", severity.as_str()))
                .collect();
            serde::de::Error::custom(format!(
                "unknown severity `{name}`, expected one of {}",
                expected.join(", ")
            ))
        })
}

/// The top level of an expectation file, before validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExpectations {
    /// The `[compile]` table.
    compile: RawCompile,
    /// The optional `[run]` table.
    #[serde(default)]
    run: Option<RawRun>,
    /// The `[[diagnostics]]` entries.
    #[serde(default)]
    diagnostics: Vec<ExpectedDiagnostic>,
}

/// The `[compile]` table.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCompile {
    /// The expected compile outcome.
    outcome: RawOutcome,
}

/// The value of `[compile] outcome`.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawOutcome {
    /// `"success"`.
    Success,
    /// `"failure"`.
    Failure,
}

impl From<RawOutcome> for CompileOutcome {
    fn from(outcome: RawOutcome) -> Self {
        match outcome {
            RawOutcome::Success => Self::Success,
            RawOutcome::Failure => Self::Failure,
        }
    }
}
