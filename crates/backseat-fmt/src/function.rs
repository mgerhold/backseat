//! The layout of a declaration without errors, a function or a compile-time block (decision
//! 0008, §4–§6).
//!
//! The declaration is processed as its sequence of non-trivia tokens. Between two consecutive
//! tokens the layout chooses a separator from the token kinds and from the state of the open
//! argument lists; the comments between them are placed by [`Writer::gap`]. In a declaration
//! without errors, the tokens are its header (`function`, the name, `(`, `)`, `~>` and the
//! type, or `comptime`), `{`, the statements (`comptime let name = initializer;` and expression
//! statements `expression;`), at most one tail expression and the closing `}`. Expressions are
//! made of literals, names, `unit`, `comptime`, `(`, `,` and `)`, and token-sequence literals,
//! each of which is a single element ([`Literal`]), so every `(` after the `{` opens an
//! argument list, and every `;` ends a statement.

use std::ops::Range;

use backseat_syntax::SyntaxKind;

use crate::input::{Element, Input};
use crate::literal::Literal;
use crate::writer::{Gap, GapItem, Layout, Writer};

/// The maximum line width in columns (decision 0008, §6).
const MAX_WIDTH: usize = 100;

/// The indentation level of a function's header and closing `}`.
const FUNCTION_LEVEL: usize = 0;

/// The indentation level of a function's body contents.
const BODY_LEVEL: usize = FUNCTION_LEVEL + 1;

/// The continuation level of the header and of the tail expression outside argument lists.
const CONTINUATION_LEVEL: usize = BODY_LEVEL + 1;

/// An open argument list.
#[derive(Clone, Copy, Debug)]
struct ArgumentList {
    /// Whether the list has the split layout.
    split: bool,
    /// The indentation level of the line with the `(`; the arguments of a split list are one
    /// level deeper, and its `)` is at this level.
    level: usize,
    /// The level of continuation lines inside the list.
    continuation: usize,
}

/// Writes the declaration whose tokens and comments are the elements `first..=last` of the
/// input.
pub(crate) fn write_declaration(writer: &mut Writer<'_, '_>, first: usize, last: usize) {
    let input = writer.input();
    let tokens: Vec<usize> = (first..=last)
        .filter(|&index| {
            input
                .element(index)
                .is_some_and(|element| !element.is_comment())
        })
        .collect();
    let layout = FunctionLayout::new(input, tokens, writer.depth());
    layout.write(writer);
}

/// The non-trivia tokens of a declaration and the structure derived from them.
#[derive(Debug)]
struct FunctionLayout<'i, 'a> {
    /// The input.
    input: &'i Input<'a>,
    /// The element indices of the non-trivia tokens, in order.
    tokens: Vec<usize>,
    /// For each token position: the position of the matching `)` if the token is a `(`.
    closing: Vec<Option<usize>>,
    /// For each token position: the layout of the token-sequence literal at it, if any.
    literals: Vec<Option<Literal<'a>>>,
    /// The position of the `{` that opens the body.
    body_open: usize,
    /// The position of the last token, the `}` that closes the body.
    body_close: usize,
}

impl<'i, 'a> FunctionLayout<'i, 'a> {
    /// Derives the structure of the declaration with the non-trivia tokens `tokens`, inside
    /// `depth` token-sequence literals.
    fn new(input: &'i Input<'a>, tokens: Vec<usize>, depth: usize) -> Self {
        let literals = tokens
            .iter()
            .map(|&index| {
                input
                    .element(index)
                    .filter(|element| element.kind == SyntaxKind::TokenSequence)
                    .map(|element| Literal::new(input, element, depth))
            })
            .collect();
        let mut closing = vec![None; tokens.len()];
        let mut open = Vec::new();
        for (position, &index) in tokens.iter().enumerate() {
            let kind = input.element(index).map(|element| element.kind);
            if kind == Some(SyntaxKind::LParen) {
                open.push(position);
            } else if kind == Some(SyntaxKind::RParen)
                && let Some(slot) = open.pop().and_then(|start| closing.get_mut(start))
            {
                *slot = Some(position);
            }
        }
        let body_open = tokens
            .iter()
            .position(|&index| {
                input
                    .element(index)
                    .is_some_and(|element| element.kind == SyntaxKind::LBrace)
            })
            .unwrap_or(tokens.len());
        let body_close = tokens.len().saturating_sub(1);
        Self {
            input,
            tokens,
            closing,
            literals,
            body_open,
            body_close,
        }
    }

