//! Self-tests for the harness's failure paths: every mismatch kind fails its
//! fixture, malformed metadata is reported with the fixture path, and
//! discovery is deterministic.

#![cfg(test)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics, Severity};
use backseat_fixtures::{
    CompileOutcome, DiscoveredFixture, ExpectationError, Expectations, ExpectedEnd, Fixture,
    FixtureError, ObservedInterpretation, ObservedLocation, ObservedOutcome, ObservedRun,
    Termination, compare, discover, trials,
};

/// The self-test fixture directory `dir` (e.g. `failing`).
fn root(dir: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir)
}

/// The fixture `name` in the self-test fixture directory `dir`.
fn find(dir: &str, name: &str) -> DiscoveredFixture {
    discover(&root(dir))
        .unwrap()
        .into_iter()
        .find(|fixture| fixture.name() == name)
        .unwrap_or_else(|| panic!("no fixture `{name}` in `{dir}`"))
}

/// Runs the failing fixture `name` with the stub and returns its error.
fn failure(name: &str) -> FixtureError {
    let fixture = find("failing", name);
    match fixture.run(common::outcome) {
        Ok(()) => panic!("fixture `{name}` passed"),
        Err(error) => error,
    }
}

/// Runs the failing fixture `name` and returns its mismatches as text.
fn mismatches(name: &str) -> Vec<String> {
    match failure(name) {
        FixtureError::Mismatches {
            source_path,
            mismatches,
            ..
        } => {
            // A multi-file fixture is named by its directory.
            let fixture = find("failing", name);
            if fixture.directory_path().is_dir() {
                assert_eq!(source_path, fixture.directory_path());
            } else {
                assert_eq!(source_path, fixture.source_path());
            }
            mismatches.iter().map(ToString::to_string).collect()
        }
        error @ (FixtureError::InvalidName { .. }
        | FixtureError::MissingFile { .. }
        | FixtureError::MissingSource { .. }
        | FixtureError::Ambiguous { .. }
        | FixtureError::MissingProjectFile { .. }
        | FixtureError::Read { .. }
        | FixtureError::Expectations { .. }
        | FixtureError::Outcome { .. }) => {
            panic!("fixture `{name}` failed for another reason: {error}")
        }
    }
}

