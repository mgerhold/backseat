//! Spans: a byte range within a specific source file.

use std::fmt;
use std::ops::Range;

use text_size::{TextRange, TextSize};

use crate::source::{FileId, SourceMap};

/// A half-open byte range `[start, end)` within the file identified by a
/// [`FileId`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Span {
    /// The file the span refers to.
    file: FileId,
    /// The byte range within the file.
    range: TextRange,
}

impl Span {
    /// Creates a span covering `range` in `file`.
    #[must_use]
    pub const fn new(file: FileId, range: TextRange) -> Self {
        Self { file, range }
    }

    /// The file the span refers to.
    #[must_use]
    pub const fn file(self) -> FileId {
        self.file
    }

    /// The byte range within the file.
    #[must_use]
    pub const fn range(self) -> TextRange {
        self.range
    }
}

impl SourceMap {
    /// Returns the text covered by `span`.
    ///
    /// # Errors
    ///
    /// Returns a [`SpanError`] if the file is not part of this map, if the
    /// range ends beyond the end of the file, or if a range boundary is not on
    /// a UTF-8 character boundary.
    pub fn resolve(&self, span: Span) -> Result<&str, SpanError> {
        let file = self
            .get(span.file)
            .ok_or(SpanError::UnknownFile { file: span.file })?;
        let range = span.range;
        if range.end() > file.len() {
            return Err(SpanError::OutOfBounds {
                span,
                file_len: file.len(),
            });
        }
        let text = file.text();
        for offset in [range.start(), range.end()] {
            if !text.is_char_boundary(offset.into()) {
                return Err(SpanError::NotCharBoundary { span, offset });
            }
        }
        // The checks above guarantee that `get` succeeds.
        text.get(Range::<usize>::from(range))
            .ok_or(SpanError::OutOfBounds {
                span,
                file_len: file.len(),
            })
    }
}

/// Error returned when a [`Span`] cannot be resolved to source text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SpanError {
    /// The span refers to a file that is not part of the source map.
    #[error("span refers to unknown {file}")]
    UnknownFile {
        /// The unknown file ID.
        file: FileId,
    },
    /// The span's range ends beyond the end of the file.
    #[error(
        "span bytes {} exceed the length of {} ({} bytes)",
        ByteRange(.span.range()),
        .span.file(),
        u32::from(*.file_len)
    )]
    OutOfBounds {
        /// The offending span.
        span: Span,
        /// Length of the file in bytes.
        file_len: TextSize,
    },
    /// A boundary of the span's range lies inside a multi-byte UTF-8
    /// character.
    #[error(
        "offset {} of span bytes {} in {} is not on a UTF-8 character boundary",
        u32::from(*.offset),
        ByteRange(.span.range()),
        .span.file()
    )]
    NotCharBoundary {
        /// The offending span.
        span: Span,
        /// The first boundary that is not a character boundary.
        offset: TextSize,
    },
}

/// Formats a byte range as `start..end`, e.g. `5..6`.
struct ByteRange(TextRange);