    /// The kind of the token at `position`.
    fn kind(&self, position: usize) -> Option<SyntaxKind> {
        self.tokens
            .get(position)
            .and_then(|&index| self.input.element(index))
            .map(|element| element.kind)
    }

    /// The comments between the tokens at `position` and `position + 1`.
    fn comments_after(&self, position: usize) -> Range<usize> {
        match (self.tokens.get(position), self.tokens.get(position + 1)) {
            (Some(&from), Some(&to)) => from + 1..to,
            (Some(_) | None, _) => 0..0,
        }
    }

    /// Writes the declaration.
    fn write(&self, writer: &mut Writer<'_, '_>) {
        let mut lists: Vec<ArgumentList> = Vec::new();
        for (position, &index) in self.tokens.iter().enumerate() {
            let Some(element) = self.input.element(index) else {
                continue;
            };
            if let Some(previous) = position.checked_sub(1) {
                let comments: Vec<GapItem> = self
                    .comments_after(previous)
                    .map(GapItem::Comment)
                    .collect();
                let gap = self.gap(previous, position, comments.is_empty(), lists.last());
                writer.gap(&comments, Some(element.newlines_before), false, &gap);
            }
            let in_body = position > self.body_open && position < self.body_close;
            if in_body && element.kind == SyntaxKind::LParen {
                lists.push(self.open_list(writer, position, lists.last()));
            }
            match self.literals.get(position) {
                Some(Some(literal)) => literal.write(writer),
                Some(None) | None => writer.text(element.text),
            }
            if in_body && element.kind == SyntaxKind::RParen {
                lists.pop();
            }
            // The trailing comma of a split list is added directly after its last argument.
            let closes_split_list = self.kind(position + 1) == Some(SyntaxKind::RParen)
                && position + 1 < self.body_close
                && lists.last().is_some_and(|list| list.split);
            if closes_split_list && !matches!(element.kind, SyntaxKind::Comma | SyntaxKind::LParen)
            {
                writer.text(",");
            }
        }
    }

    /// The layout of the gap between the tokens at `previous` and `position`; `no_comments`
    /// says that the gap has no comments, and `list` is the innermost open argument list.
    fn gap(
        &self,
        previous: usize,
        position: usize,
        no_comments: bool,
        list: Option<&ArgumentList>,
    ) -> Gap {
        let x = self.kind(previous);
        let y = self.kind(position);
        if position <= self.body_open {
            // The header (decision 0008, §4): `function name() ~> Type {` or `comptime {`.
            let tight = y == Some(SyntaxKind::LParen)
                || x == Some(SyntaxKind::LParen)
                || y == Some(SyntaxKind::RParen);
            let layout = if tight { Layout::Tight } else { Layout::Space };
            return Gap::continuation(layout, BODY_LEVEL);
        }
        if previous == self.body_open {
            if position == self.body_close {
                if no_comments {
                    // A truly empty body: `{ }`.
                    return Gap::continuation(Layout::Space, BODY_LEVEL);
                }
                return Gap::comment_only_body(FUNCTION_LEVEL, BODY_LEVEL);
            }
            return Gap::line_break(BODY_LEVEL, BODY_LEVEL, true, false);
        }
        if position == self.body_close {
            return Gap::line_break(FUNCTION_LEVEL, BODY_LEVEL, false, true);
        }
        if x == Some(SyntaxKind::Semicolon) {
            // The next statement or the tail expression starts its own line; a blank line in
            // the input is kept as one (decision 0008, §3 and §4, amended for #127). With
            // comments in the gap, the blank lines next to them are kept by the writer.
            let blank = no_comments
                && self
                    .tokens
                    .get(position)
                    .and_then(|&index| self.input.element(index))
                    .is_some_and(|element| element.newlines_before > 1);
            return Gap::between_statements(BODY_LEVEL, blank);
        }
        // Inside a statement or the tail expression (decision 0008, §4 and §6): one space
        // between `comptime`, `let`, the name, `=` and the initializer, nothing before `;`.
        let continuation = list.map_or(CONTINUATION_LEVEL, |list| list.continuation);
        let split = list.filter(|list| list.split);
        if matches!(
            y,
            Some(SyntaxKind::LParen | SyntaxKind::Comma | SyntaxKind::Semicolon)
        ) {
            Gap::continuation(Layout::Tight, continuation)
        } else if x == Some(SyntaxKind::LParen) {
            match split {
                Some(list) if y == Some(SyntaxKind::RParen) => {
                    Gap::line_break(list.level, list.level + 1, true, true)
                }
                Some(list) => Gap::line_break(list.level + 1, list.level + 1, true, false),
                None => Gap::continuation(Layout::Tight, continuation),
            }
        } else if y == Some(SyntaxKind::RParen) {
            split.map_or_else(
                || Gap::continuation(Layout::Tight, continuation),
                |list| Gap::line_break(list.level, list.level + 1, false, true),
            )
        } else if x == Some(SyntaxKind::Comma) {
            split.map_or_else(
                || Gap::continuation(Layout::Space, continuation),
                |list| Gap::line_break(list.level + 1, list.level + 1, false, false),
            )
        } else {
            Gap::continuation(Layout::Space, continuation)
        }
    }

