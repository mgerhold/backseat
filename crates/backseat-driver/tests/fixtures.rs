//! Runs the program-level fixtures under the repository's `tests/` directory through the driver
//! API, one trial per fixture (decision record 0002, `backseat-fixtures`).
//!
//! The outcome function [`outcome`] compiles a single-file fixture with [`Compilation::load`]
//! and a multi-file fixture (a project, decision 0025-modules-imports-and-the-scheduler, §16)
//! with [`Compilation::load_project`], and both with [`Compilation::build`], never through the
//! CLI or its text output:
//!
//! - The compile outcome is the result of the build: [`BuildOutcome::Executable`] is success,
//!   [`BuildOutcome::HasErrors`] is failure. Every program without errors is therefore lowered
//!   to LLVM IR, emitted and linked, also if the fixture has no `[run]` table, so that internal
//!   errors of the back end fail compile-only fixtures as well.
//! - The diagnostics are [`Compilation::diagnostics`] with the compilation's source map, from
//!   which the harness computes the one-based line and column of each primary label. For a
//!   project, every file of the compilation is named by its path relative to the fixture
//!   directory (`project.bs`, `src/a.bs`), which the `file` keys of the expectations name.
//! - If the fixture has a `[run]` table and the build succeeded, the executable is run without
//!   arguments, with empty standard input and the fixture's timeout; its exit status and
//!   standard output are captured, standard error is not compared.
//! - The program runs without network access, in new user and network namespaces
//!   (`unshare --user --map-root-user --net`, decision record 0002, §3). If they cannot be
//!   created, the program is not run and the fixture fails with [`OutcomeError::Isolation`],
//!   which names the cause and the requirements. The trial `run-step/no-network` runs a probe
//!   through the same run step and checks that it sees only the loopback interface and no
//!   route ([`no_network`]).
//! - If the fixture has a `[run]` table, `main` (of a project: its entry point, `main` in
//!   `src/main.bs`) is also interpreted with
//!   [`Compilation::interpret_main`] and the default execution policy, whether or not the build
//!   succeeded. The harness compares the low 8 bits of its result with the expected exit status
//!   (differential execution, decision 0010-interpreter-and-host-interface, §9); this target only
//!   reports the [`InterpretOutcome`] as an [`ObservedInterpretation`]. A run that stops at a
//!   call of an extern function ([`InterpretOutcome::ExternCall`]) is
//!   [`ObservedInterpretation::NotApplicable`], for which the harness checks only the native
//!   result (decision 0017-first-output-slice, §8).
//! - A run that failed with a program error is [`ObservedInterpretation::Failed`] with the code
//!   that the driver names for it ([`InterpretOutcome::Failed`]), which a fixture with
//!   `trap = true` expects; an internal compiler error of the run is
//!   [`ObservedInterpretation::Internal`], a mismatch. A program that ends by the trap signal of
//!   the target (`Target::trap_signal`, `SIGILL` on x86-64 Linux) is [`Termination::Trapped`],
//!   any other signal [`Termination::Abnormal`] (decision 0033-core-library-and-prelude, §7).
//!
//! A [`DriverError`] (an unreadable file, a missing or failing linker, an internal compiler
//! error) or a disagreement between [`Compilation::has_errors`] and the build result makes the
//! outcome function fail, and a panic in the compiler fails the trial (`libtest-mimic` catches
//! it). Neither can be an expected outcome.
//!
//! The configuration is fixed as far as possible, so results do not depend on the developer's
//! environment: the target is the default `x86_64-unknown-linux-musl` (decision
//! 0023-portable-executables) and the linker is [`Lld::default`] (`ld.lld` on `PATH`, as in
//! the Nix dev shell); `BACKSEAT_LINKER` and `BACKSEAT_LLD` are ignored. Only the musl
//! directory comes from the environment (`BACKSEAT_MUSL_DIR`, set by the dev shell), because
//! it has no fixed location; an installation of the compiler is ignored (decision
//! 0030-distributable-compiler, §5). Without it every fixture that builds fails with
//! [`DriverError::MuslDirNotSet`]. Each fixture
//! builds into its own temporary directory, which also holds the driver's temporary files and is
//! removed afterwards; a project is never built into its own `build/` directory.
//!
//! Run the fixtures with `cargo test -p backseat-driver --test fixtures`; append
//! `-- codegen/answer` to run a single one.
//!
//! This target uses `harness = false`, so it is not compiled with `cfg(test)` and follows the
//! lint rules for non-test code (decision record 0003).

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write as _};
use std::net::{Ipv4Addr, UdpSocket};
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use backseat_diagnostics::Diagnostics;
use backseat_driver::{
    BuildOptions, BuildOutcome, Compilation, DEFAULT_TARGET, DriverError, InternalError,
    InterpretOutcome, LinkerDriver, Lld, musl_dir_from_environment,
};
use backseat_fixtures::{
    CompileOutcome, Fixture, ObservedInterpretation, ObservedOutcome, ObservedRun, Termination,
};
use backseat_project::PROJECT_FILE_NAME;
use libtest_mimic::{Arguments, Trial};
use tempfile::TempDir;

