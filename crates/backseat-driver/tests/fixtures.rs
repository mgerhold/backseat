//! Runs the program-level fixtures under the repository's `tests/` directory through the driver
//! API, one trial per fixture (decision record 0002, `backseat-fixtures`).
//!
//! The outcome function [`outcome`] compiles a fixture with [`Compilation::load`] and
//! [`Compilation::build`], never through the CLI or its text output:
//!
//! - The compile outcome is the result of the build: [`BuildOutcome::Executable`] is success,
//!   [`BuildOutcome::HasErrors`] is failure. Every program without errors is therefore lowered
//!   to LLVM IR, emitted and linked, also if the fixture has no `[run]` table, so that internal
//!   errors of the back end fail compile-only fixtures as well.
//! - The diagnostics are [`Compilation::diagnostics`] with the compilation's source map, from
//!   which the harness computes the one-based line and column of each primary label.
//! - If the fixture has a `[run]` table and the build succeeded, the executable is run without
//!   arguments, with empty standard input and the fixture's timeout; its exit status and
//!   standard output are captured, standard error is discarded.
//! - If the fixture has a `[run]` table, `main` is also interpreted with
//!   [`Compilation::interpret_main`] and the default execution policy, whether or not the build
//!   succeeded. The harness compares the low 8 bits of its result with the expected exit status
//!   (differential execution, decision 0010-interpreter-and-host-interface, §9); this target only
//!   reports the [`InterpretOutcome`] as an [`ObservedInterpretation`]. A run that stops at a
//!   call of an extern function ([`InterpretOutcome::ExternCall`]) is
//!   [`ObservedInterpretation::NotApplicable`], for which the harness checks only the native
//!   result (decision 0017-first-output-slice, §8).
//!
//! A [`DriverError`] (an unreadable file, a missing or failing linker, an internal compiler
//! error) or a disagreement between [`Compilation::has_errors`] and the build result makes the
//! outcome function fail, and a panic in the compiler fails the trial (`libtest-mimic` catches
//! it). Neither can be an expected outcome.
//!
//! The configuration is fixed, so results do not depend on the developer's environment: the
//! target is `x86_64-unknown-linux-gnu` and the linker driver is [`LinkerDriver::default`]
//! (`clang` on `PATH`, as in the Nix dev shell); `BACKSEAT_LINKER` is ignored. Each fixture
//! builds into its own temporary directory, which also holds the driver's temporary files and is
//! removed afterwards.
//!
//! Run the fixtures with `cargo test -p backseat-driver --test fixtures`; append
//! `-- codegen/answer` to run a single one.
//!
//! This target uses `harness = false`, so it is not compiled with `cfg(test)` and follows the
//! lint rules for non-test code (decision record 0003).

use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use backseat_diagnostics::Diagnostics;
use backseat_driver::{
    BuildOptions, BuildOutcome, Compilation, DriverError, InterpretOutcome, LinkerDriver,
};
use backseat_fixtures::{
    CompileOutcome, Fixture, ObservedInterpretation, ObservedOutcome, ObservedRun, Termination,
};
use tempfile::TempDir;

/// The file name of the executable in a fixture's temporary directory.
const EXECUTABLE_NAME: &str = "program";

