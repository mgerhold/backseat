//! Comparison of an observed outcome against a fixture's expectations
//! (decision record 0002, §4).

use std::fmt;

use backseat_base::{LineCol, SourceMap};
use backseat_diagnostics::{Diagnostic, Severity};

use crate::{
    CompileOutcome, Expectations, ExpectedDiagnostic, ExpectedEnd, ObservedInterpretation,
    ObservedOutcome, Termination,
};

/// One difference between a fixture's expectations and the observed outcome.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Mismatch {
    /// The compiler reported a different outcome.
    #[error("compile outcome: expected {expected}, observed {observed}")]
    CompileOutcome {
        /// The expected outcome.
        expected: CompileOutcome,
        /// The observed outcome.
        observed: CompileOutcome,
    },
    /// The fixture has a `[run]` table, but the program was not run.
    #[error("run: expected the program to run, but no execution was observed")]
    MissingRun,
    /// The program was run although the fixture has no `[run]` table.
    #[error("run: the program was run, but the fixture has no `[run]` table")]
    UnexpectedRun,
    /// The program did not exit with the expected status (including
    /// timeouts and abnormal terminations).
    #[error("exit status: expected {expected}, observed {observed}")]
    ExitStatus {
        /// The expected exit status.
        expected: i32,
        /// How the program actually terminated.
        observed: Termination,
    },
    /// The program was expected to end by the trap signal of its target (`trap = true`), but
    /// it exited with a status, ended by another signal or timed out.
    #[error(
        "trap: expected the program to end by the trap signal of its target, observed {observed}"
    )]
    Trap {
        /// How the program actually terminated.
        observed: Termination,
    },
    /// The fixture has a `[run]` table, but `main` was not interpreted.
    #[error(
        "interpretation: expected `main` to be interpreted, but no interpretation was observed"
    )]
    MissingInterpretation,
    /// `main` was interpreted although the fixture has no `[run]` table.
    #[error("interpretation: `main` was interpreted, but the fixture has no `[run]` table")]
    UnexpectedInterpretation,
    /// The interpreted `main` disagrees with the expected exit status: the low 8 bits of its
    /// result differ, or it returned no result (differential execution).
    #[error(
        "interpretation: expected exit status {expected}, interpreted `main` {interpreted}, \
         native run: {}",
        native_status(.native.as_ref())
    )]
    Interpretation {
        /// The expected exit status.
        expected: i32,
        /// How the interpretation of `main` ended.
        interpreted: ObservedInterpretation,
        /// How the native program terminated, or `None` if it was not run.
        native: Option<Termination>,
    },
    /// The program was expected to trap, but the interpreted `main` did not fail with a program
    /// error: it returned a value, was not performed or failed with an internal error
    /// (differential execution, decision 0033-core-library-and-prelude, §7).
    #[error(
        "interpretation: expected `main` to fail with a program error, interpreted `main` \
         {interpreted}, native run: {}",
        native_status(.native.as_ref())
    )]
    InterpretationWithoutProgramError {
        /// How the interpretation of `main` ended.
        interpreted: ObservedInterpretation,
        /// How the native program terminated, or `None` if it was not run.
        native: Option<Termination>,
    },
    /// The interpreted `main` failed with a program error of another code than `program-error`.
    #[error(
        "program error: expected {expected}, interpreted `main` failed with {}",
        .observed.as_deref().unwrap_or("an error without a known code")
    )]
    ProgramError {
        /// The expected code.
        expected: String,
        /// The code of the observed program error, if known.
        observed: Option<String>,
    },
    /// The program wrote different standard output.
    #[error("stdout: expected {expected:?}, observed {observed:?}")]
    Stdout {
        /// The expected standard output.
        expected: String,
        /// The observed standard output.
        observed: String,
    },
    /// No observed diagnostic is left that matches an expected diagnostic.
    #[error("missing diagnostic: expected {0}")]
    MissingDiagnostic(ExpectedDiagnostic),
    /// An observed diagnostic matches no remaining expected diagnostic.
    #[error("unexpected diagnostic: {0}")]
    UnexpectedDiagnostic(ObservedDiagnostic),
}