impl fmt::Display for ByteRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}..{}",
            u32::from(self.0.start()),
            u32::from(self.0.end())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: u32, end: u32) -> TextRange {
        TextRange::new(TextSize::new(start), TextSize::new(end))
    }

    #[test]
    fn resolves_ascii_text() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "fn main() {}").unwrap();

        assert_eq!(sources.resolve(Span::new(file, range(0, 2))).unwrap(), "fn");
        assert_eq!(
            sources.resolve(Span::new(file, range(3, 7))).unwrap(),
            "main"
        );
        assert_eq!(
            sources.resolve(Span::new(file, range(0, 12))).unwrap(),
            "fn main() {}"
        );
    }

    #[test]
    fn resolves_empty_ranges_including_end_of_file() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "ä").unwrap();
        let empty = sources.add("empty.bs", "").unwrap();

        assert_eq!(sources.resolve(Span::new(file, range(0, 0))).unwrap(), "");
        assert_eq!(sources.resolve(Span::new(file, range(2, 2))).unwrap(), "");
        assert_eq!(sources.resolve(Span::new(empty, range(0, 0))).unwrap(), "");
    }

    #[test]
    fn resolves_multi_byte_text() {
        // Byte offsets: 'a' 0, 'ä' 1..3, '€' 3..6, '🦀' 6..10, 'z' 10..11.
        let mut sources = SourceMap::new();
        let file = sources.add("unicode.bs", "aä€🦀z").unwrap();
        let resolve = |start, end| sources.resolve(Span::new(file, range(start, end)));

        assert_eq!(resolve(1, 3).unwrap(), "ä");
        assert_eq!(resolve(3, 6).unwrap(), "€");
        assert_eq!(resolve(6, 10).unwrap(), "🦀");
        assert_eq!(resolve(0, 11).unwrap(), "aä€🦀z");
        assert_eq!(resolve(10, 11).unwrap(), "z");
    }

    #[test]
    fn spans_in_different_files_resolve_independently() {
        let mut sources = SourceMap::new();
        let a = sources.add("a.bs", "alpha").unwrap();
        let b = sources.add("b.bs", "βeta").unwrap();

        assert_eq!(sources.resolve(Span::new(a, range(0, 2))).unwrap(), "al");
        assert_eq!(sources.resolve(Span::new(b, range(0, 2))).unwrap(), "β");
    }

    #[test]
    fn out_of_bounds_range_is_an_error() {
        let mut sources = SourceMap::new();
        let file = sources.add("short.bs", "abc").unwrap();

        for (start, end) in [(0, 4), (3, 4), (4, 4), (10, 20), (0, u32::MAX)] {
            let span = Span::new(file, range(start, end));
            assert_eq!(
                sources.resolve(span),
                Err(SpanError::OutOfBounds {
                    span,
                    file_len: TextSize::new(3),
                })
            );
        }
    }

    #[test]
    fn non_character_boundary_is_an_error() {
        // Byte offsets: 'ä' 0..2, '€' 2..5, '🦀' 5..9.
        let mut sources = SourceMap::new();
        let file = sources.add("unicode.bs", "ä€🦀").unwrap();

        for (start, end, offset) in [
            (1, 2, 1), // start inside 'ä'
            (0, 1, 1), // end inside 'ä'
            (0, 3, 3), // end inside '€'
            (3, 4, 3), // both inside '€'; the start is reported
            (5, 6, 6), // end inside '🦀'
            (5, 8, 8), // end inside '🦀'
            (7, 9, 7), // start inside '🦀'
            (1, 1, 1), // empty range inside 'ä'
        ] {
            let span = Span::new(file, range(start, end));
            assert_eq!(
                sources.resolve(span),
                Err(SpanError::NotCharBoundary {
                    span,
                    offset: TextSize::new(offset),
                }),
                "range {start}..{end}"
            );
        }
    }

    #[test]
    fn unknown_file_is_an_error() {
        let mut other = SourceMap::new();
        other.add("a.bs", "a").unwrap();
        let foreign = other.add("b.bs", "b").unwrap();

        let mut sources = SourceMap::new();
        sources.add("only.bs", "x").unwrap();
        let span = Span::new(foreign, range(0, 1));
        assert_eq!(
            sources.resolve(span),
            Err(SpanError::UnknownFile { file: foreign })
        );
        assert_eq!(
            SourceMap::new().resolve(span),
            Err(SpanError::UnknownFile { file: foreign })
        );
    }

    #[test]
    fn span_accessors() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "abc").unwrap();
        let span = Span::new(file, range(1, 2));
        assert_eq!(span.file(), file);
        assert_eq!(span.range(), range(1, 2));
    }

    #[test]
    fn span_error_messages() {
        let mut sources = SourceMap::new();
        let file = sources.add("unicode.bs", "ä").unwrap();

        let error = sources.resolve(Span::new(file, range(0, 5))).unwrap_err();
        assert_eq!(
            error.to_string(),
            "span bytes 0..5 exceed the length of file #0 (2 bytes)"
        );
        let error = sources.resolve(Span::new(file, range(1, 2))).unwrap_err();
        assert_eq!(
            error.to_string(),
            "offset 1 of span bytes 1..2 in file #0 is not on a UTF-8 character boundary"
        );
        let unknown = SpanError::UnknownFile { file };
        assert_eq!(unknown.to_string(), "span refers to unknown file #0");
    }
}