/// How often a running program is checked for termination.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Why the outcome of a fixture could not be determined. Each of these fails the fixture.
#[derive(Debug, thiserror::Error)]
enum OutcomeError {
    /// The driver failed, e.g. because of an internal compiler error or a linker problem.
    #[error(transparent)]
    Driver(#[from] DriverError),
    /// The build result contradicts [`Compilation::has_errors`].
    #[error(
        "internal compiler error: `build` returned {build:?}, but `has_errors` is {has_errors}"
    )]
    Inconsistent {
        /// The result of [`Compilation::build`].
        build: BuildOutcome,
        /// The result of [`Compilation::has_errors`].
        has_errors: bool,
    },
    /// The temporary directory for the build could not be created.
    #[error("cannot create a temporary directory: {0}")]
    TempDir(#[source] io::Error),
    /// The built program could not be started, waited for or stopped.
    #[error("cannot run the program {path}: {source}")]
    Run {
        /// The path of the executable.
        path: String,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The standard output of the program could not be read.
    #[error("cannot read the standard output of the program: {0}")]
    Stdout(#[source] io::Error),
    /// The thread that reads the standard output of the program panicked.
    #[error("the thread reading the standard output of the program panicked")]
    StdoutReader,
}

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    backseat_fixtures::run(&root, outcome)
}

/// Compiles `fixture` through the driver API and, if its expectations have a `[run]` table,
/// runs the executable and interprets `main`.
fn outcome(fixture: &Fixture) -> Result<ObservedOutcome, OutcomeError> {
    let compilation = Compilation::load(fixture.source_path())?;
    let dir = TempDir::new().map_err(OutcomeError::TempDir)?;
    let options = BuildOptions {
        linker: LinkerDriver::default(),
        output: Some(dir.path().join(EXECUTABLE_NAME)),
        temp_root: Some(dir.path().to_owned()),
        ..BuildOptions::default()
    };
    let build = compilation.build(&options)?;
    let has_errors = compilation.has_errors()?;
    let (compile, executable) = match (build, has_errors) {
        (BuildOutcome::Executable(path), false) => (CompileOutcome::Success, Some(path)),
        (BuildOutcome::HasErrors, true) => (CompileOutcome::Failure, None),
        (build @ (BuildOutcome::Executable(_) | BuildOutcome::HasErrors), has_errors) => {
            return Err(OutcomeError::Inconsistent { build, has_errors });
        }
    };

    let diagnostics: Diagnostics = compilation.diagnostics()?.iter().cloned().collect();
    let mut observed = ObservedOutcome::new(
        compile,
        compilation.sources().clone(),
        compilation.file(),
        diagnostics,
    );
    if let Some(run) = fixture.expectations().run() {
        if let Some(executable) = executable {
            observed = observed.with_run(execute(&executable, run.timeout())?);
        }
        observed = observed.with_interpretation(interpret(&compilation)?);
    }
    Ok(observed)
}

/// Interprets the `main` function of `compilation` and reports how the interpretation ended.
fn interpret(compilation: &Compilation) -> Result<ObservedInterpretation, OutcomeError> {
    Ok(match compilation.interpret_main()? {
        InterpretOutcome::Returned(value) => ObservedInterpretation::Returned(value),
        InterpretOutcome::NotPerformed => ObservedInterpretation::NotPerformed,
        InterpretOutcome::Failed(message) => ObservedInterpretation::Failed(message),
        // The interpreter cannot call C functions: the comparison is not applicable (decision
        // 0017-first-output-slice, §8).
        InterpretOutcome::ExternCall { .. } => ObservedInterpretation::NotApplicable,
    })
}

/// Runs `executable` without arguments and with empty standard input, and captures how it
/// terminated and its standard output. A program that runs longer than `timeout` is killed and
/// reported as [`Termination::TimedOut`].
fn execute(executable: &Path, timeout: Duration) -> Result<ObservedRun, OutcomeError> {
    let run_error = |source| OutcomeError::Run {
        path: executable.display().to_string(),
        source,
    };
    let mut child = Command::new(executable)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(run_error)?;
    // Standard output is read on a separate thread, so a program that fills the pipe cannot
    // block while it is waited for.
    let mut stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stdout) = &mut stdout {
            stdout.read_to_end(&mut bytes)?;
        }
        Ok::<_, io::Error>(bytes)
    });
    let status = wait(&mut child, timeout).map_err(run_error)?;
    let stdout = reader
        .join()
        .map_err(|_| OutcomeError::StdoutReader)?
        .map_err(OutcomeError::Stdout)?;

    let termination = status.map_or(Termination::TimedOut, |status| {
        status.code().map_or_else(
            || Termination::Abnormal(status.to_string()),
            Termination::Exited,
        )
    });
    Ok(ObservedRun::new(
        termination,
        String::from_utf8_lossy(&stdout),
    ))
}

/// Waits for `child` to exit and returns its exit status, or kills it and returns `None` if it
/// runs longer than `timeout`.
fn wait(child: &mut Child, timeout: Duration) -> io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed() >= timeout {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(POLL_INTERVAL);
    }
}