/// Where an observed diagnostic's primary label starts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObservedLocation {
    /// A position in the source file of a single-file fixture.
    Position(LineCol),
    /// A position in a file of a multi-file fixture.
    InFile {
        /// The file's path relative to the fixture directory, with `/`
        /// separators.
        file: String,
        /// The position in the file.
        position: LineCol,
    },
    /// The diagnostic has no primary label.
    NoPrimaryLabel,
    /// The primary label is in a file that is not one of the fixture's; the
    /// string is the file's display name.
    OtherFile(String),
    /// The primary label's span cannot be resolved; the string describes
    /// the problem.
    Invalid(String),
}

impl ObservedLocation {
    /// Determines the location of `diagnostic`'s primary label start.
    fn of(diagnostic: &Diagnostic, observed: &ObservedOutcome) -> Self {
        let Some(label) = diagnostic.primary_label() else {
            return Self::NoPrimaryLabel;
        };
        let span = label.span();
        let sources: &SourceMap = observed.sources();
        let relative = observed.relative_path(span.file());
        if observed.file() != Some(span.file()) && relative.is_none() {
            return Self::OtherFile(sources.get(span.file()).map_or_else(
                || String::from("<unknown file>"),
                |file| file.name().to_owned(),
            ));
        }
        match sources.line_col_range(span) {
            Ok(range) => relative.map_or_else(
                || Self::Position(range.start()),
                |file| Self::InFile {
                    file: file.to_owned(),
                    position: range.start(),
                },
            ),
            Err(error) => Self::Invalid(error.to_string()),
        }
    }

    /// Returns `true` if this is the given one-based position in `file` of a
    /// multi-file fixture, or with `file` of `None` in the source file of a
    /// single-file fixture.
    fn is_at(&self, file: Option<&str>, line: u32, column: u32) -> bool {
        let at = |position: &LineCol| {
            u64::from(position.line()) + 1 == u64::from(line)
                && u64::from(position.column()) + 1 == u64::from(column)
        };
        match self {
            Self::Position(position) => file.is_none() && at(position),
            Self::InFile {
                file: observed,
                position,
            } => file == Some(observed.as_str()) && at(position),
            Self::NoPrimaryLabel | Self::OtherFile(_) | Self::Invalid(_) => false,
        }
    }
}

impl fmt::Display for ObservedLocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Position(position) => write!(formatter, "at {position}"),
            Self::InFile { file, position } => write!(formatter, "at {file}:{position}"),
            Self::NoPrimaryLabel => formatter.write_str("without primary label"),
            Self::OtherFile(name) => write!(formatter, "in other file `{name}`"),
            Self::Invalid(problem) => write!(formatter, "at an invalid location ({problem})"),
        }
    }
}

/// The parts of an observed diagnostic that fixtures compare.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedDiagnostic {
    /// The severity.
    severity: Severity,
    /// The diagnostic code, if any.
    code: Option<String>,
    /// The full message.
    message: String,
    /// Where the primary label starts.
    location: ObservedLocation,
}

impl ObservedDiagnostic {
    /// Extracts the compared parts of `diagnostic`, resolving its location
    /// with the source map of `observed`.
    fn new(diagnostic: &Diagnostic, observed: &ObservedOutcome) -> Self {
        Self {
            severity: diagnostic.severity(),
            code: diagnostic.code().map(|code| code.as_str().to_owned()),
            message: diagnostic.message().to_owned(),
            location: ObservedLocation::of(diagnostic, observed),
        }
    }

    /// The severity.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// The diagnostic code, if any.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The full message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Where the primary label starts.
    #[must_use]
    pub const fn location(&self) -> &ObservedLocation {
        &self.location
    }

    /// Returns `true` if this diagnostic satisfies `expected`.
    fn matches(&self, expected: &ExpectedDiagnostic) -> bool {
        self.severity == expected.severity()
            && expected
                .code()
                .is_none_or(|code| self.code.as_deref() == Some(code))
            && self.message.contains(expected.message())
            && self.location.is_at(
                expected.file(),
                expected.line().get(),
                expected.column().get(),
            )
    }
}