/// Failing fixtures and their exact mismatches.
const FAILING: &[(&str, &[&str])] = &[
    (
        "abnormal-termination",
        &["exit status: expected 0, observed abnormal termination (killed by signal 11)"],
    ),
    (
        "compile-outcome",
        &["compile outcome: expected success, observed failure"],
    ),
    (
        "duplicate-expectation",
        &[r#"missing diagnostic: expected error containing "missing" at 1:1"#],
    ),
    (
        "exit-status",
        &["exit status: expected 42, observed exit status 1"],
    ),
    (
        "exit-status-trap",
        &["exit status: expected 0, observed trap"],
    ),
    (
        "interpretation-and-exit-status",
        &[
            "exit status: expected 42, observed exit status 1",
            "interpretation: expected exit status 42, interpreted `main` returned 7 \
             (exit status 7), native run: exit status 1",
        ],
    ),
    (
        "interpretation-failed",
        &[
            "interpretation: expected exit status 42, interpreted `main` failed: \
           interpreting `main` exceeded its budget of 10 steps (in `g`, called from `main`), \
           native run: exit status 42",
        ],
    ),
    (
        "interpretation-not-applicable",
        &[
            "exit status: expected 42, observed exit status 1",
            r#"stdout: expected "Hi\n", observed "Ho\n""#,
        ],
    ),
    (
        "interpretation-not-performed",
        &[
            "interpretation: expected exit status 42, interpreted `main` was not performed, \
           native run: exit status 42",
        ],
    ),
    (
        "interpretation-value",
        &[
            "interpretation: expected exit status 42, interpreted `main` returned 300 \
           (exit status 44), native run: exit status 42",
        ],
    ),
    (
        "interpretation-without-run",
        &[
            "run: expected the program to run, but no execution was observed",
            "interpretation: expected exit status 42, interpreted `main` returned 300 \
             (exit status 44), native run: not run",
        ],
    ),
    (
        "message-case",
        &[
            r#"missing diagnostic: expected error containing "Cannot" at 1:1"#,
            r#"unexpected diagnostic: error "cannot find function `missing`" at 1:1"#,
        ],
    ),
    (
        "missing-code",
        &[
            r#"missing diagnostic: expected error[E0001] containing "mismatched" at 1:1"#,
            r#"unexpected diagnostic: error "mismatched return type" at 1:1"#,
        ],
    ),
    (
        "missing-diagnostic",
        &[r#"missing diagnostic: expected error containing "missing" at 1:1"#],
    ),
    (
        "missing-interpretation",
        &["interpretation: expected `main` to be interpreted, but no interpretation was observed"],
    ),
    (
        "missing-run",
        &["run: expected the program to run, but no execution was observed"],
    ),
    (
        "project-interpretation",
        &[
            "interpretation: expected exit status 3, interpreted `main` returned 7 \
           (exit status 7), native run: exit status 3",
        ],
    ),
    (
        "project-wrong-file",
        &[
            r#"missing diagnostic: expected error containing "missing" at src/main.bs:1:1"#,
            r#"unexpected diagnostic: error "cannot find `missing`" at src/a.bs:1:1"#,
        ],
    ),
    (
        "several-mismatches",
        &[
            "exit status: expected 42, observed exit status 1",
            r#"stdout: expected "hello\n", observed "goodbye\n""#,
            r#"missing diagnostic: expected warning containing "unused variable `x`" at 3:1"#,
            r#"unexpected diagnostic: warning "unused variable `y`" at 3:1"#,
        ],
    ),
    (
        "stdout",
        &[r#"stdout: expected "hello\n", observed "goodbye\n""#],
    ),
    ("timeout", &["exit status: expected 0, observed timeout"]),
    (
        "trap-exit-status",
        &[
            "trap: expected the program to end by the trap signal of its target, observed exit status 0",
        ],
    ),
    (
        "trap-interpretation-internal",
        &[
            "interpretation: expected `main` to fail with a program error, interpreted `main` \
             failed with an internal error: unknown block bb7, native run: trap",
        ],
    ),
    (
        "trap-interpretation-not-performed",
        &[
            "interpretation: expected `main` to fail with a program error, interpreted `main` \
             was not performed, native run: trap",
        ],
    ),
    (
        "trap-interpretation-returned",
        &[
            "interpretation: expected `main` to fail with a program error, interpreted `main` \
             returned 3 (exit status 3), native run: trap",
        ],
    ),
    (
        "trap-other-signal",
        &[
            "trap: expected the program to end by the trap signal of its target, observed \
             abnormal termination (killed by signal 11)",
        ],
    ),
    (
        "trap-program-error-code",
        &["program error: expected E0082, interpreted `main` failed with E0042"],
    ),
    (
        "trap-program-error-unknown",
        &[
            "program error: expected E0082, interpreted `main` failed with an error without a \
             known code",
        ],
    ),
    (
        "trap-timeout",
        &["trap: expected the program to end by the trap signal of its target, observed timeout"],
    ),
    (
        "unexpected-diagnostic",
        &[r#"unexpected diagnostic: warning "unused variable `x`" at 2:1"#],
    ),
    (
        "unexpected-interpretation",
        &["interpretation: `main` was interpreted, but the fixture has no `[run]` table"],
    ),
    (
        "unexpected-run",
        &["run: the program was run, but the fixture has no `[run]` table"],
    ),
    (
        "wrong-code",
        &[
            r#"missing diagnostic: expected error[E0001] containing "mismatched" at 1:1"#,
            r#"unexpected diagnostic: error[E0002] "mismatched return type" at 1:1"#,
        ],
    ),
    (
        "wrong-column",
        &[
            r#"missing diagnostic: expected error containing "missing" at 1:4"#,
            r#"unexpected diagnostic: error "cannot find function `missing`" at 1:5"#,
        ],
    ),
    (
        "wrong-line",
        &[
            r#"missing diagnostic: expected error containing "missing" at 1:1"#,
            r#"unexpected diagnostic: error "cannot find function `missing`" at 2:1"#,
        ],
    ),
    (
        "wrong-severity",
        &[
            r#"missing diagnostic: expected warning containing "unused" at 1:1"#,
            r#"unexpected diagnostic: note "unused variable `x`" at 1:1"#,
        ],
    ),
];

#[test]
fn every_mismatch_kind_fails_its_fixture() {
    for (name, expected) in FAILING {
        assert_eq!(mismatches(name), *expected, "fixture `{name}`");
    }
}

#[test]
fn no_failing_fixture_passes() {
    let mut names = Vec::new();
    for fixture in discover(&root("failing")).unwrap() {
        assert!(
            fixture.run(common::outcome).is_err(),
            "fixture `{}` passed",
            fixture.name()
        );
        names.push(fixture.name().to_owned());
    }
    // Every failing fixture has exact expectations above, except the one
    // whose outcome function fails.
    let mut covered: Vec<&str> = FAILING.iter().map(|(name, _)| *name).collect();
    covered.push("outcome-error");
    covered.sort_unstable();
    assert_eq!(names, covered);
}

#[test]
fn all_mismatches_are_reported_together_with_the_fixture_path() {
    let fixture = find("failing", "several-mismatches");
    let message = failure("several-mismatches").to_string();
    let expected = format!(
        r#"fixture `{}` failed with 4 mismatch(es):
  - exit status: expected 42, observed exit status 1
  - stdout: expected "hello\n", observed "goodbye\n"
  - missing diagnostic: expected warning containing "unused variable `x`" at 3:1
  - unexpected diagnostic: warning "unused variable `y`" at 3:1
  observed diagnostics (in emission order):
    warning "unused variable `y`" at 3:1"#,
        fixture.source_path().display()
    );
    assert_eq!(message, expected);
}

#[test]
fn interpretation_mismatch_names_both_values() {
    let fixture = find("failing", "interpretation-value");
    let message = failure("interpretation-value").to_string();
    let expected = format!(
        "fixture `{}` failed with 1 mismatch(es):
  - interpretation: expected exit status 42, interpreted `main` returned 300 (exit status 44), \
native run: exit status 42",
        fixture.source_path().display()
    );
    assert_eq!(message, expected);
}

#[test]
fn interpretation_exposes_its_exit_status() {
    assert_eq!(ObservedInterpretation::Returned(42).exit_status(), Some(42));
    assert_eq!(
        ObservedInterpretation::Returned(298).exit_status(),
        Some(42)
    );
    assert_eq!(
        ObservedInterpretation::Returned(-1).exit_status(),
        Some(255)
    );
    assert_eq!(
        ObservedInterpretation::Returned(i32::MIN).exit_status(),
        Some(0)
    );
    assert_eq!(ObservedInterpretation::NotPerformed.exit_status(), None);
    assert_eq!(ObservedInterpretation::NotApplicable.exit_status(), None);
    assert_eq!(
        ObservedInterpretation::NotApplicable.to_string(),
        "stopped at a call of an extern function"
    );
    let failed = ObservedInterpretation::Failed {
        message: String::from("budget"),
        code: Some(String::from("E0042")),
    };
    assert_eq!(failed.exit_status(), None);
    assert_eq!(failed.to_string(), "failed with E0042: budget");
    let internal = ObservedInterpretation::Internal(String::from("broken"));
    assert_eq!(internal.exit_status(), None);
    assert_eq!(
        internal.to_string(),
        "failed with an internal error: broken"
    );
}

#[test]
fn report_says_when_no_diagnostic_was_observed() {
    let message = failure("missing-diagnostic").to_string();
    assert!(
        message.ends_with("\n  observed diagnostics: none"),
        "{message}"
    );
    let message = failure("exit-status").to_string();
    assert!(!message.contains("observed diagnostics"), "{message}");
}

#[test]
fn failing_outcome_function_fails_the_fixture() {
    let fixture = find("failing", "outcome-error");
    let error = failure("outcome-error");
    assert!(matches!(error, FixtureError::Outcome { .. }), "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "outcome function failed for `{}`: internal compiler error: unreachable state",
            fixture.source_path().display()
        )
    );
}

/// The file that the error of a malformed fixture names.
#[derive(Clone, Copy)]
enum Names {
    /// The `.bs` file.
    Source,
    /// The `.toml` file.
    Expectations,
    /// The fixture directory.
    Directory,
}

/// Malformed fixtures, the file their error names and a fragment of the
/// expected problem description.
const MALFORMED: &[(&str, Names, &str)] = &[
    ("Not_Kebab", Names::Source, "is not lowercase kebab-case"),
    (
        "ambiguous",
        Names::Directory,
        "match one `.toml` file; keep only one",
    ),
    (
        "empty-message",
        Names::Expectations,
        "entry 2 must not be empty",
    ),
    (
        "exit-status-and-trap",
        Names::Expectations,
        "`exit-status` and `trap` exclude each other in `[run]`",
    ),
    (
        "failure-without-error",
        Names::Expectations,
        "requires at least one `[[diagnostics]]` entry with `severity = \"error\"`",
    ),
    (
        "file-key-in-single-file",
        Names::Expectations,
        "entry 1 has a `file` key, which only multi-file fixtures allow",
    ),
    (
        "invalid-toml",
        Names::Expectations,
        "invalid expectations in",
    ),
    (
        "missing-compile",
        Names::Expectations,
        "missing field `compile`",
    ),
    (
        "missing-exit-status",
        Names::Expectations,
        "`[run]` requires either `exit-status` or `trap = true`",
    ),
    (
        "missing-expectations",
        Names::Source,
        "missing-expectations.toml",
    ),
    ("missing-source", Names::Expectations, "has no matching `"),
    (
        "program-error-with-exit-status",
        Names::Expectations,
        "`program-error` is only allowed with `trap = true`",
    ),
    (
        "program-error-without-trap",
        Names::Expectations,
        "`program-error` is only allowed with `trap = true`",
    ),
    (
        "project-absolute-file",
        Names::Expectations,
        r#"`file = "/src/main.bs"` of `[[diagnostics]]` entry 2 is absolute"#,
    ),
    (
        "project-dot-dot-file",
        Names::Expectations,
        r#"`file = "src/../project.bs"` of `[[diagnostics]]` entry 2 names no file of the fixture directory"#,
    ),
    (
        "project-missing-file-key",
        Names::Expectations,
        "entry 2 has no `file` key, which every diagnostic of a multi-file fixture needs",
    ),
    (
        "project-unknown-file",
        Names::Expectations,
        r#"`file = "src/b.bs"` of `[[diagnostics]]` entry 2 names no file of the fixture directory"#,
    ),
    (
        "project-without-expectations",
        Names::Directory,
        "project-without-expectations.toml",
    ),
    (
        "project-without-project-file",
        Names::Directory,
        "has no `project.bs`",
    ),
    (
        "run-with-failure",
        Names::Expectations,
        "`[run]` is only allowed with `outcome = \"success\"`",
    ),
    (
        "success-with-error",
        Names::Expectations,
        "`outcome = \"success\"` contradicts",
    ),
    (
        "trap-false",
        Names::Expectations,
        "`trap = false` is not allowed",
    ),
    (
        "unknown-diagnostic-key",
        Names::Expectations,
        "unknown field `span`",
    ),
    (
        "unknown-key",
        Names::Expectations,
        "unknown field `exit_status`",
    ),
    (
        "unknown-outcome",
        Names::Expectations,
        "unknown variant `crash`",
    ),
    (
        "unknown-severity",
        Names::Expectations,
        "unknown severity `fatal`, expected one of `error`, `warning`, `note`",
    ),
    ("unknown-table", Names::Expectations, "unknown field `runs`"),
    (
        "wrong-type",
        Names::Expectations,
        "invalid type: string \"42\", expected i32",
    ),
    ("zero-line", Names::Expectations, "expected a nonzero u32"),
    (
        "zero-timeout",
        Names::Expectations,
        "expected a nonzero u64",
    ),
];

#[test]
fn malformed_metadata_names_the_fixture_file() {
    let discovered = discover(&root("malformed")).unwrap();
    let names: Vec<&str> = discovered.iter().map(DiscoveredFixture::name).collect();
    let expected_names: Vec<&str> = MALFORMED.iter().map(|(name, _, _)| *name).collect();
    assert_eq!(names, expected_names);
    for (fixture, (name, names, problem)) in discovered.iter().zip(MALFORMED) {
        let error = fixture.load().expect_err(name);
        let message = error.to_string();
        let path = match names {
            Names::Source => fixture.source_path(),
            Names::Expectations => fixture.expectations_path(),
            Names::Directory => fixture.directory_path(),
        };
        assert!(
            message.contains(&format!("`{}`", path.display())),
            "`{name}`: {message}"
        );
        assert!(message.contains(problem), "`{name}`: {message}");
        // The trial reports the same error.
        assert_eq!(
            fixture.run(common::outcome).unwrap_err().to_string(),
            message
        );
    }
}

#[test]
fn expectation_errors_carry_their_cause() {
    let error = find("malformed", "zero-timeout").load().unwrap_err();
    let FixtureError::Expectations { path, source } = error else {
        panic!("unexpected error {error}");
    };
    assert!(path.ends_with("zero-timeout.toml"));
    assert!(matches!(source, ExpectationError::Syntax(_)));
    assert!(matches!(
        Expectations::parse("[compile]\noutcome = \"failure\"\n"),
        Err(ExpectationError::FailureWithoutError)
    ));
}

/// The sorted names of the fixtures in `tests/fixtures/ordering/`; `a/c/e`
/// is a multi-file fixture, the others are single files.
const ORDERING: [&str; 7] = ["a/c/d", "a/c/e", "a/c-d", "a/z", "a-b", "a1", "b"];

#[test]
fn discovery_is_sorted_component_by_component() {
    let root = root("ordering");
    let first = discover(&root).unwrap();
    let names: Vec<&str> = first.iter().map(DiscoveredFixture::name).collect();
    assert_eq!(names, ORDERING);
    assert_eq!(discover(&root).unwrap(), first);

    let canonical_root = fs::canonicalize(&root).unwrap();
    for fixture in &first {
        assert!(fixture.source_path().starts_with(&canonical_root));
        assert_eq!(fixture.source_path().extension().unwrap(), "bs");
        assert_eq!(fixture.expectations_path().extension().unwrap(), "toml");
        assert_eq!(
            fixture.source_path().with_extension(""),
            fixture.expectations_path().with_extension("")
        );
        fixture.run(common::outcome).unwrap();
    }

    let trial_names: Vec<String> = trials(&root, common::outcome)
        .unwrap()
        .iter()
        .map(|trial| trial.name().to_owned())
        .collect();
    assert_eq!(trial_names, ORDERING);
}

/// Creates a fresh, empty scratch directory for one test.
fn scratch_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn discovery_order_does_not_depend_on_creation_order() {
    let dir = scratch_dir("discovery-order");
    for name in ORDERING.iter().rev() {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path.with_extension("toml"),
            "[compile]\noutcome = \"success\"\n",
        )
        .unwrap();
        fs::write(path.with_extension("bs"), "").unwrap();
    }
    let names: Vec<String> = discover(&dir)
        .unwrap()
        .iter()
        .map(|fixture| fixture.name().to_owned())
        .collect();
    assert_eq!(names, ORDERING);
}

#[test]
fn unreadable_source_names_the_file() {
    let dir = scratch_dir("non-utf8");
    fs::write(dir.join("binary.bs"), [0xff, 0xfe]).unwrap();
    fs::write(
        dir.join("binary.toml"),
        "[compile]\noutcome = \"success\"\n",
    )
    .unwrap();
    let [fixture] = discover(&dir).unwrap().try_into().unwrap();
    let error = fixture.load().unwrap_err();
    assert!(matches!(error, FixtureError::Read { .. }), "{error}");
    assert!(
        error.to_string().starts_with(&format!(
            "cannot read `{}`: ",
            fixture.source_path().display()
        )),
        "{error}"
    );
}

#[test]
fn missing_root_is_a_discovery_error() {
    let missing = root("does-not-exist");
    let error = discover(&missing).unwrap_err();
    assert_eq!(error.path(), missing);
    assert!(
        error.to_string().starts_with(&format!(
            "cannot discover fixtures in `{}`: ",
            missing.display()
        )),
        "{error}"
    );
    assert!(trials(&missing, common::outcome).is_err());
}

#[test]
fn empty_root_has_no_fixtures() {
    let dir = scratch_dir("empty");
    assert_eq!(discover(&dir).unwrap(), []);
}

/// Loads the passing fixture `compile-only` (success, no diagnostics, no
/// run).
fn compile_only() -> Fixture {
    find("passing", "compile-only").load().unwrap()
}

/// Checks `compile_only` against an outcome with the single diagnostic
/// `diagnostic` and returns the location it was reported at.
fn location_of(diagnostic: Diagnostic, sources: SourceMap, file: backseat_base::FileId) -> String {
    let observed = ObservedOutcome::new(
        CompileOutcome::Success,
        sources,
        file,
        std::iter::once(diagnostic).collect(),
    );
    let mismatches = compare(compile_only().expectations(), &observed);
    let [mismatch] = mismatches.as_slice() else {
        panic!("expected one mismatch, got {mismatches:?}");
    };
    mismatch.to_string()
}

/// A span of `length` bytes at `start` in `file`.
fn span(file: backseat_base::FileId, start: u32, length: u32) -> Span {
    Span::new(
        file,
        TextRange::at(TextSize::new(start), TextSize::new(length)),
    )
}

#[test]
fn diagnostics_outside_the_fixture_file_never_match() {
    let fixture = compile_only();
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", fixture.source().unwrap()).unwrap();
    let other = sources.add("other.bs", "x\n").unwrap();

    assert_eq!(
        location_of(Diagnostic::warning("w"), sources.clone(), file),
        r#"unexpected diagnostic: warning "w" without primary label"#
    );
    assert_eq!(
        location_of(
            Diagnostic::warning("w").with_primary_span(span(other, 0, 1)),
            sources.clone(),
            file
        ),
        r#"unexpected diagnostic: warning "w" in other file `other.bs`"#
    );
    // `other` is not part of a source map that only holds the fixture.
    let mut fixture_only = SourceMap::new();
    assert_eq!(
        fixture_only
            .add("main.bs", fixture.source().unwrap())
            .unwrap(),
        file
    );
    assert_eq!(
        location_of(
            Diagnostic::warning("w").with_primary_span(span(other, 0, 1)),
            fixture_only,
            file
        ),
        r#"unexpected diagnostic: warning "w" in other file `<unknown file>`"#
    );
    let message = location_of(
        Diagnostic::warning("w").with_primary_span(span(file, 1000, 1)),
        sources,
        file,
    );
    assert!(
        message.starts_with(r#"unexpected diagnostic: warning "w" at an invalid location ("#),
        "{message}"
    );
}

#[test]
fn observed_location_exposes_the_position() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "ab\ncd\n").unwrap();
    let mut diagnostics = Diagnostics::new();
    diagnostics.push(
        Diagnostic::error("e")
            .with_code("E1")
            .with_primary_span(span(file, 4, 1)),
    );
    let observed = ObservedOutcome::new(CompileOutcome::Failure, sources, file, diagnostics);
    assert_eq!(observed.compile(), CompileOutcome::Failure);
    assert_eq!(observed.file(), Some(file));
    assert!(!observed.is_project());
    assert!(observed.run().is_none());
    assert_eq!(observed.sources().get(file).unwrap().name(), "main.bs");
    let [diagnostic] = backseat_fixtures::observed_diagnostics(&observed)
        .try_into()
        .unwrap();
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert_eq!(diagnostic.code(), Some("E1"));
    assert_eq!(diagnostic.message(), "e");
    let ObservedLocation::Position(position) = diagnostic.location() else {
        panic!("unexpected location {}", diagnostic.location());
    };
    assert_eq!((position.line(), position.column()), (1, 1));
    assert_eq!(diagnostic.to_string(), r#"error[E1] "e" at 2:2"#);
}

#[test]
fn expectations_expose_the_parsed_values() {
    let fixture = find("passing", "run/stdout").load().unwrap();
    assert_eq!(fixture.name(), "run/stdout");
    assert!(fixture.expectations_path().ends_with("run/stdout.toml"));
    assert_eq!(fixture.source(), Some("print hello\nprint world\n"));
    assert!(!fixture.is_project());
    let expectations = fixture.expectations();
    assert_eq!(expectations.compile(), CompileOutcome::Success);
    assert_eq!(expectations.compile().to_string(), "success");
    let run = expectations.run().unwrap();
    assert_eq!(run.exit_status(), Some(0));
    assert_eq!(run.end(), &ExpectedEnd::ExitStatus(0));
    assert_eq!(run.stdout(), Some("hello\nworld\n"));
    assert_eq!(run.timeout(), Duration::from_secs(1));
    assert_eq!(expectations.diagnostics(), []);

    let fixture = find("passing", "diagnostics/unordered").load().unwrap();
    let expectations = fixture.expectations();
    assert_eq!(expectations.compile().as_str(), "failure");
    assert_eq!(expectations.run(), None);
    let [warning, error] = expectations.diagnostics() else {
        panic!("expected two diagnostics");
    };
    assert_eq!(warning.severity(), Severity::Warning);
    assert_eq!(warning.code(), None);
    assert_eq!(warning.message(), "unused variable");
    assert_eq!((warning.line().get(), warning.column().get()), (3, 3));
    assert_eq!(error.code(), Some("E0001"));

    let defaults =
        Expectations::parse("[compile]\noutcome = \"success\"\n[run]\nexit-status = 3\n").unwrap();
    let run = defaults.run().unwrap();
    assert_eq!(run.timeout(), Duration::from_secs(10));
    assert_eq!(run.stdout(), None);
}

#[test]
fn trapping_runs_are_parsed_with_their_program_error() {
    let fixture = find("passing", "run/trap-program-error").load().unwrap();
    let run = fixture.expectations().run().unwrap();
    assert_eq!(
        run.end(),
        &ExpectedEnd::Trap {
            program_error: Some(String::from("E0082"))
        }
    );
    assert_eq!(run.exit_status(), None);
    assert_eq!(run.stdout(), None);
    assert_eq!(run.timeout(), Duration::from_secs(10));
    let parsed =
        Expectations::parse("[compile]\noutcome = \"success\"\n[run]\ntrap = true\n").unwrap();
    assert_eq!(
        parsed.run().unwrap().end(),
        &ExpectedEnd::Trap {
            program_error: None
        }
    );
    // Exactly one of `exit-status` and `trap = true`, and `program-error` only with
    // `trap = true` (decision 0033-core-library-and-prelude, §7).
    let run_table = |keys: &str| {
        Expectations::parse(&format!("[compile]\noutcome = \"success\"\n[run]\n{keys}"))
    };
    assert!(matches!(
        run_table("trap = true\nexit-status = 0\n"),
        Err(ExpectationError::ExitStatusAndTrap)
    ));
    assert!(matches!(
        run_table("trap = false\nexit-status = 0\n"),
        Err(ExpectationError::ExitStatusAndTrap)
    ));
    assert!(matches!(
        run_table("trap = false\n"),
        Err(ExpectationError::TrapFalse)
    ));
    assert!(matches!(
        run_table("trap = false\nprogram-error = \"E0082\"\n"),
        Err(ExpectationError::TrapFalse)
    ));
    assert!(matches!(
        run_table("stdout = \"\"\n"),
        Err(ExpectationError::MissingRunEnd)
    ));
    assert!(matches!(
        run_table("program-error = \"E0082\"\n"),
        Err(ExpectationError::ProgramErrorWithoutTrap)
    ));
    assert!(matches!(
        run_table("exit-status = 1\nprogram-error = \"E0082\"\n"),
        Err(ExpectationError::ProgramErrorWithoutTrap)
    ));
}

#[test]
fn a_trap_is_accepted_only_with_a_failed_interpretation() {
    let fixture = find("passing", "run/trap").load().unwrap();
    let observed = |termination: Termination, interpretation: ObservedInterpretation| {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", fixture.source().unwrap()).unwrap();
        ObservedOutcome::new(CompileOutcome::Success, sources, file, Diagnostics::new())
            .with_run(ObservedRun::new(termination, ""))
            .with_interpretation(interpretation)
    };
    let failed = || ObservedInterpretation::Failed {
        message: String::from("overflow"),
        code: None,
    };
    fixture
        .check(&observed(Termination::Trapped, failed()))
        .unwrap();
    for termination in [
        Termination::Exited(0),
        Termination::Exited(132),
        Termination::Abnormal(String::from("killed by signal 11")),
        Termination::TimedOut,
    ] {
        let error = fixture
            .check(&observed(termination.clone(), failed()))
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("observed {termination}")),
            "{error}"
        );
    }
    for interpretation in [
        ObservedInterpretation::Returned(0),
        ObservedInterpretation::NotPerformed,
        ObservedInterpretation::Internal(String::from("unknown block bb7")),
    ] {
        assert!(
            fixture
                .check(&observed(Termination::Trapped, interpretation.clone()))
                .is_err(),
            "{interpretation}"
        );
    }
    assert_eq!(Termination::Trapped.to_string(), "trap");
}

