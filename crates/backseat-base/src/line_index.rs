//! Line index of a source file and conversion between byte offsets and
//! line/column positions.
//!
//! See the crate documentation for the line and column semantics.

use std::fmt;
use std::ops::Range;

use text_size::{TextRange, TextSize};

use crate::source::{FileId, SourceFile, SourceMap, to_u32};
use crate::span::Span;

/// A zero-based line/column position in a source file.
///
/// - `line` counts line terminators (`\n` or `\r\n`) before the position.
/// - `column` counts the Unicode scalar values (`char`s) between the start of
///   the line and the position.
///
/// The [`Display`](fmt::Display) form is **one-based** and has the format
/// `line:column`, so `LineCol::new(0, 0)` is displayed as `1:1`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct LineCol {
    /// Zero-based line number.
    line: u32,
    /// Zero-based column in Unicode scalar values.
    column: u32,
}

impl LineCol {
    /// Creates a position from a zero-based line and a zero-based column.
    #[must_use]
    pub const fn new(line: u32, column: u32) -> Self {
        Self { line, column }
    }

    /// Zero-based line number.
    #[must_use]
    pub const fn line(self) -> u32 {
        self.line
    }

    /// Zero-based column in Unicode scalar values (`char`s).
    #[must_use]
    pub const fn column(self) -> u32 {
        self.column
    }
}

impl fmt::Display for LineCol {
    /// Formats the position one-based as `line:column`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Widened so that adding one cannot overflow.
        let line = u64::from(self.line) + 1;
        let column = u64::from(self.column) + 1;
        write!(f, "{line}:{column}")
    }
}

/// The start and end positions of a [`Span`], as returned by
/// [`SourceMap::line_col_range`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LineColRange {
    /// Position of the first byte of the span.
    start: LineCol,
    /// Position one past the last byte of the span.
    end: LineCol,
}

impl LineColRange {
    /// Position of the first byte of the span.
    #[must_use]
    pub const fn start(self) -> LineCol {
        self.start
    }

    /// Position one past the last byte of the span.
    #[must_use]
    pub const fn end(self) -> LineCol {
        self.end
    }
}

/// Start offsets of all lines of a text, computed once per source file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct LineIndex {
    /// Byte offset of the first byte of every line, in ascending order. The
    /// first entry is always `0`, so there is at least one line.
    line_starts: Vec<TextSize>,
}

