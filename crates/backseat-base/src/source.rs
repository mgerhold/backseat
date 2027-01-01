//! Source files, file IDs and the source map that owns them.

use std::fmt;

use text_size::TextSize;

use crate::line_index::LineIndex;

/// Opaque identifier of a [`SourceFile`] within a [`SourceMap`].
///
/// IDs are assigned by [`SourceMap::add`] in insertion order, so comparing
/// two IDs of the same source map compares the order in which their files
/// were added.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FileId(u32);

impl FileId {
    /// The ID of the first file added to a source map.
    pub const FIRST: Self = Self(0);

    /// The ID of the file added to a source map directly after the file with this ID, or
    /// `None` if there is none (`u32::MAX` files). The core library is added after the files
    /// of a program (decision 0033-core-library-and-prelude, §2), so its ID is the `next` of
    /// the program's last file.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(index) => Some(Self(index)),
            None => None,
        }
    }
}

/// Formats the ID as `file #<n>`, e.g. `file #0` for the first file added to
/// a source map.
///
/// The ID does not identify a file on its own; prefer [`SourceFile::name`]
/// when the source map is available.
impl fmt::Display for FileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "file #{}", self.0)
    }
}

/// A source file: a display name and its full text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SourceFile {
    /// Display name, see [`SourceFile::name`].
    name: String,
    /// Full text of the file.
    text: String,
    /// Line index of `text`, for line/column conversion; it also holds the
    /// length of `text`, at most `u32::MAX` bytes.
    line_index: LineIndex,
}

impl SourceFile {
    /// Display name of the file, e.g. a path, an editor buffer name or a test
    /// name. It does not have to refer to an existing file.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Full text of the file.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Length of the text in bytes, which is also the end-of-file offset.
    #[must_use]
    pub const fn len(&self) -> TextSize {
        self.line_index.len()
    }

    /// Returns `true` if the file has no text.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Line index of the text, computed when the file was added.
    pub(crate) const fn line_index(&self) -> &LineIndex {
        &self.line_index
    }
}

/// Owner of all source files of a compilation or analysis session.
///
/// Files are added with [`SourceMap::add`] and never removed, so every
/// [`FileId`] it returns stays valid for the lifetime of the map.
#[derive(Clone, Default, Debug)]
pub struct SourceMap {
    /// All files, indexed by the value of their [`FileId`].
    files: Vec<SourceFile>,
}

impl SourceMap {
    /// Creates an empty source map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file and returns its newly assigned ID.
    ///
    /// # Errors
    ///
    /// Returns [`AddFileError::FileTooLarge`] if the text is longer than
    /// `u32::MAX` bytes, and [`AddFileError::TooManyFiles`] if all `u32` IDs
    /// are already in use.
    pub fn add(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
    ) -> Result<FileId, AddFileError> {
        let name = name.into();
        let text = text.into();
        let line_index = match LineIndex::new(&text) {
            Ok(line_index) => line_index,
            Err(error) => {
                return Err(AddFileError::FileTooLarge {
                    name,
                    len: error.len,
                });
            }
        };
        let id = u32::try_from(self.files.len())
            .map(FileId)
            .map_err(|_| AddFileError::TooManyFiles)?;
        self.files.push(SourceFile {
            name,
            text,
            line_index,
        });
        Ok(id)
    }

    /// Looks up the file with the given ID, or returns `None` if this map
    /// has no such file.
    #[must_use]
    pub fn get(&self, id: FileId) -> Option<&SourceFile> {
        // A `u32` always fits in `usize` on supported (32- and 64-bit) targets.
        self.files.get(id.0 as usize)
    }

    /// Iterates over all files in insertion order (ascending [`FileId`]).
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (FileId, &SourceFile)> {
        self.files
            .iter()
            .enumerate()
            .map(|(index, file)| (FileId(to_u32(index)), file))
    }

    /// Number of files in the map.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.files.len()
    }

    /// Returns `true` if no file has been added.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// Converts a byte length to a [`TextSize`], or `None` if it does not fit.
pub(crate) fn text_len(len: usize) -> Option<TextSize> {
    u32::try_from(len).ok().map(TextSize::new)
}

/// Converts a value that is bounded by the size of a source file (a byte
/// offset, a line or column number, a line count) or by the number of files
/// in a source map to `u32`.
///
/// [`LineIndex::new`] rejects texts longer than `u32::MAX` bytes, and with
/// it [`SourceMap::add`], which also stops assigning IDs after `u32::MAX`
/// files, so every such value fits.
#[expect(
    clippy::cast_possible_truncation,
    reason = "callers only pass values bounded by the u32 limits enforced in LineIndex::new and SourceMap::add"
)]
pub(crate) fn to_u32(value: usize) -> u32 {
    debug_assert!(
        u32::try_from(value).is_ok(),
        "value {value} exceeds the u32 limits of the source map"
    );
    value as u32
}

