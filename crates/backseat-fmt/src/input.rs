//! The formatter's view of the input: the **elements** of the file (its non-trivia tokens and
//! comments) in source order, each with the number of line breaks in the whitespace before it.
//!
//! Whitespace itself is not an element. Decision 0008 regenerates all whitespace except for the
//! facts kept here: whether a line break and whether a blank line separate two elements.
//!
//! A token-sequence literal (decision 0016, §1) is **one** element of kind
//! [`SyntaxKind::TokenSequence`], from its `` `{ `` to its `` }` ``: its contents are not
//! elements of the enclosing code, and the formatter lays them out separately (`literal.rs`).

use std::ops::RangeInclusive;

use backseat_base::{FileId, TextRange, TextSize};
use backseat_syntax::{OperatorEnvironment, SyntaxElement, SyntaxKind, SyntaxNode};

/// The empty operator environment, for text that is parsed without operators: the contents of a
/// token-sequence literal until they are parsed with the module's operator set (decision 0032,
/// §17; task 10 of decision 0031, §20).
pub(crate) static NO_OPERATORS: OperatorEnvironment = OperatorEnvironment::new();

/// A non-trivia token, a comment or a token-sequence literal of the input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Element<'a> {
    /// The kind of the token, or [`SyntaxKind::TokenSequence`] for a literal.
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
    /// The file of the source text, for the diagnostics of the contents of literals.
    file: FileId,
    /// The source text.
    text: &'a str,
    /// The column at which the text starts: `0` for a file, the column after the `` `{ `` for
    /// the contents of a literal. It is added to the columns of the first line.
    first_column: usize,
    /// The elements in source order.
    elements: Vec<Element<'a>>,
    /// The offset of the end of the file.
    end: TextSize,
    /// The operators with which the text was parsed, which give the groups of a chain's
    /// operators (decision 0032, §17).
    environment: &'a OperatorEnvironment,
}

impl<'a> Input<'a> {
    /// Collects the elements of `text`, the source text of `file` whose lossless CST is rooted
    /// at `root` and was parsed with `environment`; the text starts at column `first_column`
    /// of its first line.
    pub(crate) fn new(
        file: FileId,
        text: &'a str,
        root: &SyntaxNode,
        first_column: usize,
        environment: &'a OperatorEnvironment,
    ) -> Self {
        let mut elements = Vec::new();
        let mut newlines = 0;
        // The tokens of a literal, the tokens of its splices included, are not elements of the
        // code around it.
        let in_literal = |node: Option<SyntaxNode>| {
            node.is_some_and(|node| {
                std::iter::successors(Some(node), SyntaxNode::parent)
                    .any(|ancestor| ancestor.kind() == SyntaxKind::TokenSequence)
            })
        };
        for element in root.descendants_with_tokens() {
            let (kind, range) = match &element {
                SyntaxElement::Node(node)
                    if node.kind() == SyntaxKind::TokenSequence && !in_literal(node.parent()) =>
                {
                    (node.kind(), node.text_range())
                }
                SyntaxElement::Token(token) if !in_literal(token.parent()) => {
                    (token.kind(), token.text_range())
                }
                // Other nodes, and the tokens and nested literals of literals.
                SyntaxElement::Node(_) | SyntaxElement::Token(_) => continue,
            };
            let token_text = text
                .get(usize::from(range.start())..usize::from(range.end()))
                .unwrap_or_default();
            if kind == SyntaxKind::Whitespace {
                newlines += token_text.matches('\n').count();
            } else {
                elements.push(Element {
                    kind,
                    range,
                    text: token_text,
                    newlines_before: newlines,
                });
                newlines = 0;
            }
        }
        Self {
            file,
            text,
            first_column,
            elements,
            end: root.text_range().end(),
            environment,
        }
    }

    /// The operators with which the text was parsed.
    pub(crate) const fn environment(&self) -> &'a OperatorEnvironment {
        self.environment
    }

    /// The file of the source text.
    pub(crate) const fn file(&self) -> FileId {
        self.file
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

    /// The element indices of the first and last element inside `range`, or `None` if it
    /// contains none.
    pub(crate) fn elements_in(&self, range: TextRange) -> Option<RangeInclusive<usize>> {
        let first = self
            .elements
            .partition_point(|element| element.range.start() < range.start());
        let last = self
            .elements
            .partition_point(|element| element.range.end() <= range.end())
            .checked_sub(1)?;
        (first <= last).then_some(first..=last)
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
        before.rfind('\n').map_or_else(
            || self.first_column + before.chars().count(),
            |newline| {
                before
                    .get(newline + 1..)
                    .unwrap_or_default()
                    .chars()
                    .count()
            },
        )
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
