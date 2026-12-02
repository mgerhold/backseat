//! The formatter's view of the input: the **elements** of the file (its non-trivia tokens and
//! comments) in source order, each with the number of line breaks in the whitespace before it.
//!
//! Whitespace itself is not an element. Decision 0008 regenerates all whitespace except for the
//! facts kept here: whether a line break and whether a blank line separate two elements.

use backseat_base::{TextRange, TextSize};
use backseat_syntax::{SyntaxKind, SyntaxNode};

/// A non-trivia token or a comment of the input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Element<'a> {
    /// The kind of the token.
    pub(crate) kind: SyntaxKind,
    /// The byte range of the token.
    pub(crate) range: TextRange,
    /// The text of the token.
    pub(crate) text: &'a str,
    /// The number of line breaks (`\n`, which also ends every `\r\n`) in the whitespace between
    /// the previous element (or the start of the file) and this one: `0` if both are on the same
    /// line, `1` for a line break and `2` or more for a blank line.
    pub(crate) newlines_before: usize,
}

impl Element<'_> {
    /// The byte offset of the start of the token.
    pub(crate) fn start(&self) -> usize {
        usize::from(self.range.start())
    }

    /// Whether the element is a comment.
    pub(crate) const fn is_comment(&self) -> bool {
        matches!(
            self.kind,
            SyntaxKind::LineComment | SyntaxKind::BlockComment
        )
    }

    /// The width of the element's text in columns (Unicode scalar values).
    pub(crate) fn width(&self) -> usize {
        self.text.chars().count()
    }
}

/// The source text and its elements.
#[derive(Debug)]
pub(crate) struct Input<'a> {
    /// The source text.
    text: &'a str,
    /// The elements in source order.
    elements: Vec<Element<'a>>,
    /// The offset of the end of the file.
    end: TextSize,
}

impl<'a> Input<'a> {
    /// Collects the elements of `text`, whose lossless CST is rooted at `root`.
    pub(crate) fn new(text: &'a str, root: &SyntaxNode) -> Self {
        let mut elements = Vec::new();
        let mut newlines = 0;
        for token in root
            .descendants_with_tokens()
            .filter_map(backseat_syntax::SyntaxElement::into_token)
        {
            let range = token.text_range();
            let token_text = text
                .get(usize::from(range.start())..usize::from(range.end()))
                .unwrap_or_default();
            if token.kind() == SyntaxKind::Whitespace {
                newlines += token_text.matches('\n').count();
            } else {
                elements.push(Element {
                    kind: token.kind(),
                    range,
                    text: token_text,
                    newlines_before: newlines,
                });
                newlines = 0;
            }
        }
        Self {
            text,
            elements,
            end: root.text_range().end(),
        }
    }

    /// The offset of the end of the file.
    pub(crate) const fn end(&self) -> TextSize {
        self.end
    }

    /// The elements in source order.
    pub(crate) fn elements(&self) -> &[Element<'a>] {
        &self.elements
    }

    /// The element with index `index`, if there is one.
    pub(crate) fn element(&self, index: usize) -> Option<&Element<'a>> {
        self.elements.get(index)
    }

    /// The number of line breaks before the element with index `index`; `None` at the end of
    /// the file.
    pub(crate) fn newlines_before(&self, index: usize) -> Option<usize> {
        self.element(index).map(|element| element.newlines_before)
    }

    /// The text of `range`.
    pub(crate) fn slice(&self, range: TextRange) -> &'a str {
        self.text
            .get(usize::from(range.start())..usize::from(range.end()))
            .unwrap_or_default()
    }

    /// The column (in Unicode scalar values, starting at `0`) of the byte offset `offset` in the
    /// input.
    pub(crate) fn column(&self, offset: usize) -> usize {
        let before = self.text.get(..offset).unwrap_or_default();
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        before.get(line_start..).unwrap_or_default().chars().count()
    }

    /// Whether the comment with element index `index` forces a line break in the input
    /// (decision 0008, §5): it is a line comment, contains a line break, or a line break
    /// separates it from the element before or after it.
    pub(crate) fn forces_line_break(&self, index: usize) -> bool {
        self.element(index).is_some_and(|comment| {
            comment.kind == SyntaxKind::LineComment
                || comment.text.contains('\n')
                || comment.newlines_before > 0
        }) || self
            .newlines_before(index + 1)
            .is_some_and(|newlines| newlines > 0)
    }
}
