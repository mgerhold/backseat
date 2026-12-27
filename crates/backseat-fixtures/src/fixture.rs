//! Loading and checking a single fixture.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::discovery::{PROJECT_FILE_NAME, is_kebab_case_name};
use crate::{
    DiscoveredFixture, ExpectationError, Expectations, Mismatch, ObservedDiagnostic,
    ObservedOutcome, compare, observed_diagnostics,
};

/// A loaded fixture: its source text, or its directory, and validated
/// expectations.
///
/// The outcome function receives it and compiles the `.bs` file of a
/// single-file fixture ([`source`](Self::source)) or the project in the
/// directory of a multi-file fixture ([`is_project`](Self::is_project),
/// [`source_path`](Self::source_path)); it runs the program if and only if
/// [`expectations().run()`](Expectations::run) is `Some`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fixture {
    /// The test name, see [`DiscoveredFixture::name`].
    name: String,
    /// Path of the `.bs` file or of the fixture directory.
    source_path: PathBuf,
    /// Path of the `.toml` file.
    expectations_path: PathBuf,
    /// Contents of the `.bs` file, or `None` for a multi-file fixture.
    source: Option<String>,
    /// Parsed contents of the `.toml` file.
    expectations: Expectations,
}

impl Fixture {
    /// The test name, e.g. `codegen/answer`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Path of the fixture's `.bs` file, or of the fixture directory of a
    /// multi-file fixture, which contains `project.bs`.
    #[must_use]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    /// Path of the fixture's `.toml` file.
    #[must_use]
    pub fn expectations_path(&self) -> &Path {
        &self.expectations_path
    }

    /// Whether this is a multi-file fixture, a project in the directory
    /// [`source_path`](Self::source_path).
    #[must_use]
    pub const fn is_project(&self) -> bool {
        self.source.is_none()
    }

    /// The Backseat source text of a single-file fixture, or `None` for a
    /// multi-file fixture, whose files the outcome function loads from its
    /// directory.
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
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
    /// A fixture with a `.toml` file and a directory of its stem is a
    /// multi-file fixture; one with a `.toml` file and a `.bs` file is a
    /// single-file fixture.
    ///
    /// # Errors
    ///
    /// Returns a [`FixtureError`] naming the offending file if the name is
    /// not lowercase kebab-case, the `.toml` file is missing, it has neither
    /// a `.bs` file nor a directory, it has both, the directory has no
    /// `project.bs`, a file cannot be read, or the expectations are invalid
    /// (including the `file` keys of decision 0025 §16).
    pub fn load(&self) -> Result<Fixture, FixtureError> {
        let source_exists = self.source_path().is_file();
        let directory_exists = self.directory_path().is_dir();
        let expectations_exist = self.expectations_path().is_file();
        let present = if source_exists {
            self.source_path()
        } else if directory_exists {
            self.directory_path()
        } else {
            self.expectations_path()
        };
        if !is_kebab_case_name(self.name()) {
            return Err(FixtureError::InvalidName {
                name: self.name().to_owned(),
                path: present.to_path_buf(),
            });
        }
        if !expectations_exist {
            return Err(FixtureError::MissingFile {
                present: present.to_path_buf(),
                missing: self.expectations_path().to_path_buf(),
            });
        }
        if source_exists && directory_exists {
            return Err(FixtureError::Ambiguous {
                source_path: self.source_path().to_path_buf(),
                directory: self.directory_path().to_path_buf(),
            });
        }
        if !source_exists && !directory_exists {
            return Err(FixtureError::MissingSource {
                expectations_path: self.expectations_path().to_path_buf(),
                source_path: self.source_path().to_path_buf(),
                directory: self.directory_path().to_path_buf(),
            });
        }
        if directory_exists && !self.directory_path().join(PROJECT_FILE_NAME).is_file() {
            return Err(FixtureError::MissingProjectFile {
                directory: self.directory_path().to_path_buf(),
            });
        }
        let expectations_text = read(self.expectations_path())?;
        let expectations_error = |source| FixtureError::Expectations {
            path: self.expectations_path().to_path_buf(),
            source,
        };
        let expectations = Expectations::parse(&expectations_text).map_err(expectations_error)?;
        expectations
            .check_files(directory_exists.then(|| self.directory_path()))
            .map_err(expectations_error)?;
        let (source_path, source) = if directory_exists {
            (self.directory_path().to_path_buf(), None)
        } else {
            (
                self.source_path().to_path_buf(),
                Some(read(self.source_path())?),
            )
        };
        Ok(Fixture {
            name: self.name().to_owned(),
            source_path,
            expectations_path: self.expectations_path().to_path_buf(),
            source,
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
    /// A `.bs` file or a fixture directory has no `.toml` file.
    #[error("`{}` has no matching `{}`", .present.display(), .missing.display())]
    MissingFile {
        /// The existing `.bs` file or fixture directory.
        present: PathBuf,
        /// The expected path of the missing `.toml` file.
        missing: PathBuf,
    },
    /// A `.toml` file has neither a `.bs` file nor a fixture directory of
    /// its stem.
    #[error(
        "`{}` has no matching `{}` or fixture directory `{}`",
        .expectations_path.display(),
        .source_path.display(),
        .directory.display()
    )]
    MissingSource {
        /// The `.toml` file.
        expectations_path: PathBuf,
        /// The expected path of the `.bs` file.
        source_path: PathBuf,
        /// The expected path of the fixture directory.
        directory: PathBuf,
    },
    /// A `.toml` file has both a `.bs` file and a fixture directory of its
    /// stem, so it is unclear which of them it describes.
    #[error(
        "both `{}` and the fixture directory `{}` match one `.toml` file; keep only one",
        .source_path.display(),
        .directory.display()
    )]
    Ambiguous {
        /// The `.bs` file.
        source_path: PathBuf,
        /// The fixture directory.
        directory: PathBuf,
    },
    /// The directory of a multi-file fixture has no `project.bs`.
    #[error("the fixture directory `{}` has no `project.bs`", .directory.display())]
    MissingProjectFile {
        /// The fixture directory.
        directory: PathBuf,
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
        /// The `.bs` file or the fixture directory.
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
        /// The `.bs` file or the fixture directory.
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
