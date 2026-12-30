//! Test harness for program-level Backseat fixtures.
//!
//! This crate implements the fixture convention of
//! [decision record 0002](https://github.com/mgerhold/backseat/blob/main/docs/decisions/0002-test-fixture-conventions.md):
//! it discovers fixtures, parses their expectations and compares them with
//! an observed outcome. It never invokes the compiler: the consuming test
//! target supplies an *outcome function* that compiles (and, if requested,
//! runs) a fixture and reports what happened as an [`ObservedOutcome`].
//! Every fixture becomes one [`libtest_mimic`] trial named by its test name,
//! so `cargo test` reports each fixture separately and supports the usual
//! filtering, `--list`, `--ignored` and `--exact`.
//!
//! # Fixtures
//!
//! A *single-file fixture* is a Backseat source file and an expectation file
//! with the same stem in the same directory below a fixture root:
//!
//! ```text
//! tests/codegen/answer.bs      # Backseat source
//! tests/codegen/answer.toml    # expectations
//! ```
//!
//! A *multi-file fixture* (decision record 0025, §16) is a project: a
//! directory that contains `project.bs` and the modules in `src/`, with a
//! sibling expectation file of the same stem:
//!
//! ```text
//! tests/modules/import-cycle.toml
//! tests/modules/import-cycle/project.bs
//! tests/modules/import-cycle/src/a.bs
//! tests/modules/import-cycle/src/main.bs
//! ```
//!
//! The test name is the path relative to the root without extension, with
//! `/` separators (`codegen/answer`, `modules/import-cycle`). Every component
//! of the test name must be lowercase kebab-case; the files inside a fixture
//! directory follow the module naming of decision record 0025 §4 instead,
//! and a file there with an invalid module name is part of the program under
//! test, not an error of the fixture. Files with other extensions are
//! ignored. Fixtures are discovered recursively and run in sorted order,
//! compared component by component ([`discover`]).
//!
//! Discovery treats a directory with a sibling `.toml` file of the same stem
//! as a multi-file fixture and does not walk it further; every other
//! directory is a category or subdirectory and is walked. Each of the
//! following fails its fixture, naming the file concerned: a `.bs` file
//! without its `.toml` file; a directory that contains `project.bs` but has
//! no sibling `.toml` file; a `.toml` file with neither a `.bs` file nor a
//! directory of its stem, or with both; and a fixture directory without
//! `project.bs`. A fixture directory without `src/` is a project without
//! modules, which the compiler reports.
//!
//! ## Expectation file
//!
//! ```toml
//! # Required. Whether compilation is expected to succeed or fail.
//! [compile]
//! outcome = "success"          # "success" | "failure"
//!
//! # Optional; only allowed with outcome = "success".
//! # If present, the program is built and executed, and its `main` function
//! # is also interpreted (differential check).
//! [run]
//! exit-status = 42             # either this or `trap = true`
//! # trap = true                # the program ends by the target's trap signal
//! # program-error = "E0082"    # optional; only with `trap = true`
//! stdout = "hello\n"           # optional; exact match
//! timeout-seconds = 10         # optional; positive; default 10
//!
//! # Zero or more expected top-level diagnostics.
//! [[diagnostics]]
//! severity = "error"           # "error" | "warning" | "note"
//! code = "E0001"               # optional; exact match when given
//! message = "missing"          # required, non-empty; case-sensitive substring
//! file = "src/a.bs"            # required in multi-file fixtures, forbidden otherwise
//! line = 2                     # required; one-based line of the primary label start
//! column = 5                   # required; one-based column (Unicode scalar values)
//! ```
//!
//! In a multi-file fixture, `file` is the path of the file of the primary
//! label relative to the fixture directory, with `/` separators
//! (`file = "src/a.bs"`, `file = "project.bs"`), and `line` and `column`
//! refer to that file.
//!
//! The harness rejects, naming the `.toml` file: invalid TOML, unknown keys,
//! missing required keys, values of the wrong type, `line`, `column` or
//! `timeout-seconds` of zero, unknown severities, an empty `message`, a
//! `[run]` table with neither `exit-status` nor `trap = true`, with both,
//! with `trap = false` or with `program-error` but without `trap = true`
//! (decision 0033-core-library-and-prelude, §7), a `[run]` table with
//! `outcome = "failure"`, `outcome = "failure"` without an
//! expected `error` diagnostic, an expected `error` diagnostic with
//! `outcome = "success"`, a `file` key in a single-file fixture, and in a
//! multi-file fixture a missing `file` key, an absolute path and a path that
//! names no file of the fixture directory (also one with `.` or `..`
//! components).
//!
//! ## Matching rules
//!
//! - The compile outcome must be equal.
//! - With `[run]` and `exit-status`, the program must have exited with
//!   `exit-status` (a timeout, a trap or another abnormal termination is a
//!   mismatch) and, if given, written exactly `stdout`. Without `[run]`, the
//!   program must not have been run.
//! - With `[run]`, `main` must also have been interpreted; with
//!   `exit-status`, the low 8 bits of its `I32` result (`result & 0xFF`)
//!   must equal `exit-status`
//!   (differential execution, decision record
//!   0010-interpreter-and-host-interface, §9). An interpretation that was
//!   not performed or failed is a mismatch. The message names the
//!   interpreted value, the expected exit status and the native
//!   termination. Without `[run]`, `main` must not have been interpreted.
//! - With `trap = true` (decision record 0033-core-library-and-prelude,
//!   §7), the program must have ended by the trap signal of its target
//!   ([`Termination::Trapped`]; `SIGILL` on x86-64 Linux, taken from the
//!   target configuration by the outcome function); an exit with a status,
//!   another signal and a timeout are mismatches. `stdout` and
//!   `timeout-seconds` keep their meaning. The interpretation of `main`
//!   must have failed with a program error
//!   ([`ObservedInterpretation::Failed`]), with the code `program-error` if
//!   that key is given; a returned value, an interpretation that was not
//!   performed and an internal error are mismatches.
//! - If the interpretation stopped at a call of an extern function, which
//!   the interpreter cannot call
//!   ([`ObservedInterpretation::NotApplicable`]), the differential check is
//!   not applicable and passes; the exit status and `stdout` of the native
//!   run are still checked (decision record 0017-first-output-slice, §8).
//!   A fixture needs no key for this.
//! - The diagnostic list is exhaustive and order-independent: expected and
//!   observed top-level diagnostics are matched one to one, where a pair
//!   matches if severity, code (if expected) and position are equal (in a
//!   multi-file fixture also the file) and the expected message is a
//!   substring of the observed one. Unmatched entries on either side are
//!   mismatches, and their messages name the file in a multi-file fixture
//!   (`at src/a.bs:2:5`). Notes, help texts and secondary labels are not
//!   compared.
//! - A diagnostic without a location, such as `E0064` (a file below `src/`
//!   whose name is not a valid module name), can never match, since every
//!   expectation has a position; a fixture whose compilation reports one
//!   fails. Such diagnostics are tested by the tests of `backseat-driver`.
//! - All mismatches of a fixture are reported together, with the fixture
//!   path and the expected and observed values.
//!
//! # Adding a fixture
//!
//! 1. Pick the category directory below the fixture root (e.g.
//!    `tests/semantics/`, or `tests/modules/` for projects; create it with
//!    its first fixture) and a lowercase kebab-case name.
//! 2. Write the program to `<name>.bs`, or a project to the directory
//!    `<name>/` (`<name>/project.bs` and the modules in `<name>/src/`). Keep
//!    negative fixtures small, so they fail for exactly one reason.
//! 3. Write `<name>.toml` with the expected outcome. A failing fixture lists
//!    every diagnostic the compiler reports, including warnings; in a
//!    project, each with its `file`.
//! 4. Run `cargo test --workspace --locked` and check that the new test name
//!    appears and passes. List it with
//!    `cargo test -p <crate> --test <target> -- --list`.
//!
//! # Plugging in an outcome function
//!
//! A consuming crate (the driver, whose `fixtures` target runs the
//! repository's `tests/` fixtures) adds this crate as a dev-dependency and registers a test target without the
//! standard test harness:
//!
//! ```toml
//! [dev-dependencies]
//! backseat-fixtures = { path = "../backseat-fixtures" }
//!
//! [[test]]
//! name = "fixtures"
//! path = "tests/fixtures.rs"
//! harness = false
//! ```
//!
//! `tests/fixtures.rs` locates the fixture root relative to
//! `CARGO_MANIFEST_DIR` and passes its outcome function to [`run`]:
//!
//! ```no_run
//! use std::path::Path;
//! use std::process::ExitCode;
//!
//! use backseat_base::SourceMap;
//! use backseat_diagnostics::Diagnostics;
//! use backseat_fixtures::{CompileOutcome, Fixture, ObservedOutcome};
//!
//! fn outcome(fixture: &Fixture) -> Result<ObservedOutcome, String> {
//!     let mut sources = SourceMap::new();
//!     let Some(source) = fixture.source() else {
//!         // A multi-file fixture: load the project in the directory
//!         // `fixture.source_path()`, compile it, and create the outcome with
//!         // `ObservedOutcome::for_project`, which names every file of the
//!         // compilation by its path relative to the directory.
//!         let project = sources
//!             .add("project.bs", "project demo;\n")
//!             .map_err(|error| error.to_string())?;
//!         return Ok(ObservedOutcome::for_project(
//!             CompileOutcome::Success,
//!             sources,
//!             [(project, String::from("project.bs"))],
//!             Diagnostics::new(),
//!         ));
//!     };
//!     let file = sources
//!         .add(fixture.name(), source)
//!         .map_err(|error| error.to_string())?;
//!     // Compile `file` here and collect its diagnostics. If
//!     // `fixture.expectations().run()` is `Some`, also build and run the
//!     // program with its timeout and attach an `ObservedRun` with
//!     // `ObservedOutcome::with_run`, and interpret `main` and attach an
//!     // `ObservedInterpretation` with `ObservedOutcome::with_interpretation`.
//!     let diagnostics = Diagnostics::new();
//!     Ok(ObservedOutcome::new(
//!         CompileOutcome::Success,
//!         sources,
//!         file,
//!         diagnostics,
//!     ))
//! }
//!
//! fn main() -> ExitCode {
//!     let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
//!     backseat_fixtures::run(&root, outcome)
//! }
//! ```
//!
//! An outcome function returns `Err` only if it cannot determine an
//! outcome, e.g. because the compiler crashed or reported an internal error;
//! this fails the fixture, since a crash is never an expected outcome. A
//! panic inside the outcome function also fails just that fixture.
//!
//! The self-tests of this crate (`tests/self_test.rs`) are a working example
//! with a stub outcome function; `crates/backseat-driver/tests/fixtures.rs`
//! is the outcome function that compiles, runs and interprets fixtures with
//! the driver: it compiles a single-file fixture with `Compilation::load` and
//! a multi-file fixture with `Compilation::load_project`, and builds each
//! into a fresh temporary directory, never into the project's `build/`.