/// The file name of the executable in a fixture's temporary directory.
const EXECUTABLE_NAME: &str = "program";

/// The program that runs fixture programs in new user and network namespaces ([`isolated`]).
const UNSHARE: &str = "unshare";

/// The prefix of every error message of `unshare`.
const UNSHARE_MESSAGE_PREFIX: &str = "unshare: ";

/// The name of the trial that checks that fixture programs have no network access.
const NO_NETWORK_TRIAL: &str = "run-step/no-network";

/// The command-line argument that makes this executable run the [`network_probe`].
const NETWORK_PROBE_ARGUMENT: &str = "--backseat-network-probe";

/// The standard output of the [`network_probe`] without network access: only the loopback
/// interface exists, and no route leads anywhere.
const NETWORK_PROBE_ISOLATED: &str = "interfaces: lo\nudp-connect: NetworkUnreachable\n";

/// The timeout of the [`network_probe`].
const NETWORK_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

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
    /// The running program could not be waited for or stopped.
    #[error("cannot run the program {path}: {source}")]
    Run {
        /// The path of the executable.
        path: String,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The program could not be started without network access, so it was not run.
    #[error(
        "cannot run the program {path} without network access: {cause}\n\
         Fixture programs run in new user and network namespaces \
         (`unshare --user --map-root-user --net`, decision record 0002, §3). This needs \
         `unshare` (util-linux, part of the Nix dev shell) on `PATH` and unprivileged user \
         namespaces. Ubuntu 23.10 and later restrict them through AppArmor; allow them with \
         `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`. Elsewhere, check \
         `user.max_user_namespaces` and `kernel.unprivileged_userns_clone`."
    )]
    Isolation {
        /// The path of the executable.
        path: String,
        /// Why the namespaces could not be created, e.g. the message of `unshare`.
        cause: String,
    },
    /// The standard output of the program could not be read.
    #[error("cannot read the standard output of the program: {0}")]
    Stdout(#[source] io::Error),
    /// The standard error of the program could not be read.
    #[error("cannot read the standard error of the program: {0}")]
    Stderr(#[source] io::Error),
    /// A thread that reads the standard output or standard error of the program panicked.
    #[error("a thread reading the output of the program panicked")]
    OutputReader,
}

fn main() -> ExitCode {
    // The [`no_network`] trial starts this executable again as its probe.
    if env::args_os().nth(1).as_deref() == Some(OsStr::new(NETWORK_PROBE_ARGUMENT)) {
        return network_probe();
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut trials = match backseat_fixtures::trials(&root, outcome) {
        Ok(trials) => trials,
        Err(error) => {
            // Nothing sensible remains to be done if standard error is closed.
            let _ = writeln!(io::stderr(), "error: {error}");
            return ExitCode::FAILURE;
        }
    };
    trials.push(Trial::test(NO_NETWORK_TRIAL, || {
        no_network().map_err(Into::into)
    }));
    libtest_mimic::run(&Arguments::from_args(), trials).exit_code()
}

/// Compiles `fixture` through the driver API and, if its expectations have a `[run]` table,
/// runs the executable and interprets `main`.
fn outcome(fixture: &Fixture) -> Result<ObservedOutcome, OutcomeError> {
    let compilation = if fixture.is_project() {
        Compilation::load_project(fixture.source_path())?
    } else {
        Compilation::load(fixture.source_path())?
    };
    let dir = TempDir::new().map_err(OutcomeError::TempDir)?;
    let options = BuildOptions {
        linker: LinkerDriver::default(),
        lld: Lld::default(),
        musl_dir: musl_dir_from_environment(None, DEFAULT_TARGET),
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
    let sources = compilation.sources().clone();
    let mut observed = match compilation.project_files() {
        None => ObservedOutcome::new(compile, sources, compilation.file(), diagnostics),
        Some(files) => ObservedOutcome::for_project(
            compile,
            sources,
            std::iter::once((files.project_file(), PROJECT_FILE_NAME.to_owned())).chain(
                files
                    .modules()
                    .iter()
                    .map(|module| (module.file(), module.relative_file())),
            ),
            diagnostics,
        ),
    };
    if let Some(run) = fixture.expectations().run() {
        if let Some(executable) = executable {
            observed = observed.with_run(execute(&executable, run.timeout())?);
        }
        observed = observed.with_interpretation(interpret(&compilation)?);
    }
    Ok(observed)
}

/// Interprets the `main` function of `compilation` and reports how the interpretation ended.
///
/// An internal compiler error of the run is [`ObservedInterpretation::Internal`], which the
/// harness reports as a mismatch; every other [`DriverError`] fails the fixture.
fn interpret(compilation: &Compilation) -> Result<ObservedInterpretation, OutcomeError> {
    let outcome = match compilation.interpret_main() {
        Ok(outcome) => outcome,
        Err(DriverError::Internal(error @ InternalError::Interpretation(_))) => {
            return Ok(ObservedInterpretation::Internal(
                DriverError::Internal(error).to_string(),
            ));
        }
        Err(error) => return Err(error.into()),
    };
    Ok(match outcome {
        InterpretOutcome::Returned(value) => ObservedInterpretation::Returned(value),
        InterpretOutcome::NotPerformed => ObservedInterpretation::NotPerformed,
        InterpretOutcome::Failed { message, code } => ObservedInterpretation::Failed {
            message,
            code: code.map(String::from),
        },
        // The interpreter cannot call C functions: the comparison is not applicable (decision
        // 0017-first-output-slice, §8).
        InterpretOutcome::ExternCall { .. } => ObservedInterpretation::NotApplicable,
    })
}

/// Runs `executable` without arguments and with empty standard input, and captures how it
/// terminated and its standard output. A program that runs longer than `timeout` is killed and
/// reported as [`Termination::TimedOut`].
///
/// The program runs without network access ([`isolated`]); if that cannot be ensured, the
/// program is not run and the result is [`OutcomeError::Isolation`].
fn execute(executable: &Path, timeout: Duration) -> Result<ObservedRun, OutcomeError> {
    execute_with_args(executable, &[], timeout)
}

/// Runs `program` with `args` like [`execute`]. Used by [`execute`] and by the [`no_network`]
/// trial, which runs the [`network_probe`] through the same code.
fn execute_with_args(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<ObservedRun, OutcomeError> {
    let path = program.display().to_string();
    let mut child = isolated(program, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| OutcomeError::Isolation {
            path: path.clone(),
            cause: format!("cannot start `{UNSHARE}`: {source}"),
        })?;
    // Standard output and standard error are read on separate threads, so a program that fills
    // a pipe cannot block while it is waited for.
    let stdout = read_on_thread(child.stdout.take());
    let stderr = read_on_thread(child.stderr.take());
    let status = wait(&mut child, timeout).map_err(|source| OutcomeError::Run {
        path: path.clone(),
        source,
    })?;
    let stdout = stdout
        .join()
        .map_err(|_| OutcomeError::OutputReader)?
        .map_err(OutcomeError::Stdout)?;
    let stderr = stderr
        .join()
        .map_err(|_| OutcomeError::OutputReader)?
        .map_err(OutcomeError::Stderr)?;

    // `unshare` reports every failure, before or instead of starting the program, on standard
    // error with its name as prefix (and then exits). The program's own standard error is
    // otherwise not compared.
    let stderr = String::from_utf8_lossy(&stderr);
    if let Some(message) = stderr.lines().next()
        && message.starts_with(UNSHARE_MESSAGE_PREFIX)
        && status.is_some_and(|status| !status.success())
    {
        return Err(OutcomeError::Isolation {
            path,
            cause: message.to_owned(),
        });
    }

    let termination = status.map_or(Termination::TimedOut, termination);
    Ok(ObservedRun::new(
        termination,
        String::from_utf8_lossy(&stdout),
    ))
}

/// How a program that ended with `status` terminated: with its exit status, by the trap signal
/// of the fixtures' target (decision 0033-core-library-and-prelude, §7), or abnormally, e.g.
/// by another signal.
fn termination(status: ExitStatus) -> Termination {
    if let Some(code) = status.code() {
        return Termination::Exited(code);
    }
    if status.signal() == Some(DEFAULT_TARGET.trap_signal()) {
        return Termination::Trapped;
    }
    Termination::Abnormal(status.to_string())
}

/// The command that runs `program` with `args` in new user and network namespaces (decision
/// record 0002, §3): `unshare --user --map-root-user --net -- <program> <args>`.
///
/// The new network namespace has only a loopback interface, which is down, so the program can
/// reach no network, not even the host's loopback. The user namespace lets an unprivileged user
/// create the network namespace; the program runs as `root` inside it, mapped to the calling
/// user. `unshare` does not fork: it replaces itself with the program, so the child process is
/// the program itself, and killing it on a timeout leaves no process behind.
fn isolated(program: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(UNSHARE);
    command
        .args(["--user", "--map-root-user", "--net", "--"])
        .arg(program)
        .args(args);
    command
}

/// Reads everything from `pipe` on a new thread.
fn read_on_thread(mut pipe: Option<impl Read + Send + 'static>) -> JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = &mut pipe {
            pipe.read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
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

/// Checks that a program run through [`execute_with_args`], the run step of every fixture, has
/// no network access: it runs this executable as the [`network_probe`] and expects to see only
/// the loopback interface and an unreachable network.
fn no_network() -> Result<(), String> {
    let probe = env::current_exe().map_err(|error| format!("cannot locate the probe: {error}"))?;
    let run = execute_with_args(&probe, &[NETWORK_PROBE_ARGUMENT], NETWORK_PROBE_TIMEOUT)
        .map_err(|error| error.to_string())?;
    let expected = ObservedRun::new(Termination::Exited(0), NETWORK_PROBE_ISOLATED);
    if run == expected {
        Ok(())
    } else {
        Err(format!(
            "the probe has network access: expected {} and standard output {:?}, observed {} \
             and standard output {:?}",
            expected.termination(),
            expected.stdout(),
            run.termination(),
            run.stdout(),
        ))
    }
}

/// The probe of the [`no_network`] trial, run when this executable is started with
/// [`NETWORK_PROBE_ARGUMENT`]. It writes two lines to standard output:
///
/// - `interfaces: …`: the comma-separated names of the network interfaces in
///   `/proc/net/dev`, which lists those of the process's network namespace;
/// - `udp-connect: …`: the result of connecting a UDP socket to `192.0.2.1:9`, an address of
///   TEST-NET-1 (RFC 5737), which is never assigned. Connecting a UDP socket only looks up a
///   route and sends no packet, so the result does not depend on whether the internet is
///   reachable, and nothing leaves the machine. Without any route it fails with
///   [`io::ErrorKind::NetworkUnreachable`].
fn network_probe() -> ExitCode {
    let interfaces = fs::read_to_string("/proc/net/dev").map_or_else(
        |error| format!("error ({error})"),
        |table| {
            // Two header lines, then one line `<name>: <counters>` per interface.
            table
                .lines()
                .skip(2)
                .filter_map(|line| line.split_once(':'))
                .map(|(name, _)| name.trim())
                .collect::<Vec<_>>()
                .join(",")
        },
    );
    let connect = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)));
    let connect = match connect {
        Ok(()) => "connected".to_owned(),
        Err(error) => format!("{:?}", error.kind()),
    };
    match writeln!(
        io::stdout(),
        "interfaces: {interfaces}\nudp-connect: {connect}"
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