impl LineIndex {
    /// Builds the index of `text`, which must be at most `u32::MAX` bytes long.
    pub(crate) fn new(text: &str) -> Self {
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(index, _)| index + 1))
            .map(|offset| TextSize::new(to_u32(offset)))
            .collect();
        Self { line_starts }
    }

    /// Number of lines; always at least one.
    const fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Byte range of the content of line `line` (without its terminator), or
    /// `None` if the line does not exist.
    fn line_content(&self, text: &str, line: usize) -> Option<TextRange> {
        let start = *self.line_starts.get(line)?;
        let end = match self.line_starts.get(line + 1) {
            Some(&next) => {
                // The line ends with `\n`, possibly preceded by `\r`.
                let mut end = usize::from(next) - 1;
                if end > usize::from(start) && text.as_bytes().get(end - 1) == Some(&b'\r') {
                    end -= 1;
                }
                TextSize::new(to_u32(end))
            }
            None => TextSize::new(to_u32(text.len())),
        };
        Some(TextRange::new(start, end))
    }

    /// Converts `offset` to a line/column position; see
    /// [`SourceFile::line_col`].
    fn line_col(&self, text: &str, offset: TextSize) -> Result<LineCol, OffsetError> {
        let file_len = TextSize::new(to_u32(text.len()));
        if offset > file_len {
            return Err(OffsetError::OutOfBounds { offset, file_len });
        }
        if !text.is_char_boundary(offset.into()) {
            return Err(OffsetError::NotCharBoundary { offset });
        }
        // The first entry is `0 <= offset`, so the partition point is at
        // least one.
        let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
        // `line` is a valid index and `offset` is a character boundary, so
        // the `OutOfBounds` fallbacks below are unreachable.
        let out_of_bounds = OffsetError::OutOfBounds { offset, file_len };
        let content = self.line_content(text, line).ok_or(out_of_bounds)?;
        if offset > content.end() {
            // Offsets in a `\n` terminator belong to the next line, so only
            // the offset between `\r` and `\n` of a CRLF can get here.
            return Err(OffsetError::InsideCrlf { offset });
        }
        let column = text
            .get(Range::<usize>::from(TextRange::new(
                content.start(),
                offset,
            )))
            .ok_or(out_of_bounds)?
            .chars()
            .count();
        Ok(LineCol::new(to_u32(line), to_u32(column)))
    }

    /// Converts `line_col` to a byte offset; see [`SourceFile::offset`].
    fn offset(&self, text: &str, line_col: LineCol) -> Result<TextSize, LineColError> {
        let line_out_of_bounds = LineColError::LineOutOfBounds {
            line_col,
            line_count: to_u32(self.line_count()),
        };
        let line = line_col.line as usize;
        let content = self.line_content(text, line).ok_or(line_out_of_bounds)?;
        // Line contents always start and end at character boundaries.
        let line_text = text
            .get(Range::<usize>::from(content))
            .ok_or(line_out_of_bounds)?;
        let mut chars = line_text.char_indices().map(|(index, _)| index);
        let column = line_col.column as usize;
        let index = if let Some(index) = chars.nth(column) {
            index
        } else {
            // `nth` consumed all characters, so the column is at or past
            // the end of the line.
            let line_len = line_text.chars().count();
            if column == line_len {
                line_text.len()
            } else {
                return Err(LineColError::ColumnOutOfBounds {
                    line_col,
                    line_len: to_u32(line_len),
                });
            }
        };
        Ok(content.start() + TextSize::new(to_u32(index)))
    }
}

impl SourceFile {
    /// Converts a byte offset in this file to its zero-based line/column
    /// position.
    ///
    /// The end-of-file offset ([`SourceFile::len`]) is valid.
    ///
    /// # Errors
    ///
    /// Returns an [`OffsetError`] if the offset is beyond the end of the
    /// file, inside a multi-byte character, or between the `\r` and `\n` of a
    /// CRLF line terminator.
    pub fn line_col(&self, offset: TextSize) -> Result<LineCol, OffsetError> {
        self.line_index().line_col(self.text(), offset)
    }

    /// Converts a zero-based line/column position in this file to its byte
    /// offset.
    ///
    /// The column equal to the number of characters in the line (the
    /// position just before the line terminator, or the end of the file in
    /// the last line) is valid.
    ///
    /// # Errors
    ///
    /// Returns a [`LineColError`] if the line does not exist or the column
    /// lies beyond the end of the line.
    pub fn offset(&self, line_col: LineCol) -> Result<TextSize, LineColError> {
        self.line_index().offset(self.text(), line_col)
    }

    /// Number of lines in the file; always at least one.
    ///
    /// A file with `n` line terminators has `n + 1` lines, so an empty file
    /// has one line and a file ending with a terminator has an empty last
    /// line.
    #[must_use]
    pub const fn line_count(&self) -> usize {
        self.line_index().line_count()
    }
}

impl SourceMap {
    /// Converts a byte offset in `file` to its zero-based line/column
    /// position; see [`SourceFile::line_col`].
    ///
    /// # Errors
    ///
    /// Returns [`PositionError::UnknownFile`] if the file is not part of this
    /// map and [`PositionError::Offset`] if the offset is invalid.
    pub fn line_col(&self, file: FileId, offset: TextSize) -> Result<LineCol, PositionError> {
        Ok(self.file(file)?.line_col(offset)?)
    }

    /// Converts a zero-based line/column position in `file` to its byte
    /// offset; see [`SourceFile::offset`].
    ///
    /// # Errors
    ///
    /// Returns [`PositionError::UnknownFile`] if the file is not part of this
    /// map and [`PositionError::LineCol`] if the position is invalid.
    pub fn offset(&self, file: FileId, line_col: LineCol) -> Result<TextSize, PositionError> {
        Ok(self.file(file)?.offset(line_col)?)
    }