#[test]
fn observed_run_exposes_its_parts() {
    let run = ObservedRun::new(Termination::Exited(3), "out");
    assert_eq!(run.termination(), &Termination::Exited(3));
    assert_eq!(run.stdout(), "out");
    let fixture = find("passing", "run/exit-status").load().unwrap();
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", fixture.source().unwrap()).unwrap();
    let observed = ObservedOutcome::new(CompileOutcome::Success, sources, file, Diagnostics::new())
        .with_run(ObservedRun::new(Termination::Exited(42), "ignored"))
        .with_interpretation(ObservedInterpretation::Returned(42));
    // Without `stdout` in the expectations, standard output is not compared.
    fixture.check(&observed).unwrap();
}

#[test]
fn diagnostic_without_location_does_not_satisfy_an_expectation() {
    let fixture = find("passing", "diagnostics/warning-with-success")
        .load()
        .unwrap();
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", fixture.source().unwrap()).unwrap();
    let observed = ObservedOutcome::new(
        CompileOutcome::Success,
        sources,
        file,
        std::iter::once(Diagnostic::warning("unused variable `x`")).collect(),
    );
    let mismatches: Vec<String> = compare(fixture.expectations(), &observed)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        mismatches,
        [
            r#"missing diagnostic: expected warning containing "unused variable `x`" at 1:1"#,
            r#"unexpected diagnostic: warning "unused variable `x`" without primary label"#,
        ]
    );
}