impl fmt::Display for ObservedDiagnostic {
    /// Formats the diagnostic as `severity[code] "message" at line:column`,
    /// with `file:` before the line in a multi-file fixture.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.severity.as_str())?;
        if let Some(code) = &self.code {
            write!(formatter, "[{code}]")?;
        }
        write!(formatter, " {:?} {}", self.message, self.location)
    }
}

/// Extracts the compared parts of all observed top-level diagnostics, in
/// emission order.
#[must_use]
pub fn observed_diagnostics(observed: &ObservedOutcome) -> Vec<ObservedDiagnostic> {
    observed
        .diagnostics()
        .iter()
        .map(|diagnostic| ObservedDiagnostic::new(diagnostic, observed))
        .collect()
}

/// Compares `observed` against `expectations` and returns every mismatch.
///
/// The result is empty if and only if the observed outcome satisfies the
/// expectations. Mismatches are ordered: compile outcome, execution, interpretation, missing
/// diagnostics (in expectation file order), unexpected diagnostics (in
/// emission order).
#[must_use]
pub fn compare(expectations: &Expectations, observed: &ObservedOutcome) -> Vec<Mismatch> {
    let mut mismatches = Vec::new();
    if expectations.compile() != observed.compile() {
        mismatches.push(Mismatch::CompileOutcome {
            expected: expectations.compile(),
            observed: observed.compile(),
        });
    }
    match (expectations.run(), observed.run()) {
        (Some(_), None) => mismatches.push(Mismatch::MissingRun),
        (None, Some(_)) => mismatches.push(Mismatch::UnexpectedRun),
        (None, None) => {}
        (Some(expected), Some(run)) => {
            match *expected.end() {
                ExpectedEnd::ExitStatus(status)
                    if run.termination() != &Termination::Exited(status) =>
                {
                    mismatches.push(Mismatch::ExitStatus {
                        expected: status,
                        observed: run.termination().clone(),
                    });
                }
                ExpectedEnd::Trap { .. } if run.termination() != &Termination::Trapped => {
                    mismatches.push(Mismatch::Trap {
                        observed: run.termination().clone(),
                    });
                }
                ExpectedEnd::ExitStatus(_) | ExpectedEnd::Trap { .. } => {}
            }
            if let Some(stdout) = expected.stdout()
                && stdout != run.stdout()
            {
                mismatches.push(Mismatch::Stdout {
                    expected: stdout.to_owned(),
                    observed: run.stdout().to_owned(),
                });
            }
        }
    }
    match (expectations.run(), observed.interpretation()) {
        (Some(_), None) => mismatches.push(Mismatch::MissingInterpretation),
        (None, Some(_)) => mismatches.push(Mismatch::UnexpectedInterpretation),
        // The interpretation stopped at an extern call: the comparison is not applicable.
        (None, None) | (Some(_), Some(ObservedInterpretation::NotApplicable)) => {}
        (Some(expected), Some(interpreted)) => {
            if let Some(mismatch) = compare_interpretation(expected.end(), interpreted, observed) {
                mismatches.push(mismatch);
            }
        }
    }
    compare_diagnostics(
        expectations.diagnostics(),
        observed_diagnostics(observed),
        &mut mismatches,
    );
    mismatches
}

/// The mismatch of the interpretation `interpreted` of `main` against the expected end `end` of
/// the run, if any: for an exit status, the low 8 bits of the result must equal it; for a trap,
/// the interpretation must have failed with a program error, with the code `program-error` if
/// it is given (decision 0033-core-library-and-prelude, §7).
fn compare_interpretation(
    end: &ExpectedEnd,
    interpreted: &ObservedInterpretation,
    observed: &ObservedOutcome,
) -> Option<Mismatch> {
    let native = || observed.run().map(|run| run.termination().clone());
    match (end, interpreted) {
        (ExpectedEnd::ExitStatus(status), _) if interpreted.exit_status() != Some(*status) => {
            Some(Mismatch::Interpretation {
                expected: *status,
                interpreted: interpreted.clone(),
                native: native(),
            })
        }
        (
            ExpectedEnd::Trap {
                program_error: Some(expected),
            },
            ObservedInterpretation::Failed { code, .. },
        ) if code.as_ref() != Some(expected) => Some(Mismatch::ProgramError {
            expected: expected.clone(),
            observed: code.clone(),
        }),
        (
            ExpectedEnd::Trap { .. },
            ObservedInterpretation::Returned(_)
            | ObservedInterpretation::NotPerformed
            | ObservedInterpretation::Internal(_),
        ) => Some(Mismatch::InterpretationWithoutProgramError {
            interpreted: interpreted.clone(),
            native: native(),
        }),
        (ExpectedEnd::ExitStatus(_), _)
        | (
            ExpectedEnd::Trap { .. },
            ObservedInterpretation::Failed { .. } | ObservedInterpretation::NotApplicable,
        ) => None,
    }
}

