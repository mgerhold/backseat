//! The layout of a declaration without errors: a function, an extern declaration or a
//! compile-time block (decision 0008, §4–§6, amended by decision 0017, §9).
//!
//! The declaration is processed as its sequence of non-trivia tokens. Between two consecutive
//! tokens the layout chooses a separator from the token kinds and from the innermost open
//! **context**, a block or a parenthesized list; the comments between them are placed by
//! [`Writer::gap`]. In a declaration without errors, the tokens are its header (`function`,
//! the name, the parameter list, `~>` and the type; `unsafe extern function` followed by the
//! same and `;`; or `comptime`), then, except for an extern declaration, `{`, the statements
//! (`comptime let name = initializer;` and expression statements `expression;`), at most one
//! tail expression and the closing `}`. Expressions are made of literals, names, `unit`,
//! `comptime`, unsafe blocks `unsafe { … }`, `(`, `,` and `)`, and token-sequence literals, each
//! of which is a single element ([`Literal`]). So the `(` in the header opens the parameter
//! list, every `(` after the body's `{` opens an argument list, every other `{` opens an unsafe
//! block, and every `;` in a block ends a statement.

use std::ops::Range;

use backseat_syntax::SyntaxKind;

use crate::input::{Element, Input};
use crate::literal::Literal;
use crate::writer::{Gap, GapItem, Layout, Writer};

/// The maximum line width in columns (decision 0008, §6).
const MAX_WIDTH: usize = 100;

/// The indentation level of a declaration's header and closing `}`.
const FUNCTION_LEVEL: usize = 0;

/// The indentation level of a function's body contents, and the continuation level of the
/// header.
const BODY_LEVEL: usize = FUNCTION_LEVEL + 1;

/// An open parenthesized list: the parameter list of the header or an argument list.
#[derive(Clone, Copy, Debug)]
struct List {
    /// Whether the list has the split layout.
    split: bool,
    /// The indentation level of the line with the `(`; the items of a split list are one level
    /// deeper, and its `)` is at this level.
    level: usize,
    /// The level of continuation lines inside the list.
    continuation: usize,
}

/// An open block: the body of a function or of a compile-time block, or an unsafe block.
#[derive(Clone, Copy, Debug)]
struct Block {
    /// The indentation level of the block's `}`.
    outer: usize,
    /// The indentation level of the block's contents, one deeper than `outer`.
    level: usize,
}

