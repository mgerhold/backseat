//! Position encodings and the conversion between byte offsets and LSP positions.

use backseat_base::{TextRange, TextSize};
use gen_lsp_types::{Position, PositionEncodingKind, Range};

/// The unit in which the `character` of an LSP position counts, negotiated
/// once per connection during `initialize` (decision record 0007, §2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum PositionEncoding {
    /// UTF-8 code units (bytes).
    Utf8,
    /// UTF-16 code units, the encoding every server must support.
    Utf16,
    /// UTF-32 code units (Unicode scalar values).
    Utf32,
}

impl PositionEncoding {
    /// Chooses the encoding from the encodings `offered` by the client
    /// (`capabilities.general.positionEncodings`): UTF-8 if offered, else
    /// UTF-32 if offered, else UTF-16. The order of the client's list does
    /// not matter, and UTF-16 is also chosen if the client offers no list.
    #[must_use]
    pub(crate) fn negotiate(offered: Option<&[PositionEncodingKind]>) -> Self {
        let offered = offered.unwrap_or_default();
        if offered.contains(&PositionEncodingKind::UTF8) {
            Self::Utf8
        } else if offered.contains(&PositionEncodingKind::UTF32) {
            Self::Utf32
        } else {
            Self::Utf16
        }
    }

    /// The protocol value of the encoding (`"utf-8"`, `"utf-16"` or
    /// `"utf-32"`).
    #[must_use]
    pub(crate) const fn kind(self) -> PositionEncodingKind {
        match self {
            Self::Utf8 => PositionEncodingKind::UTF8,
            Self::Utf16 => PositionEncodingKind::UTF16,
            Self::Utf32 => PositionEncodingKind::UTF32,
        }
    }

    /// The number of code units of `text` in this encoding.
    fn len(self, text: &str) -> usize {
        match self {
            Self::Utf8 => text.len(),
            Self::Utf16 => text.chars().map(char::len_utf16).sum(),
            Self::Utf32 => text.chars().count(),
        }
    }
}

/// Converts byte offsets of one text to LSP positions in one encoding, and
/// back.
///
/// Lines are separated as in LSP: by `\n`, `\r\n` and a lone `\r`. A lone
/// `\r` is a lexical error in Backseat (decision record 0005), and
/// `backseat-base` does not count it as a line break, but an editor does;
/// counting it here keeps the positions of all diagnostics correct in a
/// document that contains one (decision record 0007, consequences).
#[derive(Clone, Debug)]
pub(crate) struct PositionMapper<'a> {
    /// The text.
    text: &'a str,
    /// The byte offset at which each line starts; the first is 0.
    line_starts: Vec<usize>,
    /// The encoding of the `character` of a position.
    encoding: PositionEncoding,
}

impl<'a> PositionMapper<'a> {
    /// Creates a mapper for `text` that counts characters in `encoding`.
    pub(crate) fn new(text: &'a str, encoding: PositionEncoding) -> Self {
        let bytes = text.as_bytes();
        let mut line_starts = vec![0];
        for (index, &byte) in bytes.iter().enumerate() {
            let is_break = match byte {
                b'\n' => true,
                // A `\r` directly followed by `\n` is part of `\r\n`; the
                // line ends after the `\n`.
                b'\r' => bytes.get(index + 1) != Some(&b'\n'),
                _ => false,
            };
            if is_break {
                line_starts.push(index + 1);
            }
        }
        Self {
            text,
            line_starts,
            encoding,
        }
    }

    /// The position of the byte `offset`.
    ///
    /// An offset beyond the end of the text is treated as the end, and an
    /// offset inside a multi-byte character as the start of that
    /// character. Spans of the syntax analysis lie on character boundaries
    /// within the text, so neither happens for them.
    pub(crate) fn position(&self, offset: TextSize) -> Position {
        let mut offset = usize::try_from(u32::from(offset))
            .unwrap_or(usize::MAX)
            .min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        // The first line starts at 0 <= offset, so the partition point is
        // at least 1.
        let line = self
            .line_starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.line_starts.get(line).copied().unwrap_or(0);
        let character = self
            .text
            .get(line_start..offset)
            .map_or(0, |prefix| self.encoding.len(prefix));
        Position {
            line: saturating_u32(line),
            character: saturating_u32(character),
        }
    }