#[cfg(unix)]
#[test]
fn unreadable_entry_is_a_discovery_error() {
    let dir = scratch_dir("dangling-symlink");
    let link = dir.join("dangling.bs");
    std::os::unix::fs::symlink(dir.join("does-not-exist"), &link).unwrap();
    let error = discover(&dir).unwrap_err();
    assert_eq!(
        error.path(),
        fs::canonicalize(&dir).unwrap().join("dangling.bs")
    );
}

/// Loads the passing multi-file fixture `projects/diagnostics`.
fn project_fixture() -> Fixture {
    find("passing", "projects/diagnostics").load().unwrap()
}

#[test]
fn multi_file_fixture_is_loaded_from_its_directory() {
    let discovered = find("passing", "projects/diagnostics");
    assert!(
        discovered
            .directory_path()
            .ends_with("projects/diagnostics")
    );
    assert!(
        discovered
            .source_path()
            .ends_with("projects/diagnostics.bs")
    );
    let fixture = discovered.load().unwrap();
    assert!(fixture.is_project());
    assert_eq!(fixture.source(), None);
    assert_eq!(fixture.source_path(), discovered.directory_path());
    let files: Vec<Option<&str>> = fixture
        .expectations()
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.file())
        .collect();
    assert_eq!(
        files,
        [Some("src/main.bs"), Some("src/a.bs"), Some("project.bs")]
    );
    assert_eq!(
        fixture.expectations().diagnostics()[1].to_string(),
        r#"error[E0006] containing "missing" at src/a.bs:2:5"#
    );
}

