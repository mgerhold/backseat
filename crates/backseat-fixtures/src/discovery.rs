//! Deterministic discovery of fixtures below a root directory (decision
//! record 0002, §1 and §5, as amended by decision 0025 §16).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// File extension of a fixture's Backseat source.
pub(crate) const SOURCE_EXTENSION: &str = "bs";

/// File extension of a fixture's expectations.
pub(crate) const EXPECTATIONS_EXTENSION: &str = "toml";

/// The name of the project file that every multi-file fixture directory
/// contains (decision 0025 §1).
pub(crate) const PROJECT_FILE_NAME: &str = "project.bs";

/// A fixture found by [`discover`], identified by its test name.
///
/// Discovery only looks at names: a fixture is a stem with a `.bs` file, a
/// `.toml` file or a fixture directory. Whether the files that belong
/// together exist, the name is valid and the expectations parse is checked
/// when the fixture is loaded ([`DiscoveredFixture::load`]), so that each
/// problem fails exactly the affected fixture.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DiscoveredFixture {
    /// Path relative to the root without extension, with `/` separators.
    name: String,
    /// Path of the `.bs` file (which may not exist).
    source_path: PathBuf,
    /// Path of the fixture directory of a multi-file fixture (which may not
    /// exist).
    directory_path: PathBuf,
    /// Path of the `.toml` file (which may not exist).
    expectations_path: PathBuf,
}

impl DiscoveredFixture {
    /// The test name: the path relative to the fixture root without
    /// extension, using `/` separators (e.g. `codegen/answer` or
    /// `modules/import-cycle`).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Path of the fixture's `.bs` file, which exists for a single-file
    /// fixture.
    #[must_use]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    /// Path of the fixture directory, the same path without extension,
    /// which exists for a multi-file fixture.
    #[must_use]
    pub fn directory_path(&self) -> &Path {
        &self.directory_path
    }

    /// Path of the fixture's `.toml` file.
    #[must_use]
    pub fn expectations_path(&self) -> &Path {
        &self.expectations_path
    }
}

/// Error returned by [`discover`] when the fixture root cannot be walked.
#[derive(Debug, thiserror::Error)]
#[error("cannot discover fixtures in `{}`: {source}", .path.display())]
pub struct DiscoveryError {
    /// The directory or file that could not be accessed.
    path: PathBuf,
    /// The underlying I/O error.
    source: io::Error,
}

impl DiscoveryError {
    /// The directory or file that could not be accessed.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Finds all fixtures below `root`, recursively, in sorted order.
///
/// Every file with the extension `.bs` or `.toml` belongs to the fixture
/// named by its path relative to `root` without extension; files with other
/// extensions (e.g. a `README.md`) are ignored. A directory with a sibling
/// `.toml` file of the same stem is a multi-file fixture and is not walked
/// further, and so is a directory that contains `project.bs` (which then
/// lacks its `.toml` file, an error of the fixture); every other directory
/// is a category or subdirectory and is walked. The result is sorted by the
/// relative path, compared component by component, so it does not depend on
/// the order in which the file system lists directory entries. The paths of
/// the result start with the canonical form of `root`.
///
/// # Errors
///
/// Returns a [`DiscoveryError`] if `root` or a directory below it cannot be
/// read.
pub fn discover(root: &Path) -> Result<Vec<DiscoveredFixture>, DiscoveryError> {
    let root = fs::canonicalize(root).map_err(|source| DiscoveryError {
        path: root.to_path_buf(),
        source,
    })?;
    let mut fixtures = BTreeMap::new();
    walk(&root, &mut Vec::new(), &mut fixtures)?;
    Ok(fixtures
        .into_iter()
        .map(|(components, directory)| {
            let stem = components.last().map_or("", String::as_str);
            DiscoveredFixture {
                name: components.join("/"),
                source_path: directory.join(format!("{stem}.{SOURCE_EXTENSION}")),
                directory_path: directory.join(stem),
                expectations_path: directory.join(format!("{stem}.{EXPECTATIONS_EXTENSION}")),
            }
        })
        .collect())
}

/// Adds the fixtures in `directory` and its subdirectories to `fixtures`,
/// keyed by their relative path components and mapped to their directory.
///
/// `prefix` holds the components of `directory` relative to the root.
fn walk(
    directory: &Path,
    prefix: &mut Vec<String>,
    fixtures: &mut BTreeMap<Vec<String>, PathBuf>,
) -> Result<(), DiscoveryError> {
    let error = |source| DiscoveryError {
        path: directory.to_path_buf(),
        source,
    };
    let mut subdirectories = Vec::new();
    let mut expectation_stems = BTreeSet::new();
    for entry in fs::read_dir(directory).map_err(error)? {
        let path = entry.map_err(error)?.path();
        let metadata = fs::metadata(&path).map_err(|source| DiscoveryError {
            path: path.clone(),
            source,
        })?;
        if metadata.is_dir() {
            subdirectories.push(path);
        } else if is_fixture_file(&path)
            && let Some(stem) = path.file_stem()
        {
            let stem = stem.to_string_lossy().into_owned();
            if path
                .extension()
                .is_some_and(|extension| extension == EXPECTATIONS_EXTENSION)
            {
                expectation_stems.insert(stem.clone());
            }
            let mut components = prefix.clone();
            components.push(stem);
            fixtures.insert(components, directory.to_path_buf());
        }
    }
    for subdirectory in subdirectories {
        let name = file_name(&subdirectory);
        if expectation_stems.contains(&name) || subdirectory.join(PROJECT_FILE_NAME).is_file() {
            let mut components = prefix.clone();
            components.push(name);
            fixtures.insert(components, directory.to_path_buf());
        } else {
            prefix.push(name);
            walk(&subdirectory, prefix, fixtures)?;
            prefix.pop();
        }
    }
    Ok(())
}

/// Returns `true` if `path` has the source or expectations extension.
fn is_fixture_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension == SOURCE_EXTENSION || extension == EXPECTATIONS_EXTENSION
    })
}

/// The last component of `path` as a (lossily converted) string.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Returns `true` if every `/`-separated component of `name` is lowercase
/// kebab-case: ASCII lowercase letters and digits, in words separated by
/// single hyphens.
pub(crate) fn is_kebab_case_name(name: &str) -> bool {
    name.split('/').all(|component| {
        component.split('-').all(|word| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_case_names() {
        for name in ["answer", "codegen/answer", "unresolved-call", "a1/b-2/c3"] {
            assert!(is_kebab_case_name(name), "{name}");
        }
        for name in [
            "",
            "Answer",
            "snake_case",
            "-leading",
            "trailing-",
            "double--hyphen",
            "codegen//answer",
            "space here",
            "ümlaut",
        ] {
            assert!(!is_kebab_case_name(name), "{name}");
        }
    }
}