    /// The LSP range of the byte `range`.
    pub(crate) fn range(&self, range: TextRange) -> Range {
        Range {
            start: self.position(range.start()),
            end: self.position(range.end()),
        }
    }

    /// The byte offset of `position`.
    ///
    /// As LSP specifies, a character beyond the end of its line means the
    /// end of the line (before its line break), and a line beyond the last
    /// means the end of the text. A character inside a character of the
    /// text (the second UTF-16 unit of `😀`) means the start of that
    /// character.
    pub(crate) fn offset(&self, position: Position) -> TextSize {
        let line = usize::try_from(position.line).unwrap_or(usize::MAX);
        let Some(&start) = self.line_starts.get(line) else {
            return text_size(self.text.len());
        };
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let content = self.text.get(start..end).unwrap_or_default();
        let content = content
            .strip_suffix('\n')
            .map_or(content, |rest| rest.strip_suffix('\r').unwrap_or(rest));
        let content = content.strip_suffix('\r').unwrap_or(content);
        let wanted = usize::try_from(position.character).unwrap_or(usize::MAX);
        let mut units = 0;
        for (index, character) in content.char_indices() {
            units += self.encoding.len(character.encode_utf8(&mut [0; 4]));
            if units > wanted {
                return text_size(start + index);
            }
        }
        text_size(start + content.len())
    }

    /// The byte range of the LSP `range`.
    pub(crate) fn text_range(&self, range: Range) -> TextRange {
        let start = self.offset(range.start);
        TextRange::new(start, self.offset(range.end).max(start))
    }
}

/// `offset` as a [`TextSize`]; offsets within a text fit, since texts are
/// at most `u32::MAX` bytes long.
fn text_size(offset: usize) -> TextSize {
    TextSize::new(saturating_u32(offset))
}