/// Error returned by [`SourceMap::add`].
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AddFileError {
    /// The file text is longer than the offset type can represent
    /// (`u32::MAX` bytes).
    #[error("source file `{name}` is too large ({len} bytes; at most {max} bytes are supported)", max = u32::MAX)]
    FileTooLarge {
        /// Display name of the rejected file.
        name: String,
        /// Length of the rejected text in bytes.
        len: usize,
    },
    /// The source map already holds the maximum number of files.
    #[error("too many source files (all file IDs are in use)")]
    TooManyFiles,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_id_is_the_id_of_the_next_file_added() {
        let mut sources = SourceMap::new();
        let first = sources.add("a.bs", "").unwrap();
        assert_eq!(first, FileId::FIRST);
        let second = sources.add("b.bs", "").unwrap();
        assert_eq!(first.next(), Some(second));
        assert_eq!(FileId(u32::MAX).next(), None);
    }

    #[test]
    fn two_files_receive_distinct_ids() {
        let mut sources = SourceMap::new();
        let a = sources.add("a.bs", "a").unwrap();
        let b = sources.add("b.bs", "a").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn ids_are_assigned_in_insertion_order() {
        let mut sources = SourceMap::new();
        let ids: Vec<FileId> = ["z.bs", "a.bs", "m.bs"]
            .into_iter()
            .map(|name| sources.add(name, "").unwrap())
            .collect();
        assert!(ids[0] < ids[1] && ids[1] < ids[2]);

        let iterated: Vec<(FileId, &str)> =
            sources.iter().map(|(id, file)| (id, file.name())).collect();
        assert_eq!(
            iterated,
            [(ids[0], "z.bs"), (ids[1], "a.bs"), (ids[2], "m.bs")]
        );
        assert_eq!(sources.iter().len(), 3);
        assert_eq!(sources.len(), 3);
    }

    #[test]
    fn lookup_returns_the_correct_file() {
        let mut sources = SourceMap::new();
        let first = sources.add("first.bs", "fn first() {}").unwrap();
        let second = sources
            .add("<editor buffer 2>", "fn zweite() {} // ä€🦀")
            .unwrap();

        let file = sources.get(first).unwrap();
        assert_eq!(file.name(), "first.bs");
        assert_eq!(file.text(), "fn first() {}");
        assert_eq!(file.len(), TextSize::new(13));

        let file = sources.get(second).unwrap();
        assert_eq!(file.name(), "<editor buffer 2>");
        assert_eq!(file.text(), "fn zweite() {} // ä€🦀");
        assert_eq!(file.len(), TextSize::new(18 + 2 + 3 + 4));
        assert!(!file.is_empty());
    }

    #[test]
    fn lookup_of_unknown_id_returns_none() {
        let mut other = SourceMap::new();
        other.add("a.bs", "").unwrap();
        let foreign = other.add("b.bs", "").unwrap();

        let mut sources = SourceMap::new();
        sources.add("only.bs", "").unwrap();
        assert!(sources.get(foreign).is_none());
        assert!(SourceMap::new().is_empty());
    }

    #[test]
    fn empty_file_is_supported() {
        let mut sources = SourceMap::new();
        let id = sources.add("empty.bs", "").unwrap();
        let file = sources.get(id).unwrap();
        assert!(file.is_empty());
        assert_eq!(file.len(), TextSize::new(0));
    }

    // Allocating a text above 4 GiB is impractical in a unit test, so the
    // size check that `add` uses is tested directly.
    #[test]
    fn length_limit_is_u32_max() {
        assert_eq!(text_len(0), Some(TextSize::new(0)));
        assert_eq!(text_len(u32::MAX as usize), Some(TextSize::new(u32::MAX)));
        #[cfg(target_pointer_width = "64")]
        assert_eq!(text_len(u32::MAX as usize + 1), None);
    }

    #[test]
    fn file_id_display() {
        let mut sources = SourceMap::new();
        let first = sources.add("a.bs", "").unwrap();
        let second = sources.add("b.bs", "").unwrap();
        assert_eq!(first.to_string(), "file #0");
        assert_eq!(second.to_string(), "file #1");
    }

    #[test]
    fn add_file_error_messages() {
        let too_large = AddFileError::FileTooLarge {
            name: "huge.bs".to_owned(),
            len: 5_000_000_000,
        };
        assert_eq!(
            too_large.to_string(),
            "source file `huge.bs` is too large (5000000000 bytes; at most 4294967295 bytes are supported)"
        );
        assert_eq!(
            AddFileError::TooManyFiles.to_string(),
            "too many source files (all file IDs are in use)"
        );
    }
}