/// An open context of the layout.
#[derive(Clone, Copy, Debug)]
enum Context {
    /// A block.
    Block(Block),
    /// A parenthesized list.
    List(List),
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
    /// For each token position: the position of the matching `)` or `}` if the token is a `(`
    /// or a `{`.
    closing: Vec<Option<usize>>,
    /// For each token position: the layout of the token-sequence literal at it, if any.
    literals: Vec<Option<Literal<'a>>>,
    /// The position of the `{` that opens the body, or the number of tokens for an extern
    /// declaration, which has no body.
    body_open: usize,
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
            if matches!(kind, Some(SyntaxKind::LParen | SyntaxKind::LBrace)) {
                open.push(position);
            } else if matches!(kind, Some(SyntaxKind::RParen | SyntaxKind::RBrace))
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
        Self {
            input,
            tokens,
            closing,
            literals,
            body_open,
        }
    }

    /// The element of the token at `position`.
    fn element(&self, position: usize) -> Option<&Element<'a>> {
        self.tokens
            .get(position)
            .and_then(|&index| self.input.element(index))
    }

    /// The kind of the token at `position`.
    fn kind(&self, position: usize) -> Option<SyntaxKind> {
        self.element(position).map(|element| element.kind)
    }

    /// Whether the token at `position` is the `:` of a parameter.
    fn is_colon(&self, position: usize) -> bool {
        self.element(position)
            .is_some_and(|element| element.kind == SyntaxKind::Punct && element.text == ":")
    }

    /// The comments between the tokens at `position` and `position + 1`.
    fn comments_after(&self, position: usize) -> Range<usize> {
        match (self.tokens.get(position), self.tokens.get(position + 1)) {
            (Some(&from), Some(&to)) => from + 1..to,
            (Some(_) | None, _) => 0..0,
        }
    }

    /// Whether the unsafe block whose `{` is at `open` is truly empty: no token and no comment
    /// between its braces.
    fn is_empty_block(&self, open: usize) -> bool {
        self.closing.get(open).copied().flatten() == Some(open + 1)
            && self.comments_after(open).is_empty()
    }

    /// Writes the declaration.
    fn write(&self, writer: &mut Writer<'_, '_>) {
        let mut contexts: Vec<Context> = Vec::new();
        // The indentation level of the line with the last `unsafe` of an unsafe block.
        let mut unsafe_level = 0;
        for (position, &index) in self.tokens.iter().enumerate() {
            let Some(element) = self.input.element(index) else {
                continue;
            };
            if let Some(previous) = position.checked_sub(1) {
                let comments: Vec<GapItem> = self
                    .comments_after(previous)
                    .map(GapItem::Comment)
                    .collect();
                let gap = self.gap(previous, position, comments.is_empty(), contexts.last());
                writer.gap(&comments, Some(element.newlines_before), false, &gap);
            }
            if element.kind == SyntaxKind::LParen {
                let list = self.open_list(writer, position, contexts.last());
                contexts.push(Context::List(list));
            } else if element.kind == SyntaxKind::LBrace {
                // The body is one level deeper than the declaration, also when the header
                // has continuation lines; an unsafe block is one level deeper than the line
                // on which its `unsafe` stands (decision 0017, §9).
                let outer = if position == self.body_open {
                    FUNCTION_LEVEL
                } else {
                    unsafe_level
                };
                contexts.push(Context::Block(Block {
                    outer,
                    level: outer + 1,
                }));
            } else if element.kind == SyntaxKind::UnsafeKw {
                unsafe_level = writer.line_level();
            }
            match self.literals.get(position) {
                Some(Some(literal)) => literal.write(writer),
                Some(None) | None => writer.text(element.text),
            }
            if matches!(element.kind, SyntaxKind::RParen | SyntaxKind::RBrace) {
                contexts.pop();
            }
            // The trailing comma of a split list is added directly after its last item.
            let closes_split_list = self.kind(position + 1) == Some(SyntaxKind::RParen)
                && matches!(contexts.last(), Some(Context::List(list)) if list.split);
            if closes_split_list && !matches!(element.kind, SyntaxKind::Comma | SyntaxKind::LParen)
            {
                writer.text(",");
            }
        }
    }

    /// The layout of the gap between the tokens at `previous` and `position`; `no_comments`
    /// says that the gap has no comments, and `context` is the innermost open context.
    fn gap(
        &self,
        previous: usize,
        position: usize,
        no_comments: bool,
        context: Option<&Context>,
    ) -> Gap {
        let x = self.kind(previous);
        let y = self.kind(position);
        if let Some(Context::Block(block)) = context {
            if x == Some(SyntaxKind::LBrace) {
                if y == Some(SyntaxKind::RBrace) {
                    if no_comments {
                        // A truly empty block: `{ }`.
                        return Gap::continuation(Layout::Space, block.level);
                    }
                    return Gap::comment_only_body(block.outer, block.level);
                }
                return Gap::line_break(block.level, block.level, true, false);
            }
            if y == Some(SyntaxKind::RBrace) {
                return Gap::line_break(block.outer, block.level, false, true);
            }
            if x == Some(SyntaxKind::Semicolon) {
                // The next statement or the tail expression starts its own line; a blank line
                // in the input is kept as one (decision 0008, §3 and §4, amended for #127). With
                // comments in the gap, the blank lines next to them are kept by the writer.
                let blank = no_comments
                    && self
                        .element(position)
                        .is_some_and(|element| element.newlines_before > 1);
                return Gap::between_statements(block.level, blank);
            }
        }
        // Inside the header, a statement or the tail expression (decision 0008, §4 and §6):
        // one space between `function`, the name, `~>`, the type and `{`, and between
        // `comptime`, `let`, the name, `=` and the initializer; nothing around `(` and `)` of a
        // flat list and before `:`, `,` and `;`.
        let (continuation, split) = match context {
            None => (BODY_LEVEL, None),
            Some(Context::Block(block)) => (block.level + 1, None),
            Some(Context::List(list)) => (list.continuation, Some(list).filter(|list| list.split)),
        };
        if matches!(
            y,
            Some(SyntaxKind::LParen | SyntaxKind::Comma | SyntaxKind::Semicolon)
        ) || self.is_colon(position)
        {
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

    /// Chooses the layout of the list whose `(` is at `position` (decision 0008, §6, amended by
    /// decision 0017, §9), with the writer positioned where the `(` goes and `parent` the
    /// innermost open context.
    fn open_list(
        &self,
        writer: &Writer<'_, '_>,
        position: usize,
        parent: Option<&Context>,
    ) -> List {
        let continuation = match parent {
            None => BODY_LEVEL,
            Some(Context::Block(block)) => block.level + 1,
            Some(Context::List(list)) => list.continuation,
        };
        let flat = List {
            split: false,
            level: writer.line_level(),
            continuation,
        };
        if matches!(parent, Some(Context::List(list)) if !list.split) {
            // A flat list cannot contain a line break.
            return flat;
        }
        let Some(close) = self.closing.get(position).copied().flatten() else {
            return flat;
        };
        let empty = close == position + 1;
        if empty && position < self.body_open {
            // An empty parameter list is never split; comments in it stay in continuation
            // positions, as in the header of decision 0008, §4 (decision 0017, §9).
            return flat;
        }
        let (width, broken) = self.flat_width(position, close);
        let following = if broken {
            0
        } else if position < self.body_open {
            self.header_rest_width(close)
        } else {
            self.following_width(close)
        };
        let split = self.forces_split(position, close)
            || (!empty && writer.column() + width + following > MAX_WIDTH);
        if split {
            List {
                split: true,
                level: writer.line_level(),
                continuation: writer.line_level() + 2,
            }
        } else {
            flat
        }
    }

    /// Whether the list from the `(` at `open` to the `)` at `close` must be split (decision
    /// 0008, §6, rules 1 and 2): it, or a list inside it, has a trailing comma written by the
    /// author or a comment directly after a `(` followed by an item, or it contains a comment
    /// that forces a line break. The contents of an unsafe block, from its `{` to its `}`, are
    /// laid out on their own lines and do not count (decision 0017, §9).
    fn forces_split(&self, open: usize, close: usize) -> bool {
        let mut position = open;
        while position <= close {
            let kind = self.kind(position);
            if kind == Some(SyntaxKind::LBrace)
                && let Some(block_close) = self.closing.get(position).copied().flatten()
            {
                position = block_close;
                continue;
            }
            let mut comments = self.comments_after(position);
            let comment_after_paren = kind == Some(SyntaxKind::LParen)
                && !comments.is_empty()
                && self.kind(position + 1) != Some(SyntaxKind::RParen);
            let trailing_comma = kind == Some(SyntaxKind::RParen)
                && position
                    .checked_sub(1)
                    .is_some_and(|before| self.kind(before) == Some(SyntaxKind::Comma));
            if comment_after_paren
                || trailing_comma
                || (position < close && comments.any(|index| self.input.forces_line_break(index)))
            {
                return true;
            }
            position += 1;
        }
        false
    }

    /// The width of the flat layout of the list from the `(` at `open` to the `)` at `close`,
    /// including the comments in it, each with one space on both sides, and whether a line
    /// break inside a token-sequence literal or an unsafe block ends the measured text early:
    /// then the width is that of the text up to the first such line break (decision 0008, §6,
    /// amended for #204 and by decision 0017, §9).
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
                width += self.element(position).map_or(0, Element::width);
            }
            let kind = self.kind(position);
            let empty_block = kind == Some(SyntaxKind::LBrace) && self.is_empty_block(position);
            if kind == Some(SyntaxKind::LBrace) && !empty_block {
                // `unsafe {` ends its line.
                return (width, true);
            }
            if position == close {
                break;
            }
            let comments = self.comments_after(position);
            width += if comments.is_empty() {
                // The spaces after `,`, after `:` of a parameter, after `unsafe` and between the
                // braces of `unsafe { }`.
                usize::from(
                    matches!(kind, Some(SyntaxKind::Comma | SyntaxKind::UnsafeKw))
                        || self.is_colon(position)
                        || empty_block,
                )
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
    /// the `)` of a split enclosing list); nothing before a closing `}`.
    fn following_width(&self, close: usize) -> usize {
        usize::from(matches!(
            self.kind(close + 1),
            Some(
                SyntaxKind::Comma | SyntaxKind::LParen | SyntaxKind::RParen | SyntaxKind::Semicolon
            )
        ))
    }

    /// The width of the rest of a header after the `)` of its parameter list at `close`, up to
    /// and including its `{` or `;`: ` ~> Type {` or ` ~> Type;` (decision 0017, §9), with the
    /// comments in it, each with one space before it. A comment that forces a line break ends
    /// the header's first line, so the measured text ends before it.
    fn header_rest_width(&self, close: usize) -> usize {
        let end = self.body_open.min(self.tokens.len().saturating_sub(1));
        let mut width = 0;
        for position in close..end {
            let comments = self.comments_after(position);
            if comments
                .clone()
                .any(|index| self.input.forces_line_break(index))
            {
                break;
            }
            let no_comments = comments.is_empty();
            width += comments
                .filter_map(|index| self.input.element(index))
                .map(|comment| comment.width() + 1)
                .sum::<usize>();
            if let Some(element) = self.element(position + 1) {
                let space = !no_comments || element.kind != SyntaxKind::Semicolon;
                width += element.width() + usize::from(space);
            }
        }
        width
    }
}