    /// Resolves the start and end of `span` to line/column positions in the
    /// span's file.
    ///
    /// # Errors
    ///
    /// Returns [`PositionError::UnknownFile`] if the file is not part of this
    /// map and [`PositionError::Offset`] for the first invalid boundary of the
    /// span's range.
    pub fn line_col_range(&self, span: Span) -> Result<LineColRange, PositionError> {
        let file = self.file(span.file())?;
        let range = span.range();
        Ok(LineColRange {
            start: file.line_col(range.start())?,
            end: file.line_col(range.end())?,
        })
    }

    /// Looks up `file`, or returns [`PositionError::UnknownFile`].
    fn file(&self, file: FileId) -> Result<&SourceFile, PositionError> {
        self.get(file).ok_or(PositionError::UnknownFile { file })
    }
}

/// Error returned when a byte offset cannot be converted to a [`LineCol`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OffsetError {
    /// The offset is beyond the end of the file.
    #[error(
        "offset {} is beyond the end of the file ({} bytes)",
        u32::from(*.offset),
        u32::from(*.file_len)
    )]
    OutOfBounds {
        /// The offending offset.
        offset: TextSize,
        /// Length of the file in bytes.
        file_len: TextSize,
    },
    /// The offset lies inside a multi-byte UTF-8 character.
    #[error("offset {} is not on a UTF-8 character boundary", u32::from(*.offset))]
    NotCharBoundary {
        /// The offending offset.
        offset: TextSize,
    },
    /// The offset lies between the `\r` and the `\n` of a CRLF line
    /// terminator.
    #[error("offset {} lies inside a CRLF line terminator", u32::from(*.offset))]
    InsideCrlf {
        /// The offending offset.
        offset: TextSize,
    },
}

/// Error returned when a [`LineCol`] cannot be converted to a byte offset.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LineColError {
    /// The line does not exist in the file.
    #[error("line {} does not exist (the file has {line_count} lines)", u64::from(.line_col.line()) + 1)]
    LineOutOfBounds {
        /// The offending position.
        line_col: LineCol,
        /// Number of lines in the file.
        line_count: u32,
    },
    /// The column lies beyond the end of the line.
    #[error(
        "column {} is beyond the end of line {} ({line_len} characters)",
        u64::from(.line_col.column()) + 1,
        u64::from(.line_col.line()) + 1
    )]
    ColumnOutOfBounds {
        /// The offending position.
        line_col: LineCol,
        /// Number of characters in the line, excluding its terminator.
        line_len: u32,
    },
}

