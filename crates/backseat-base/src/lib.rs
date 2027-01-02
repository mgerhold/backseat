//! Compiler-owned source file model shared by all Backseat compiler layers and tools.
//!
//! # Representation
//!
//! - **Offsets** ([`TextSize`]) are **UTF-8 byte offsets** from the start of a
//!   source file's text, stored as `u32`. They are not character, UTF-16 or
//!   line/column positions; conversions to such presentation forms happen at
//!   the boundary that needs them.
//! - **Ranges** ([`TextRange`]) are **half-open** byte ranges `[start, end)`:
//!   `start` is the first byte of the range, `end` is one past the last byte.
//!   An empty range (`start == end`) denotes a position between two bytes.
//!   Both types are re-exported from the [`text_size`] crate, which is also
//!   used by Rowan, so CST ranges can be used without conversion.
//! - **File IDs** ([`FileId`]) are opaque identifiers that a [`SourceMap`]
//!   assigns in insertion order: the first added file gets the smallest ID,
//!   and every later file a strictly larger one. IDs are only meaningful for
//!   the source map that created them; IDs are never reused or removed.
//! - **Spans** ([`Span`]) combine a [`FileId`] with a [`TextRange`] in that
//!   file. Resolving a span to text ([`SourceMap::resolve`]) checks that the
//!   file exists, that the range lies within the file and that both
//!   boundaries fall on UTF-8 character boundaries, and returns a
//!   [`SpanError`] otherwise instead of panicking. A span can carry an
//!   opaque **tag** ([`Span::with_tag`]) by which semantic analysis tells
//!   apart nodes of generated code that share a span; the tag is not part
//!   of the span's identity, so equal positions compare equal.
//! - **Maximum file size**: because offsets are `u32`, a source file can hold
//!   at most `u32::MAX` bytes (4 GiB − 1). The end-of-file offset, which
//!   equals the file length, is then still representable.
//!   [`SourceMap::add`] rejects larger files with
//!   [`AddFileError::FileTooLarge`].
//!
//! # Lines and columns
//!
//! Every [`SourceFile`] has a [`LineIndex`], computed once when the file is
//! added, that converts byte offsets to [`LineCol`] positions
//! ([`SourceFile::line_col`], [`SourceMap::line_col`]) and back
//! ([`SourceFile::offset`], [`SourceMap::offset`]). The start and end of a
//! span are resolved with [`SourceMap::line_col_range`]. A text that is not
//! part of a source map, such as the input of the semantic database, gets
//! the same conversions from a [`LineIndex`] built with [`LineIndex::new`].
//! The rules below apply to both; "file" stands for the indexed text.
//!
//! - **Zero-based internally**: [`LineCol::line`] and [`LineCol::column`]
//!   start at `0`. The [`Display`](std::fmt::Display) form of [`LineCol`] is
//!   **one-based** and reads `line:column`, e.g. `1:1` for the start of a
//!   file, matching the usual convention of compiler messages and fixture
//!   expectations.
//! - **Columns** count **Unicode scalar values** (`char`s) from the start of
//!   the line, independent of how many UTF-8 bytes each character occupies.
//!   They are neither UTF-16 code units (converted at the LSP boundary) nor
//!   grapheme clusters or display widths; a tab is one column.
//! - **Line terminators** are `\n` and `\r\n`; `\r\n` counts as a single
//!   terminator. A lone `\r` is not a line terminator but an ordinary
//!   character. A file with `n` terminators has `n + 1` lines: an empty file
//!   has one empty line, and a file ending with a terminator has an empty
//!   last line.
//! - **Valid offsets** are character boundaries from `0` up to and
//!   including the file length (end of file). The terminator belongs to the
//!   line it ends: the offset just before it has the column equal to the
//!   number of characters in the line, and the offset just after it is
//!   column `0` of the next line. Offsets beyond the end of the file, inside
//!   a multi-byte character, or between the `\r` and `\n` of a CRLF are
//!   rejected with an [`OffsetError`]. Positions with a nonexistent line or
//!   a column beyond the end of the line are rejected with a
//!   [`LineColError`]. No conversion panics.
//!
//! A [`SourceFile`] has a display name and its full text. The name is an
//! arbitrary string and need not be an existing filesystem path, so in-memory
//! editor buffers and test sources are supported. The source map is an
//! ordinary value without global state.
//!
//! The crate also holds the explicit, compiler-owned description of the
//! compilation target ([`Target`]); see the [`target`] module.
//!
//! # Module paths
//!
//! A [`ModulePath`] names a module of a project by its segments
//! (`geometry::shapes` for `src/geometry/shapes.bs`); a single source file
//! is the one module with the empty path (decision 0025, §3, §11). Its
//! [`Ord`] is the **module-path order** of decision 0025, §13: segment by
//! segment, each segment by Unicode scalar values, a prefix first
//! (`a` < `a::b` < `a::c` < `a_c` < `b`). The driver, the AST, semantic
//! analysis and the formatter share it; [`compare_paths`] applies it to
//! other sequences of segments, such as the path of an import.
//!
//! # Example
//!
//! ```
//! use backseat_base::{SourceMap, Span, TextRange, TextSize};
//!
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", "fn main() {}")?;
//!
//! let span = Span::new(file, TextRange::new(TextSize::new(3), TextSize::new(7)));
//! assert_eq!(sources.resolve(span)?, "main");
//!
//! let range = sources.line_col_range(span)?;
//! assert_eq!((range.start().line(), range.start().column()), (0, 3));
//! assert_eq!(range.start().to_string(), "1:4");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod line_index;
mod module_path;
mod source;
mod span;
pub mod target;

pub use line_index::{
    LineCol, LineColError, LineColRange, LineIndex, OffsetError, PositionError, TextTooLargeError,
};
pub use module_path::{ModulePath, compare_paths};
pub use source::{AddFileError, FileId, SourceFile, SourceMap};
pub use span::{Span, SpanError};
pub use target::{Endianness, Libc, Target, UnsupportedTargetError};
pub use text_size::{TextRange, TextSize};