    /// Chooses the layout of the argument list whose `(` is at `position` (decision 0008, §6),
    /// with the writer positioned where the `(` goes and `parent` the enclosing open list.
    fn open_list(
        &self,
        writer: &Writer<'_, '_>,
        position: usize,
        parent: Option<&ArgumentList>,
    ) -> ArgumentList {
        let continuation = parent.map_or(CONTINUATION_LEVEL, |list| list.continuation);
        let flat = ArgumentList {
            split: false,
            level: writer.line_level(),
            continuation,
        };
        if parent.is_some_and(|list| !list.split) {
            // A flat list cannot contain a line break.
            return flat;
        }
        let Some(close) = self.closing.get(position).copied().flatten() else {
            return flat;
        };
        let empty = close == position + 1;
        let (width, broken) = self.flat_width(position, close);
        let following = if broken {
            0
        } else {
            self.following_width(close)
        };
        let split = self.forces_split(position, close)
            || (!empty && writer.column() + width + following > MAX_WIDTH);
        if split {
            ArgumentList {
                split: true,
                level: writer.line_level(),
                continuation: writer.line_level() + 2,
            }
        } else {
            flat
        }
    }

    /// Whether the argument list from the `(` at `open` to the `)` at `close` must be split
    /// (decision 0008, §6, rules 1 and 2): it, or a list inside it, has a trailing comma written
    /// by the author or a comment directly after a `(` followed by an argument, or it contains a
    /// comment that forces a line break.
    fn forces_split(&self, open: usize, close: usize) -> bool {
        (open..=close).any(|position| {
            let kind = self.kind(position);
            let mut comments = self.comments_after(position);
            let comment_after_paren = kind == Some(SyntaxKind::LParen)
                && !comments.is_empty()
                && self.kind(position + 1) != Some(SyntaxKind::RParen);
            let trailing_comma = kind == Some(SyntaxKind::RParen)
                && position
                    .checked_sub(1)
                    .is_some_and(|before| self.kind(before) == Some(SyntaxKind::Comma));
            comment_after_paren
                || trailing_comma
                || (position < close && comments.any(|index| self.input.forces_line_break(index)))
        })
    }

    /// The width of the flat layout of the argument list from the `(` at `open` to the `)` at
    /// `close`, including the comments in it, each with one space on both sides, and whether a
    /// line break inside a token-sequence literal ends the measured text early: then the width
    /// is that of the text up to the first such line break (decision 0008, §6, amended for
    /// #204).
    fn flat_width(&self, open: usize, close: usize) -> (usize, bool) {
        let mut width = 0;
        for position in open..=close {
            if let Some(Some(literal)) = self.literals.get(position) {
                let (first_line, broken) = literal.first_line();
                width += first_line;
                if broken {
                    return (width, true);
                }
            } else {
                width += self
                    .tokens
                    .get(position)
                    .and_then(|&index| self.input.element(index))
                    .map_or(0, Element::width);
            }
            if position == close {
                break;
            }
            let comments = self.comments_after(position);
            width += if comments.is_empty() {
                usize::from(self.kind(position) == Some(SyntaxKind::Comma))
            } else {
                let count = comments.len();
                comments
                    .filter_map(|index| self.input.element(index))
                    .map(Element::width)
                    .sum::<usize>()
                    + count
                    + 1
            };
        }
        (width, false)
    }

    /// The width of the token that must follow the call whose argument list ends with the `)`
    /// at `close` on the same line: `,`, `(` or the `;` of a statement (or the `,` added before
    /// the `)` of a split enclosing list); nothing before the closing `}`.
    fn following_width(&self, close: usize) -> usize {
        usize::from(matches!(
            self.kind(close + 1),
            Some(
                SyntaxKind::Comma | SyntaxKind::LParen | SyntaxKind::RParen | SyntaxKind::Semicolon
            )
        ))
    }
}