/// Checks the passing multi-file fixture `projects/diagnostics` against
/// a project outcome with the files `project.bs`, `src/main.bs` and
/// `src/a.bs`, the diagnostics it expects and the one that `diagnostic`
/// creates from the file IDs (the last one in no file of the fixture), and
/// returns the one mismatch.
fn project_mismatch(diagnostic: impl FnOnce(&[backseat_base::FileId]) -> Diagnostic) -> String {
    let fixture = project_fixture();
    let mut sources = SourceMap::new();
    let files: Vec<_> = ["project.bs", "src/main.bs", "src/a.bs"]
        .into_iter()
        .map(|name| {
            let file = sources
                .add(format!("demo/{name}"), "project diagnostics;\n0123456789\n")
                .unwrap();
            (file, name.to_owned())
        })
        .collect();
    let other = sources.add("elsewhere.bs", "x\n").unwrap();
    let mut ids: Vec<_> = files.iter().map(|(file, _)| *file).collect();
    ids.push(other);
    let mut diagnostics: Diagnostics = [
        Diagnostic::error("cannot find `missing`")
            .with_code("E0006")
            .with_primary_span(span(ids[1], 25, 1)),
        Diagnostic::error("cannot find `missing`")
            .with_code("E0006")
            .with_primary_span(span(ids[2], 25, 1)),
        Diagnostic::warning("in the project file").with_primary_span(span(ids[0], 29, 1)),
    ]
    .into_iter()
    .collect();
    diagnostics.push(diagnostic(&ids));
    let observed =
        ObservedOutcome::for_project(CompileOutcome::Failure, sources, files, diagnostics);
    assert!(observed.is_project());
    assert_eq!(observed.file(), None);
    assert_eq!(observed.relative_path(ids[2]), Some("src/a.bs"));
    assert_eq!(observed.relative_path(other), None);
    let mismatches = compare(fixture.expectations(), &observed);
    let [mismatch] = mismatches.as_slice() else {
        panic!("expected one mismatch, got {mismatches:?}");
    };
    mismatch.to_string()
}

