//! Loading and checking a single fixture.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::discovery::is_kebab_case_name;
use crate::{
    DiscoveredFixture, ExpectationError, Expectations, Mismatch, ObservedDiagnostic,
    ObservedOutcome, compare, observed_diagnostics,
};

/// A loaded fixture: its source text and validated expectations.
///
/// The outcome function receives it and compiles [`source`](Self::source);
/// it runs the program if and only if
/// [`expectations().run()`](Expectations::run) is `Some`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fixture {
    /// The test name, see [`DiscoveredFixture::name`].
    name: String,
    /// Path of the `.bs` file.
    source_path: PathBuf,
    /// Path of the `.toml` file.
    expectations_path: PathBuf,
    /// Contents of the `.bs` file.
    source: String,
    /// Parsed contents of the `.toml` file.
    expectations: Expectations,
}

impl Fixture {
    /// The test name, e.g. `codegen/answer`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Path of the fixture's `.bs` file.
    #[must_use]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    /// Path of the fixture's `.toml` file.
    #[must_use]
    pub fn expectations_path(&self) -> &Path {
        &self.expectations_path
    }

    /// The Backseat source text.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The fixture's expectations.
    #[must_use]
    pub const fn expectations(&self) -> &Expectations {
        &self.expectations
    }

    /// Compares an observed outcome against the expectations.
    ///
    /// # Errors
    ///
    /// Returns [`FixtureError::Mismatches`] with all mismatches if the
    /// observed outcome does not satisfy the expectations.
    pub fn check(&self, observed: &ObservedOutcome) -> Result<(), FixtureError> {
        let mismatches = compare(&self.expectations, observed);
        if mismatches.is_empty() {
            Ok(())
        } else {
            Err(FixtureError::Mismatches {
                source_path: self.source_path.clone(),
                mismatches,
                observed_diagnostics: observed_diagnostics(observed),
            })
        }
    }
}

impl DiscoveredFixture {
    /// Reads and validates the fixture's files.
    ///
    /// # Errors
    ///
    /// Returns a [`FixtureError`] naming the offending file if the name is
    /// not lowercase kebab-case, one of the two files is missing or cannot
    /// be read, or the expectations are invalid.
    pub fn load(&self) -> Result<Fixture, FixtureError> {
        let source_exists = self.source_path().is_file();
        let expectations_exist = self.expectations_path().is_file();
        if !is_kebab_case_name(self.name()) {
            return Err(FixtureError::InvalidName {
                name: self.name().to_owned(),
                path: if source_exists {
                    self.source_path().to_path_buf()
                } else {
                    self.expectations_path().to_path_buf()
                },
            });
        }
        if !expectations_exist {
            return Err(FixtureError::MissingFile {
                present: self.source_path().to_path_buf(),
                missing: self.expectations_path().to_path_buf(),
            });
        }
        if !source_exists {
            return Err(FixtureError::MissingFile {
                present: self.expectations_path().to_path_buf(),
                missing: self.source_path().to_path_buf(),
            });
        }
        let expectations_text = read(self.expectations_path())?;
        let expectations = Expectations::parse(&expectations_text).map_err(|source| {
            FixtureError::Expectations {
                path: self.expectations_path().to_path_buf(),
                source,
            }
        })?;
        Ok(Fixture {
            name: self.name().to_owned(),
            source_path: self.source_path().to_path_buf(),
            expectations_path: self.expectations_path().to_path_buf(),
            source: read(self.source_path())?,
            expectations,
        })
    }

    /// Loads the fixture, obtains its observed outcome from `outcome` and
    /// checks it against the expectations.
    ///
    /// This is what each trial created by [`trials`](crate::trials) runs.
    ///
    /// # Errors
    ///
    /// Returns the [`FixtureError`] of [`load`](Self::load), a
    /// [`FixtureError::Outcome`] if `outcome` fails, or
    /// [`FixtureError::Mismatches`] if the observed outcome does not satisfy
    /// the expectations.
    pub fn run<F, E>(&self, outcome: F) -> Result<(), FixtureError>
    where
        F: FnOnce(&Fixture) -> Result<ObservedOutcome, E>,
        E: fmt::Display,
    {
        let fixture = self.load()?;
        let observed = outcome(&fixture).map_err(|error| FixtureError::Outcome {
            source_path: fixture.source_path.clone(),
            message: error.to_string(),
        })?;
        fixture.check(&observed)
    }
}

/// Reads a fixture file as UTF-8 text.
fn read(path: &Path) -> Result<String, FixtureError> {
    fs::read_to_string(path).map_err(|source| FixtureError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Why a fixture failed. Every variant names the fixture file concerned.
#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    /// The fixture's relative path is not lowercase kebab-case.
    #[error("fixture name `{name}` of `{}` is not lowercase kebab-case", .path.display())]
    InvalidName {
        /// The fixture's test name.
        name: String,
        /// One of the fixture's files.
        path: PathBuf,
    },
    /// Only one of the `.bs` and `.toml` files exists.
    #[error("`{}` has no matching `{}`", .present.display(), .missing.display())]
    MissingFile {
        /// The existing file.
        present: PathBuf,
        /// The expected path of the missing file.
        missing: PathBuf,
    },
    /// A fixture file cannot be read (or is not valid UTF-8).
    #[error("cannot read `{}`: {source}", .path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The expectation file is malformed or contradictory.
    #[error("invalid expectations in `{}`: {source}", .path.display())]
    Expectations {
        /// The `.toml` file.
        path: PathBuf,
        /// What is wrong with it.
        source: ExpectationError,
    },
    /// The outcome function returned an error, e.g. because the compiler
    /// crashed or a tool was missing.
    #[error("outcome function failed for `{}`: {message}", .source_path.display())]
    Outcome {
        /// The `.bs` file.
        source_path: PathBuf,
        /// The error reported by the outcome function.
        message: String,
    },
    /// The observed outcome does not satisfy the expectations.
    #[error(
        "fixture `{}` failed with {} mismatch(es):{}",
        .source_path.display(),
        .mismatches.len(),
        format_mismatches(.mismatches, .observed_diagnostics)
    )]
    Mismatches {
        /// The `.bs` file.
        source_path: PathBuf,
        /// Every mismatch, see [`compare`](crate::compare()).
        mismatches: Vec<Mismatch>,
        /// All observed top-level diagnostics in emission order, for
        /// context.
        observed_diagnostics: Vec<ObservedDiagnostic>,
    },
}

/// Formats the mismatch list of [`FixtureError::Mismatches`], followed by
/// all observed diagnostics if a diagnostic mismatched.
fn format_mismatches(mismatches: &[Mismatch], observed: &[ObservedDiagnostic]) -> String {
    let mut text = String::new();
    for mismatch in mismatches {
        let _ = write!(text, "\n  - {mismatch}");
    }
    let diagnostic_mismatch = mismatches.iter().any(|mismatch| {
        matches!(
            mismatch,
            Mismatch::MissingDiagnostic(_) | Mismatch::UnexpectedDiagnostic(_)
        )
    });
    if diagnostic_mismatch {
        if observed.is_empty() {
            text.push_str("\n  observed diagnostics: none");
        } else {
            text.push_str("\n  observed diagnostics (in emission order):");
            for diagnostic in observed {
                let _ = write!(text, "\n    {diagnostic}");
            }
        }
    }
    text
}
