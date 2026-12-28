//! The overlay of open documents (decision 0028-ide-semantic-services, §2): texts that take the
//! place of the files on disk when a project is loaded.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The texts of the documents that an editor has open, by the paths of their files on disk.
///
/// The loader ([`load_with`](crate::load_with)) reads a file from the overlay if it holds the
/// file's path, and from disk otherwise. A path below `src/` that does not exist on disk is a
/// module as if the file were there (a new file that is not saved yet), if its names are valid
/// module names. The paths are those at which the loader reads: below the
/// [location](crate::ProjectDirectory::location) of a located project directory, so usually
/// absolute. The command line passes no overlay.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Overlay {
    /// The text of each file, by its path.
    texts: BTreeMap<PathBuf, String>,
}

impl Overlay {
    /// An overlay without texts: every file is read from disk.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts `text` in the place of the file at `path`, replacing an earlier text for it.
    pub fn insert(&mut self, path: impl Into<PathBuf>, text: impl Into<String>) {
        self.texts.insert(path.into(), text.into());
    }

    /// The text that takes the place of the file at `path`, if any.
    #[must_use]
    pub fn get(&self, path: &Path) -> Option<&str> {
        self.texts.get(path).map(String::as_str)
    }

    /// Whether the overlay holds no text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    /// The paths of the overlay below `directory` that do not exist on disk, in sorted order.
    pub(crate) fn missing_below<'a>(
        &'a self,
        directory: &'a Path,
    ) -> impl Iterator<Item = &'a Path> + 'a {
        self.texts
            .keys()
            .map(PathBuf::as_path)
            .filter(move |path| path.starts_with(directory) && *path != directory)
            .filter(|path| std::fs::symlink_metadata(path).is_err())
    }
}

impl<P: Into<PathBuf>, T: Into<String>> FromIterator<(P, T)> for Overlay {
    fn from_iter<I: IntoIterator<Item = (P, T)>>(iter: I) -> Self {
        let mut overlay = Self::new();
        for (path, text) in iter {
            overlay.insert(path, text);
        }
        overlay
    }
}