/// Converts `value` to `u32`, saturating at `u32::MAX`. Texts are at most
/// `u32::MAX` bytes long, so line and character numbers always fit.
fn saturating_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The position at `line` and `character`.
    const fn pos(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    /// The position of the byte `offset` of `text` in `encoding`.
    fn position(text: &str, encoding: PositionEncoding, offset: u32) -> Position {
        PositionMapper::new(text, encoding).position(TextSize::new(offset))
    }

    #[test]
    fn negotiation_prefers_utf8_then_utf32_then_utf16() {
        use PositionEncodingKind::{UTF8, UTF16, UTF32};
        let negotiate =
            |offered: &[PositionEncodingKind]| PositionEncoding::negotiate(Some(offered));
        assert_eq!(PositionEncoding::negotiate(None), PositionEncoding::Utf16);
        assert_eq!(negotiate(&[]), PositionEncoding::Utf16);
        assert_eq!(negotiate(&[UTF16]), PositionEncoding::Utf16);
        assert_eq!(negotiate(&[UTF16, UTF32]), PositionEncoding::Utf32);
        assert_eq!(negotiate(&[UTF16, UTF32, UTF8]), PositionEncoding::Utf8);
        assert_eq!(negotiate(&[UTF8, UTF16]), PositionEncoding::Utf8);
        assert_eq!(negotiate(&[UTF32, UTF8]), PositionEncoding::Utf8);
        let unknown = PositionEncodingKind::Custom("utf-7".into());
        assert_eq!(negotiate(&[unknown]), PositionEncoding::Utf16);
    }

    #[test]
    fn kinds_are_the_protocol_values() {
        assert_eq!(PositionEncoding::Utf8.kind(), PositionEncodingKind::UTF8);
        assert_eq!(PositionEncoding::Utf16.kind(), PositionEncodingKind::UTF16);
        assert_eq!(PositionEncoding::Utf32.kind(), PositionEncodingKind::UTF32);
    }

    #[test]
    fn characters_count_code_units_of_the_encoding() {
        // `ä` is 2 bytes and 1 UTF-16 unit, `😀` is 4 bytes and 2 UTF-16
        // units; both are one scalar value.
        let text = "ä😀x";
        let offset = 6; // the start of `x`
        assert_eq!(position(text, PositionEncoding::Utf8, offset), pos(0, 6));
        assert_eq!(position(text, PositionEncoding::Utf16, offset), pos(0, 3));
        assert_eq!(position(text, PositionEncoding::Utf32, offset), pos(0, 2));
    }

    #[test]
    fn lines_break_after_lf_crlf_and_lone_cr() {
        let text = "a\nb\r\nc\rd";
        let encoding = PositionEncoding::Utf8;
        assert_eq!(position(text, encoding, 0), pos(0, 0));
        assert_eq!(position(text, encoding, 1), pos(0, 1)); // `\n`
        assert_eq!(position(text, encoding, 2), pos(1, 0)); // `b`
        assert_eq!(position(text, encoding, 3), pos(1, 1)); // `\r` of `\r\n`
        assert_eq!(position(text, encoding, 4), pos(1, 2)); // `\n` of `\r\n`
        assert_eq!(position(text, encoding, 5), pos(2, 0)); // `c`
        assert_eq!(position(text, encoding, 6), pos(2, 1)); // lone `\r`
        assert_eq!(position(text, encoding, 7), pos(3, 0)); // `d`
        assert_eq!(position(text, encoding, 8), pos(3, 1)); // end
    }

    #[test]
    fn trailing_line_break_starts_an_empty_line() {
        assert_eq!(position("a\r", PositionEncoding::Utf16, 2), pos(1, 0));
        assert_eq!(position("a\n", PositionEncoding::Utf16, 2), pos(1, 0));
        assert_eq!(position("", PositionEncoding::Utf16, 0), pos(0, 0));
    }

    #[test]
    fn offsets_outside_the_text_or_inside_a_character_are_clamped() {
        assert_eq!(position("ab", PositionEncoding::Utf8, 9), pos(0, 2));
        // Offset 1 lies inside `ä`.
        assert_eq!(position("äb", PositionEncoding::Utf8, 1), pos(0, 0));
    }

    #[test]
    fn positions_convert_back_to_offsets() {
        let text = "a\nä😀x\r\nc\rd";
        for encoding in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            let mapper = PositionMapper::new(text, encoding);
            for (offset, _) in text.char_indices().chain([(text.len(), ' ')]) {
                // The `\n` of `\r\n` lies inside a line break, which LSP
                // positions cannot address.
                if text
                    .get(..offset)
                    .is_some_and(|before| before.ends_with('\r'))
                    && text
                        .get(offset..)
                        .is_some_and(|after| after.starts_with('\n'))
                {
                    continue;
                }
                let offset = TextSize::new(u32::try_from(offset).unwrap());
                let position = mapper.position(offset);
                assert_eq!(mapper.offset(position), offset, "{encoding:?} {position:?}");
            }
        }
    }

    #[test]
    fn positions_outside_a_line_or_inside_a_character_are_clamped() {
        let text = "ab\r\n😀c\n";
        let mapper = PositionMapper::new(text, PositionEncoding::Utf16);
        let offset = |line, character| u32::from(mapper.offset(pos(line, character)));
        // Beyond the end of a line: before its line break.
        assert_eq!(offset(0, 9), 2);
        // Inside `😀` (its second UTF-16 unit): its start.
        assert_eq!(offset(1, 1), 4);
        assert_eq!(offset(1, 2), 8);
        assert_eq!(offset(1, 3), 9);
        // The empty last line and lines beyond it: the end.
        assert_eq!(offset(2, 0), 10);
        assert_eq!(offset(2, 4), 10);
        assert_eq!(offset(7, 0), 10);
        let range = mapper.text_range(Range {
            start: pos(1, 2),
            end: pos(0, 0),
        });
        assert_eq!(range, TextRange::empty(TextSize::new(8)));
    }

    #[test]
    fn ranges_convert_both_ends() {
        let mapper = PositionMapper::new("x\n😀y", PositionEncoding::Utf16);
        let range = TextRange::new(TextSize::new(2), TextSize::new(7));
        assert_eq!(
            mapper.range(range),
            Range {
                start: pos(1, 0),
                end: pos(1, 3)
            }
        );
    }
}