/// How the native program terminated, for the messages of [`Mismatch::Interpretation`] and
/// [`Mismatch::InterpretationWithoutProgramError`].
fn native_status(native: Option<&Termination>) -> String {
    native.map_or_else(|| String::from("not run"), ToString::to_string)
}

/// Matches expected against observed diagnostics one to one and records
/// every unmatched diagnostic on either side.
///
/// Because messages match by substring, one observed diagnostic can satisfy
/// several expectations. A maximum bipartite matching ensures that the
/// result does not depend on the order of either list.
fn compare_diagnostics(
    expected: &[ExpectedDiagnostic],
    observed: Vec<ObservedDiagnostic>,
    mismatches: &mut Vec<Mismatch>,
) {
    let candidates: Vec<Vec<usize>> = expected
        .iter()
        .map(|expectation| {
            observed
                .iter()
                .enumerate()
                .filter(|(_, diagnostic)| diagnostic.matches(expectation))
                .map(|(index, _)| index)
                .collect()
        })
        .collect();
    let owners = maximum_matching(&candidates, observed.len());
    for (index, expectation) in expected.iter().enumerate() {
        if !owners.contains(&Some(index)) {
            mismatches.push(Mismatch::MissingDiagnostic(expectation.clone()));
        }
    }
    for (owner, diagnostic) in owners.into_iter().zip(observed) {
        if owner.is_none() {
            mismatches.push(Mismatch::UnexpectedDiagnostic(diagnostic));
        }
    }
}

/// Computes a maximum matching between expectations and observed
/// diagnostics with augmenting paths (Kuhn's algorithm).
///
/// `candidates[e]` lists the observed diagnostics that satisfy expectation
/// `e`. The result maps every observed diagnostic to the expectation it is
/// matched with, if any.
fn maximum_matching(candidates: &[Vec<usize>], observed_count: usize) -> Vec<Option<usize>> {
    let mut owners = vec![None; observed_count];
    for expectation in 0..candidates.len() {
        let mut visited = vec![false; observed_count];
        augment(expectation, candidates, &mut owners, &mut visited);
    }
    owners
}

/// Tries to match `expectation`, reassigning already matched observed
/// diagnostics along an augmenting path. Returns `true` on success.
fn augment(
    expectation: usize,
    candidates: &[Vec<usize>],
    owners: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    let Some(observed_indices) = candidates.get(expectation) else {
        return false;
    };
    for &observed in observed_indices {
        let Some(seen) = visited.get_mut(observed) else {
            continue;
        };
        if *seen {
            continue;
        }
        *seen = true;
        let owner = owners.get(observed).copied().flatten();
        if owner.is_none_or(|other| augment(other, candidates, owners, visited))
            && let Some(slot) = owners.get_mut(observed)
        {
            *slot = Some(expectation);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_reassigns_along_augmenting_paths() {
        // Expectation 0 accepts observed 0 and 1, expectation 1 only
        // observed 0. A greedy assignment of 0 -> 0 would leave expectation 1
        // unmatched.
        let owners = maximum_matching(&[vec![0, 1], vec![0]], 2);
        assert_eq!(owners, [Some(1), Some(0)]);
    }

    #[test]
    fn matching_leaves_surplus_unmatched() {
        assert_eq!(maximum_matching(&[vec![0], vec![0]], 1), [Some(0)]);
        assert_eq!(maximum_matching(&[], 2), [None, None]);
        assert_eq!(maximum_matching(&[vec![]], 0), []);
    }
}