#[test]
fn project_diagnostics_are_compared_by_file() {
    // The three expected diagnostics match; the fourth is unexpected.
    assert_eq!(
        project_mismatch(|ids| Diagnostic::warning("w").with_primary_span(span(ids[1], 24, 1))),
        r#"unexpected diagnostic: warning "w" at src/main.bs:2:4"#
    );
    assert_eq!(
        project_mismatch(|ids| Diagnostic::warning("w").with_primary_span(span(ids[3], 0, 1))),
        r#"unexpected diagnostic: warning "w" in other file `elsewhere.bs`"#
    );
}

#[test]
fn project_diagnostic_without_location_never_matches() {
    // Like `E0064`, which has no location: no expectation can pin it.
    assert_eq!(
        project_mismatch(
            |_| Diagnostic::error("the file name `A.bs` is not a valid module name")
                .with_code("E0064")
        ),
        "unexpected diagnostic: error[E0064] \"the file name `A.bs` is not a valid module name\" \
         without primary label"
    );
}

#[test]
fn file_key_errors_carry_their_cause() {
    let error = find("malformed", "project-unknown-file")
        .load()
        .unwrap_err();
    let FixtureError::Expectations { path, source } = error else {
        panic!("unexpected error {error}");
    };
    assert!(path.ends_with("project-unknown-file.toml"));
    assert!(
        matches!(&source, ExpectationError::UnknownFile { index: 1, file } if file == "src/b.bs"),
        "{source}"
    );
    let error = find("malformed", "project-without-project-file")
        .load()
        .unwrap_err();
    assert!(
        matches!(error, FixtureError::MissingProjectFile { .. }),
        "{error}"
    );
}
