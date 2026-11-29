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
//!   [`SpanError`] otherwise instead of panicking.
//! - **Maximum file size**: because offsets are `u32`, a source file can hold
//!   at most `u32::MAX` bytes (4 GiB − 1). The end-of-file offset, which
//!   equals the file length, is then still representable.
//!   [`SourceMap::add`] rejects larger files with
//!   [`AddFileError::FileTooLarge`].
//!
//! A [`SourceFile`] has a display name and its full text. The name is an
//! arbitrary string and need not be an existing filesystem path, so in-memory
//! editor buffers and test sources are supported. The source map is an
//! ordinary value without global state.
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
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod source;
mod span;

pub use source::{AddFileError, FileId, SourceFile, SourceMap};
pub use span::{Span, SpanError};
pub use text_size::{TextRange, TextSize};