mod compare;
mod discovery;
mod expectations;
mod fixture;
mod observed;

use std::fmt;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use libtest_mimic::{Arguments, Trial};

pub use compare::{Mismatch, ObservedDiagnostic, ObservedLocation, compare, observed_diagnostics};
pub use discovery::{DiscoveredFixture, DiscoveryError, discover};
pub use expectations::{
    CompileOutcome, ExpectationError, Expectations, ExpectedDiagnostic, ExpectedEnd, RunExpectation,
};
pub use fixture::{Fixture, FixtureError};
pub use observed::{ObservedInterpretation, ObservedOutcome, ObservedRun, Termination};

/// Discovers the fixtures below `root` and creates one trial per fixture
/// that checks it with `outcome`.
///
/// # Errors
///
/// Returns a [`DiscoveryError`] if `root` cannot be walked; see
/// [`discover`].
pub fn trials<F, E>(root: &Path, outcome: F) -> Result<Vec<Trial>, DiscoveryError>
where
    F: Fn(&Fixture) -> Result<ObservedOutcome, E> + Send + Sync + 'static,
    E: fmt::Display,
{
    let outcome = Arc::new(outcome);
    Ok(discover(root)?
        .into_iter()
        .map(|fixture| {
            let outcome = Arc::clone(&outcome);
            Trial::test(fixture.name().to_owned(), move || {
                fixture.run(|fixture| outcome(fixture)).map_err(Into::into)
            })
        })
        .collect())
}

/// Runs all fixtures below `root` with `outcome`, using the command-line
/// arguments of the test process, and returns the process exit code.
///
/// This is the whole body of a fixture test target's `main` function; see
/// the [crate documentation](crate#plugging-in-an-outcome-function).
pub fn run<F, E>(root: &Path, outcome: F) -> ExitCode
where
    F: Fn(&Fixture) -> Result<ObservedOutcome, E> + Send + Sync + 'static,
    E: fmt::Display,
{
    match trials(root, outcome) {
        Ok(trials) => libtest_mimic::run(&Arguments::from_args(), trials).exit_code(),
        Err(error) => {
            // Nothing sensible remains to be done if standard error is closed.
            let _ = writeln!(io::stderr(), "error: {error}");
            ExitCode::FAILURE
        }
    }
}