/// Error returned by the position conversions of [`SourceMap`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PositionError {
    /// The file is not part of the source map.
    #[error("unknown {file}")]
    UnknownFile {
        /// The unknown file ID.
        file: FileId,
    },
    /// The byte offset is invalid in the file.
    #[error(transparent)]
    Offset(#[from] OffsetError),
    /// The line/column position is invalid in the file.
    #[error(transparent)]
    LineCol(#[from] LineColError),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> SourceFile {
        let mut sources = SourceMap::new();
        let id = sources.add("test.bs", text).unwrap();
        sources.get(id).unwrap().clone()
    }

    fn offset(value: u32) -> TextSize {
        TextSize::new(value)
    }

    fn pos(line: u32, column: u32) -> LineCol {
        LineCol::new(line, column)
    }

    /// Asserts that every `(offset, position)` pair converts in both
    /// directions.
    fn assert_both_ways(file: &SourceFile, cases: &[(u32, LineCol)]) {
        for &(o, p) in cases {
            assert_eq!(file.line_col(offset(o)), Ok(p), "offset {o}");
            assert_eq!(file.offset(p), Ok(offset(o)), "position {p:?}");
        }
    }

    #[test]
    fn empty_file() {
        let file = file("");
        assert_eq!(file.line_count(), 1);
        assert_both_ways(&file, &[(0, pos(0, 0))]);
        assert!(file.line_col(offset(1)).is_err());
        assert!(file.offset(pos(0, 1)).is_err());
        assert!(file.offset(pos(1, 0)).is_err());
    }

    #[test]
    fn file_without_trailing_newline() {
        let file = file("ab\ncd");
        assert_eq!(file.line_count(), 2);
        assert_both_ways(
            &file,
            &[
                (0, pos(0, 0)),
                (1, pos(0, 1)),
                (2, pos(0, 2)), // before `\n`
                (3, pos(1, 0)),
                (4, pos(1, 1)),
                (5, pos(1, 2)), // end of file
            ],
        );
    }

    #[test]
    fn file_ending_with_newline() {
        let file = file("ab\n");
        assert_eq!(file.line_count(), 2);
        assert_both_ways(
            &file,
            &[(0, pos(0, 0)), (2, pos(0, 2)), (3, pos(1, 0))], // end of file is on the empty last line
        );
        assert!(file.offset(pos(1, 1)).is_err());
        assert!(file.offset(pos(2, 0)).is_err());
    }

    #[test]
    fn empty_lines() {
        let file = file("\n\n");
        assert_eq!(file.line_count(), 3);
        assert_both_ways(&file, &[(0, pos(0, 0)), (1, pos(1, 0)), (2, pos(2, 0))]);
    }

    #[test]
    fn crlf_line_endings() {
        // Byte offsets: 'a' 0, '\r' 1, '\n' 2, 'b' 3, '\r' 4, '\n' 5.
        let file = file("a\r\nb\r\n");
        assert_eq!(file.line_count(), 3);
        assert_both_ways(
            &file,
            &[
                (0, pos(0, 0)),
                (1, pos(0, 1)), // before `\r\n`
                (3, pos(1, 0)),
                (4, pos(1, 1)),
                (6, pos(2, 0)), // end of file
            ],
        );
        for o in [2, 5] {
            assert_eq!(
                file.line_col(offset(o)),
                Err(OffsetError::InsideCrlf { offset: offset(o) })
            );
        }
        // The column after the last character is the end of the line, not
        // the `\n` of the terminator.
        assert_eq!(
            file.offset(pos(0, 2)),
            Err(LineColError::ColumnOutOfBounds {
                line_col: pos(0, 2),
                line_len: 1,
            })
        );
    }

    #[test]
    fn crlf_only_line() {
        let file = file("\r\n");
        assert_both_ways(&file, &[(0, pos(0, 0)), (2, pos(1, 0))]);
        assert_eq!(
            file.line_col(offset(1)),
            Err(OffsetError::InsideCrlf { offset: offset(1) })
        );
    }

    #[test]
    fn lone_carriage_return_is_not_a_line_terminator() {
        // Byte offsets: 'a' 0, '\r' 1, 'b' 2, '\r' 3, '\r' 4, '\n' 5, 'c' 6.
        let file = file("a\rb\r\r\nc");
        assert_eq!(file.line_count(), 2);
        assert_both_ways(
            &file,
            &[
                (1, pos(0, 1)),
                (2, pos(0, 2)),
                (3, pos(0, 3)),
                (4, pos(0, 4)), // before `\r\n`
                (6, pos(1, 0)),
                (7, pos(1, 1)),
            ],
        );
        assert_eq!(
            file.line_col(offset(5)),
            Err(OffsetError::InsideCrlf { offset: offset(5) })
        );
    }

    #[test]
    fn multi_byte_characters_before_the_target_column() {
        // Byte offsets: 'ä' 0..2, '€' 2..5, '🦀' 5..9, 'x' 9, '\n' 10,
        // '🦀' 11..15, 'y' 15.
        let file = file("ä€🦀x\n🦀y");
        assert_both_ways(
            &file,
            &[
                (0, pos(0, 0)),
                (2, pos(0, 1)),
                (5, pos(0, 2)),
                (9, pos(0, 3)),
                (10, pos(0, 4)),
                (11, pos(1, 0)),
                (15, pos(1, 1)),
                (16, pos(1, 2)),
            ],
        );
    }

    #[test]
    fn end_of_file_offset_is_valid() {
        for (text, end) in [
            ("", pos(0, 0)),
            ("x", pos(0, 1)),
            ("x\n", pos(1, 0)),
            ("x\r\n", pos(1, 0)),
            ("x\r", pos(0, 2)),
            ("🦀", pos(0, 1)),
        ] {
            let file = file(text);
            assert_eq!(file.line_col(file.len()), Ok(end), "{text:?}");
            assert_eq!(file.offset(end), Ok(file.len()), "{text:?}");
        }
    }

    #[test]
    fn offsets_beyond_the_end_are_errors() {
        let file = file("ab\n");
        for o in [4, 5, 100, u32::MAX] {
            assert_eq!(
                file.line_col(offset(o)),
                Err(OffsetError::OutOfBounds {
                    offset: offset(o),
                    file_len: offset(3),
                })
            );
        }
    }

    #[test]
    fn offsets_inside_multi_byte_characters_are_errors() {
        // Byte offsets: 'ä' 0..2, '€' 2..5, '🦀' 5..9.
        let file = file("ä€🦀");
        for o in [1, 3, 4, 6, 7, 8] {
            assert_eq!(
                file.line_col(offset(o)),
                Err(OffsetError::NotCharBoundary { offset: offset(o) })
            );
        }
    }

    #[test]
    fn positions_beyond_lines_or_columns_are_errors() {
        let file = file("ab\nä");
        assert_eq!(
            file.offset(pos(2, 0)),
            Err(LineColError::LineOutOfBounds {
                line_col: pos(2, 0),
                line_count: 2,
            })
        );
        assert_eq!(
            file.offset(pos(u32::MAX, u32::MAX)),
            Err(LineColError::LineOutOfBounds {
                line_col: pos(u32::MAX, u32::MAX),
                line_count: 2,
            })
        );
        assert_eq!(
            file.offset(pos(0, 3)),
            Err(LineColError::ColumnOutOfBounds {
                line_col: pos(0, 3),
                line_len: 2,
            })
        );
        assert_eq!(
            file.offset(pos(1, 2)),
            Err(LineColError::ColumnOutOfBounds {
                line_col: pos(1, 2),
                line_len: 1,
            })
        );
    }

    #[test]
    fn round_trip_for_every_character_boundary() {
        let text = "fn main() {\r\n    let größe = \"€\";\r\n\r\n\tx\r🦀\n}\r\n";
        let file = file(text);
        let mut previous = None;
        let mut checked = 0;
        for index in 0..=text.len() {
            let o = offset(u32::try_from(index).unwrap());
            let bytes = text.as_bytes();
            let inside_crlf = index > 0
                && index < bytes.len()
                && bytes[index - 1] == b'\r'
                && bytes[index] == b'\n';
            if !text.is_char_boundary(index) || inside_crlf {
                assert!(file.line_col(o).is_err(), "offset {index}");
                continue;
            }
            let position = file.line_col(o).unwrap();
            assert_eq!(file.offset(position), Ok(o), "offset {index}");
            // Positions increase strictly with the offset.
            assert!(previous < Some(position), "offset {index}");
            previous = Some(position);
            checked += 1;
        }
        // Every `char` start plus the end of file, minus the four `\n`s that
        // follow a `\r` of a CRLF.
        assert_eq!(checked, text.chars().count() + 1 - 4);
    }

    #[test]
    fn display_is_one_based() {
        assert_eq!(pos(0, 0).to_string(), "1:1");
        assert_eq!(pos(9, 4).to_string(), "10:5");
        assert_eq!(pos(u32::MAX, u32::MAX).to_string(), "4294967296:4294967296");
    }

    #[test]
    fn spans_in_different_files_resolve_independently() {
        let mut sources = SourceMap::new();
        let a = sources.add("a.bs", "alpha\nbeta").unwrap();
        let b = sources.add("b.bs", "\r\n\r\nγ = 1").unwrap();
        let range = |start, end| TextRange::new(offset(start), offset(end));

        // Same range in both files, different positions.
        let in_a = sources.line_col_range(Span::new(a, range(6, 10))).unwrap();
        assert_eq!((in_a.start(), in_a.end()), (pos(1, 0), pos(1, 4)));
        let in_b = sources.line_col_range(Span::new(b, range(4, 10))).unwrap();
        assert_eq!((in_b.start(), in_b.end()), (pos(2, 0), pos(2, 5)));

        assert_eq!(sources.line_col(a, offset(4)), Ok(pos(0, 4)));
        assert_eq!(sources.line_col(b, offset(4)), Ok(pos(2, 0)));
        assert_eq!(sources.offset(a, pos(1, 1)), Ok(offset(7)));
        assert_eq!(sources.offset(b, pos(2, 1)), Ok(offset(6)));

        // An offset valid in `a` is invalid in `b` and vice versa.
        assert_eq!(
            sources.line_col(b, offset(1)),
            Err(PositionError::Offset(OffsetError::InsideCrlf {
                offset: offset(1)
            }))
        );
        assert_eq!(sources.line_col(a, offset(1)), Ok(pos(0, 1)));
        assert_eq!(
            sources.offset(a, pos(2, 0)),
            Err(PositionError::LineCol(LineColError::LineOutOfBounds {
                line_col: pos(2, 0),
                line_count: 2,
            }))
        );
        assert_eq!(sources.offset(b, pos(2, 0)), Ok(offset(4)));
    }

    #[test]
    fn source_map_errors() {
        let mut other = SourceMap::new();
        other.add("a.bs", "").unwrap();
        let foreign = other.add("b.bs", "").unwrap();

        let mut sources = SourceMap::new();
        let file = sources.add("ä.bs", "ä").unwrap();
        let unknown = PositionError::UnknownFile { file: foreign };
        assert_eq!(sources.line_col(foreign, offset(0)), Err(unknown));
        assert_eq!(sources.offset(foreign, pos(0, 0)), Err(unknown));
        assert_eq!(
            sources.line_col_range(Span::new(foreign, TextRange::empty(offset(0)))),
            Err(unknown)
        );

        // The first invalid boundary is reported.
        let span = Span::new(file, TextRange::new(offset(1), offset(5)));
        assert_eq!(
            sources.line_col_range(span),
            Err(PositionError::Offset(OffsetError::NotCharBoundary {
                offset: offset(1)
            }))
        );
        let span = Span::new(file, TextRange::new(offset(0), offset(5)));
        assert_eq!(
            sources.line_col_range(span),
            Err(PositionError::Offset(OffsetError::OutOfBounds {
                offset: offset(5),
                file_len: offset(2),
            }))
        );
    }

    #[test]
    fn error_messages() {
        let file = file("a\r\näö");
        let message = |error: OffsetError| error.to_string();
        assert_eq!(
            message(file.line_col(offset(9)).unwrap_err()),
            "offset 9 is beyond the end of the file (7 bytes)"
        );
        assert_eq!(
            message(file.line_col(offset(4)).unwrap_err()),
            "offset 4 is not on a UTF-8 character boundary"
        );
        assert_eq!(
            message(file.line_col(offset(2)).unwrap_err()),
            "offset 2 lies inside a CRLF line terminator"
        );
        assert_eq!(
            file.offset(pos(5, 0)).unwrap_err().to_string(),
            "line 6 does not exist (the file has 2 lines)"
        );
        assert_eq!(
            file.offset(pos(1, 3)).unwrap_err().to_string(),
            "column 4 is beyond the end of line 2 (2 characters)"
        );
        let mut sources = SourceMap::new();
        let id = sources.add("a.bs", "").unwrap();
        assert_eq!(
            PositionError::UnknownFile { file: id }.to_string(),
            "unknown file #0"
        );
        assert_eq!(
            PositionError::from(OffsetError::InsideCrlf { offset: offset(2) }).to_string(),
            "offset 2 lies inside a CRLF line terminator"
        );
    }
}
