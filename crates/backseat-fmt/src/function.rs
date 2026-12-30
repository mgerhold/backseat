//! The layout of a declaration or member without errors: a function, an extern declaration, a
//! compile-time block, an initialization (laid out like a compile-time block, decision 0026,
//! §15), a class or a field (decision 0008, §4–§6, amended by decision 0017, §9,
//! and decision 0020, §12).
//!
//! The declaration is processed as its sequence of non-trivia tokens. Between two consecutive
//! tokens the layout chooses a separator from the token kinds and from the innermost open
//! **context**, a block, a parenthesized list or a splice; the comments between them are placed
//! by [`Writer::gap`]. A token-sequence literal is a single element ([`Literal`]), and the body
//! of a class, from its `{` to its `}`, is a single **unit** whose members are laid out by
//! [`class`], one level deeper than the line on which its `class` stands. The
//! roles of the other delimiters come from the CST: the `(` of the parameter list, the `(` of a
//! call in a type position of the header, the `(` of any other call, the `(` of parentheses
//! (decision 0032, §11), the `{` of the body, the `{` of an unsafe block and the `$(` of a
//! splice (decision 0021, §15); every `;` in a block ends a statement. So do the roles of the
//! operator runs, infix or prefix, and the **outermost operator chains**, which break before
//! the operators of their loosest group when they do not fit (decision 0032, §17).

use std::ops::Range;

use backseat_syntax::{Associativity, GroupOrder, OperatorEnvironment, SyntaxKind, SyntaxNode};

use crate::class::{self, Braces};
use crate::input::{Element, Input};
use crate::literal::Literal;
use crate::plan::{self, Declaration, Item};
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

/// An open splice `$(…)` (decision 0021, §15): never split, and a call inside it may split.
#[derive(Clone, Copy, Debug)]
struct Splice {
    /// The level of continuation lines inside the splice.
    continuation: usize,
}

/// Open parentheses `(…)` around an expression (decision 0032, §17): never split, with no space
/// inside; the positions inside are continuation positions.
#[derive(Clone, Copy, Debug)]
struct Paren {
    /// The level of continuation lines inside the parentheses.
    continuation: usize,
}

/// An outermost operator chain with the broken layout (decision 0032, §17), from its first to
/// its last position.
#[derive(Clone, Copy, Debug)]
struct BrokenChain {
    /// The position of the chain's last token.
    last: usize,
    /// The level of the lines that start with an operator of the chain's loosest group.
    level: usize,
}

/// An open context of the layout.
#[derive(Clone, Copy, Debug)]
enum Context {
    /// A block.
    Block(Block),
    /// A parenthesized list.
    List(List),
    /// A splice.
    Splice(Splice),
    /// Parentheses around an expression.
    Paren(Paren),
    /// A broken operator chain.
    Chain(BrokenChain),
}

impl Context {
    /// The level of continuation lines in the context; in a broken chain, one level deeper
    /// than its operator lines.
    const fn continuation(self) -> usize {
        match self {
            Self::Block(block) => block.level + 1,
            Self::List(list) => list.continuation,
            Self::Splice(splice) => splice.continuation,
            Self::Paren(paren) => paren.continuation,
            Self::Chain(chain) => chain.level + 1,
        }
    }

    /// Whether the context leaves the layout of the contexts around it unchanged for lists and
    /// chains inside it: a splice or parentheses.
    const fn is_transparent(self) -> bool {
        matches!(self, Self::Splice(_) | Self::Paren(_))
    }
}

/// An outermost operator chain of the declaration (decision 0032, §17): the tree of operator
/// applications at the top of an expression, below a `comptime` and through prefix operators,
/// not inside parentheses.
#[derive(Clone, Debug)]
struct Chain {
    /// The position of the chain's last token.
    last: usize,
    /// The positions of the operators of the chain's loosest group on its spine, before which
    /// the broken layout breaks.
    breaks: Vec<usize>,
}

/// The role of a parenthesized list, from the CST.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ListRole {
    /// The parameter list of a header: split by the width of the header line (decision 0017,
    /// §9).
    Parameters,
    /// The argument list of a call in a type position of a header: split only when a trailing
    /// comma or a comment forces it (decision 0020, §12).
    HeaderType,
    /// Any other argument list: split by the width (decision 0008, §6).
    Arguments,
    /// The `(` of parentheses around an expression (decision 0032, §11): never split.
    Paren,
}

/// A position of the layout: a non-trivia token, a token-sequence literal or the body of a
/// class, from its `{` to its `}`.
#[derive(Clone, Debug)]
struct Unit {
    /// The element index of the first token.
    first: usize,
    /// The element index of the last token.
    last: usize,
    /// The kind of the token, [`SyntaxKind::TokenSequence`] for a literal or
    /// [`SyntaxKind::ClassBody`] for the body of a class.
    kind: SyntaxKind,
    /// The class body node of a class body.
    body: Option<SyntaxNode>,
}

/// Writes the declaration or member `declaration`.
pub(crate) fn write_declaration(writer: &mut Writer<'_, '_>, declaration: &Declaration) {
    if crate::grammar::handles(declaration) {
        crate::grammar::write(writer, declaration);
        return;
    }
    let layout = FunctionLayout::new(writer.input(), declaration, writer.depth());
    layout.write(writer);
}

/// The non-trivia tokens of a declaration and the structure derived from them.
#[derive(Debug)]
struct FunctionLayout<'i, 'a, 'd> {
    /// The input.
    input: &'i Input<'a>,
    /// The declaration.
    declaration: &'d Declaration,
    /// The positions of the declaration, in order.
    tokens: Vec<Unit>,
    /// For each position: the position of the matching `)` or `}` if the token is a `(`, a
    /// `$(` or a `{`.
    closing: Vec<Option<usize>>,
    /// For each position: the layout of the token-sequence literal at it, if any.
    literals: Vec<Option<Literal<'a>>>,
    /// For each position: the role of the list whose `(` it is, if any.
    lists: Vec<Option<ListRole>>,
    /// For each position: whether it is a prefix operator (decision 0032, §17).
    prefix: Vec<bool>,
    /// For each position: the outermost operator chain that starts at it, if any.
    chains: Vec<Option<Chain>>,
    /// The position of the `{` that opens the body of a function or compile-time block, or the
    /// number of positions for a declaration without one.
    body_open: usize,
}

impl<'i, 'a, 'd> FunctionLayout<'i, 'a, 'd> {
    /// Derives the structure of `declaration`, inside `depth` token-sequence literals.
    fn new(input: &'i Input<'a>, declaration: &'d Declaration, depth: usize) -> Self {
        let node = &declaration.node;
        // The bodies of classes in the declaration, outside other class bodies and literals.
        let bodies: Vec<(usize, usize, SyntaxNode)> = node
            .descendants()
            .filter(|body| body.kind() == SyntaxKind::ClassBody)
            .filter(|body| {
                !body
                    .ancestors()
                    .skip(1)
                    .take_while(|ancestor| ancestor != node)
                    .any(|ancestor| {
                        matches!(
                            ancestor.kind(),
                            SyntaxKind::ClassBody | SyntaxKind::TokenSequence
                        )
                    })
            })
            .filter_map(|body| {
                let range = input.elements_in(body.text_range())?;
                Some((*range.start(), *range.end(), body))
            })
            .collect();
        let mut tokens = Vec::new();
        let mut index = *declaration.elements.start();
        while index <= *declaration.elements.end() {
            let Some(element) = input.element(index) else {
                break;
            };
            if let Some((first, last, body)) = bodies.iter().find(|(first, ..)| *first == index) {
                tokens.push(Unit {
                    first: *first,
                    last: *last,
                    kind: SyntaxKind::ClassBody,
                    body: Some(body.clone()),
                });
                index = last + 1;
                continue;
            }
            if !element.is_comment() {
                tokens.push(Unit {
                    first: index,
                    last: index,
                    kind: element.kind,
                    body: None,
                });
            }
            index += 1;
        }
        let literals = tokens
            .iter()
            .map(|unit| {
                input
                    .element(unit.first)
                    .filter(|_| unit.kind == SyntaxKind::TokenSequence)
                    .map(|element| Literal::new(input, element, depth))
            })
            .collect();
        let mut closing = vec![None; tokens.len()];
        let mut open = Vec::new();
        for (position, unit) in tokens.iter().enumerate() {
            if matches!(
                unit.kind,
                SyntaxKind::LParen | SyntaxKind::LBrace | SyntaxKind::SpliceOpen
            ) {
                open.push(position);
            } else if matches!(unit.kind, SyntaxKind::RParen | SyntaxKind::RBrace)
                && let Some(slot) = open.pop().and_then(|start| closing.get_mut(start))
            {
                *slot = Some(position);
            }
        }
        let (lists, body_open) = roles(input, node, &tokens);
        let prefix = operator_roles(input, node, &tokens);
        let chains = chains(input, node, &tokens);
        Self {
            input,
            declaration,
            tokens,
            closing,
            literals,
            lists,
            prefix,
            chains,
            body_open,
        }
    }

    /// The element of the token at `position` (the first token of a unit).
    fn element(&self, position: usize) -> Option<&Element<'a>> {
        self.tokens
            .get(position)
            .and_then(|unit| self.input.element(unit.first))
    }

    /// The kind of the token at `position`.
    fn kind(&self, position: usize) -> Option<SyntaxKind> {
        self.tokens.get(position).map(|unit| unit.kind)
    }

    /// Whether the token at `position` is the `(` of parentheses around an expression.
    fn is_paren(&self, position: usize) -> bool {
        self.lists.get(position).copied().flatten() == Some(ListRole::Paren)
    }

    /// Whether the token at `position` is the `(` of a list: a parameter or argument list.
    fn is_list(&self, position: usize) -> bool {
        self.kind(position) == Some(SyntaxKind::LParen) && !self.is_paren(position)
    }

    /// Whether the token at `position` is a prefix operator.
    fn is_prefix(&self, position: usize) -> bool {
        self.prefix.get(position).copied().unwrap_or(false)
    }

    /// Whether the flat layout puts no space after the prefix operator at `previous`: it is
    /// attached to its operand, except that a space keeps two runs apart (`- -x`).
    fn attached(&self, previous: usize, position: usize) -> bool {
        self.is_prefix(previous) && self.kind(position) != Some(SyntaxKind::Punct)
    }

    /// Whether the token at `position` is the `:` of a parameter.
    fn is_colon(&self, position: usize) -> bool {
        self.element(position)
            .is_some_and(|element| element.kind == SyntaxKind::Punct && element.text == ":")
    }

    /// Whether the token at `position` is the marker `#` of a marked path in a literal's
    /// contents (decision 0035-hygiene-bound-names, §2): the marked path is written as one
    /// unit, `#helper`, `#shapes::Point`.
    fn is_marker(&self, position: usize) -> bool {
        self.element(position)
            .is_some_and(|element| element.kind == SyntaxKind::Punct && element.text == "#")
    }

    /// The comments between the tokens at `position` and `position + 1`.
    fn comments_after(&self, position: usize) -> Range<usize> {
        match (self.tokens.get(position), self.tokens.get(position + 1)) {
            (Some(from), Some(to)) => from.last + 1..to.first,
            (Some(_) | None, _) => 0..0,
        }
    }

    /// Whether the class body at `position` is truly empty: no member and no comment between
    /// its braces.
    fn is_empty_class(&self, position: usize) -> bool {
        self.tokens
            .get(position)
            .is_some_and(|unit| unit.last == unit.first + 1)
    }

    /// The width of the first output line of the unit at `position` that is a token-sequence
    /// literal or a class body, and whether a line break follows it inside the unit; `None` for
    /// other positions.
    fn unit_first_line(&self, position: usize) -> Option<(usize, bool)> {
        if let Some(Some(literal)) = self.literals.get(position) {
            return Some(literal.first_line());
        }
        (self.kind(position) == Some(SyntaxKind::ClassBody)).then(|| {
            if self.is_empty_class(position) {
                // `{ }`.
                (3, false)
            } else {
                // `{`.
                (1, true)
            }
        })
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
        // For each position: the level of its line if it is an operator before which a broken
        // chain breaks.
        let mut breaks: Vec<Option<usize>> = vec![None; self.tokens.len()];
        // The indentation level of the line with the last `unsafe` of an unsafe block.
        let mut unsafe_level = 0;
        // The indentation level of the line with the last `class` of a class body.
        let mut class_level = 0;
        for (position, unit) in self.tokens.iter().enumerate() {
            let Some(element) = self.input.element(unit.first) else {
                continue;
            };
            if let Some(previous) = position.checked_sub(1) {
                let comments: Vec<GapItem> = self
                    .comments_after(previous)
                    .map(GapItem::Comment)
                    .collect();
                let gap = self.gap(
                    previous,
                    position,
                    comments.is_empty(),
                    contexts.last(),
                    &breaks,
                );
                writer.gap(&comments, Some(element.newlines_before), false, &gap);
            }
            if let Some(Some(chain)) = self.chains.get(position)
                && let Some(broken) = self.open_chain(writer, position, chain, &contexts)
            {
                for &operator in &chain.breaks {
                    if let Some(slot) = breaks.get_mut(operator) {
                        *slot = Some(broken.level);
                    }
                }
                contexts.push(Context::Chain(broken));
            }
            if self.is_paren(position) {
                let continuation = contexts
                    .last()
                    .map_or(BODY_LEVEL, |context| context.continuation());
                contexts.push(Context::Paren(Paren { continuation }));
            } else if unit.kind == SyntaxKind::LParen {
                let list = self.open_list(writer, position, &contexts);
                contexts.push(Context::List(list));
            } else if unit.kind == SyntaxKind::SpliceOpen {
                let continuation = contexts
                    .last()
                    .map_or(BODY_LEVEL, |context| context.continuation());
                contexts.push(Context::Splice(Splice { continuation }));
            } else if unit.kind == SyntaxKind::LBrace {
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
            } else if unit.kind == SyntaxKind::UnsafeKw {
                unsafe_level = writer.line_level();
            } else if unit.kind == SyntaxKind::ClassKw {
                class_level = writer.line_level();
            }
            match (self.literals.get(position), &unit.body) {
                (Some(Some(literal)), _) => literal.write(writer),
                (_, Some(body)) => self.write_class_body(writer, unit, body, class_level),
                _ => writer.text(element.text),
            }
            if matches!(unit.kind, SyntaxKind::RParen | SyntaxKind::RBrace) {
                contexts.pop();
            }
            while matches!(contexts.last(), Some(Context::Chain(chain)) if chain.last == position) {
                contexts.pop();
            }
            // The trailing comma of a split list is added directly after its last item.
            let closes_split_list = self.kind(position + 1) == Some(SyntaxKind::RParen)
                && matches!(contexts.last(), Some(Context::List(list)) if list.split);
            if closes_split_list && !matches!(unit.kind, SyntaxKind::Comma | SyntaxKind::LParen) {
                writer.text(",");
            }
        }
    }

    /// Writes the class body `body`, the unit `unit`, whose `class` stands on a line at
    /// indentation level `class_level`. The members of the declaration's own class were planned
    /// with the diagnostics of the file; those of an anonymous class, inside a declaration
    /// without errors, are planned here.
    fn write_class_body(
        &self,
        writer: &mut Writer<'_, '_>,
        unit: &Unit,
        body: &SyntaxNode,
        class_level: usize,
    ) {
        let braces = Braces {
            close: unit.last,
            level: class_level,
        };
        if body.parent().as_ref() == Some(&self.declaration.node) {
            class::write_body(writer, unit.first, &self.declaration.members, braces);
        } else {
            let items: Vec<Item> = plan::plan_members(self.input, body, &[]);
            class::write_body(writer, unit.first, &items, braces);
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
        breaks: &[Option<usize>],
    ) -> Gap {
        let x = self.kind(previous);
        let y = self.kind(position);
        // An operator of the loosest group of a broken chain starts its line (decision 0032,
        // §17).
        if let Some(Some(level)) = breaks.get(position) {
            return Gap::chain_break(*level);
        }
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
        // Attributes (decision 0036, §15): `[[path]]` without spaces, each on its own line at the
        // declaration's level; a comment between the brackets is in a continuation position.
        let bracket = |position: usize, text: &str| {
            self.element(position)
                .is_some_and(|element| element.kind == SyntaxKind::Punct && element.text == text)
        };
        if bracket(previous, "]") && !bracket(position, "]") {
            return Gap::after_attribute(FUNCTION_LEVEL);
        }
        if bracket(previous, "[") || bracket(position, "]") {
            return Gap::continuation(
                Layout::Tight,
                context.map_or(BODY_LEVEL, |context| context.continuation()),
            );
        }
        // Inside the header, a statement or the tail expression (decision 0008, §4 and §6):
        // one space between `function`, the name, `~>`, the type and `{`, and between
        // `comptime`, `let`, the name, `=` and the initializer; nothing around `(` and `)` of a
        // flat list and before `:`, `,` and `;`; nothing around `::` (decision 0020, §12) and
        // inside the `$(` and `)` of a splice (decision 0021, §15); nothing after the marker `#`
        // of a marked path (decision 0035, §2).
        let continuation = context.map_or(BODY_LEVEL, |context| context.continuation());
        let split = match context {
            Some(Context::List(list)) if list.split => Some(list),
            Some(
                Context::List(_)
                | Context::Block(_)
                | Context::Splice(_)
                | Context::Paren(_)
                | Context::Chain(_),
            )
            | None => None,
        };
        let closes_splice =
            y == Some(SyntaxKind::RParen) && matches!(context, Some(Context::Splice(_)));
        // Infix operators have a space on both sides, prefix operators are attached to their
        // operand (decision 0032, §17), and parentheses are not attached to what precedes them.
        if matches!(y, Some(SyntaxKind::Comma | SyntaxKind::Semicolon))
            || self.is_list(position)
            || self.attached(previous, position)
            || self.is_colon(position)
            || matches!(x, Some(SyntaxKind::SpliceOpen | SyntaxKind::ColonColon))
            || y == Some(SyntaxKind::ColonColon)
            || self.is_marker(previous)
            || closes_splice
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
    /// decision 0017, §9, and decision 0020, §12), with the writer positioned where the `(`
    /// goes and `contexts` the open contexts.
    fn open_list(&self, writer: &Writer<'_, '_>, position: usize, contexts: &[Context]) -> List {
        let continuation = contexts
            .last()
            .map_or(BODY_LEVEL, |context| context.continuation());
        let flat = List {
            split: false,
            level: writer.line_level(),
            continuation,
        };
        // A flat list cannot contain a line break, also not inside a splice or parentheses in
        // it.
        let enclosing = contexts
            .iter()
            .rev()
            .find(|context| !context.is_transparent());
        if matches!(enclosing, Some(Context::List(list)) if !list.split) {
            return flat;
        }
        let Some(close) = self.closing.get(position).copied().flatten() else {
            return flat;
        };
        let empty = close == position + 1;
        let role = self
            .lists
            .get(position)
            .copied()
            .flatten()
            .unwrap_or(ListRole::Arguments);
        let split = match role {
            // Parentheses are not lists; the caller does not open them as one.
            ListRole::Paren => false,
            // An empty parameter list is never split; comments in it stay in continuation
            // positions, as in the header of decision 0008, §4 (decision 0017, §9).
            ListRole::Parameters if empty => false,
            // A header is never split because of the width (decision 0020, §12).
            ListRole::HeaderType => self.forces_split(position, close),
            ListRole::Parameters | ListRole::Arguments => {
                let (width, broken) = self.flat_width(position, close);
                let following = if broken {
                    0
                } else if role == ListRole::Parameters {
                    self.header_rest_width(close)
                } else {
                    self.following_width(close)
                };
                self.forces_split(position, close)
                    || (!empty && writer.column() + width + following > MAX_WIDTH)
            }
        };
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
            let comment_after_paren = self.is_list(position)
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
            if let Some((first_line, broken)) = self.unit_first_line(position) {
                width += first_line;
                if broken {
                    return (width, true);
                }
            } else {
                width += self.element(position).map_or(0, Element::width);
            }
            let kind = self.kind(position);
            // A list inside that must be split ends its line after its `(`.
            if position > open
                && self.is_list(position)
                && let Some(list_close) = self.closing.get(position).copied().flatten()
                && self.forces_split(position, list_close)
            {
                return (width, true);
            }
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
                // The space that the flat layout puts into the gap, such as after `,`, after `:`
                // of a parameter, after `comptime`, `unsafe` and `class`, and between the braces
                // of `unsafe { }` (#270).
                usize::from(self.flat_space(position, position + 1))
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

    /// The width of the text that must follow the call whose argument list ends with the `)`
    /// at `close` on the same line: `,`, `(` or the `;` of a statement or field (or the `,`
    /// added before the `)` of a split enclosing list, or the `)` of a splice); nothing before
    /// a closing `}`. After a call on the left of `::`, the path up to and including the token
    /// after its last call must follow as well, such as `::Make();` (owner, #339): each `::`
    /// and name, each empty argument list after them, and then the `(` of a non-empty argument
    /// list or the token that must follow the last call.
    fn following_width(&self, close: usize) -> usize {
        let mut width = 0;
        let mut position = close + 1;
        loop {
            match self.kind(position) {
                Some(SyntaxKind::ColonColon) => {
                    width += self.element(position).map_or(0, Element::width);
                    position += 1;
                    if self.kind(position) == Some(SyntaxKind::Ident) {
                        width += self.element(position).map_or(0, Element::width);
                        position += 1;
                    }
                    if self.kind(position) == Some(SyntaxKind::LParen) {
                        let list_close = self.closing.get(position).copied().flatten();
                        if list_close != Some(position + 1) {
                            // A non-empty argument list may be split after its `(`.
                            return width + 1;
                        }
                        width += 2;
                        position += 2;
                    }
                }
                Some(
                    SyntaxKind::Comma
                    | SyntaxKind::LParen
                    | SyntaxKind::RParen
                    | SyntaxKind::Semicolon,
                ) => return width + 1,
                Some(_) | None => return width,
            }
        }
    }

    /// The width of the rest of a header after the `)` of its parameter list at `close`, up to
    /// and including its `{` or `;`: ` ~> Type {` or ` ~> Type;` (decision 0017, §9), with the
    /// comments in it, each with one space before it. A comment that forces a line break ends
    /// the header's first line, so the measured text ends before it, and so does a line break
    /// inside an anonymous class in the return type.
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
            let next = position + 1;
            let space = !no_comments || self.flat_space(position, next);
            width += usize::from(space);
            if let Some((first_line, broken)) = self.unit_first_line(next) {
                width += first_line;
                if broken {
                    break;
                }
            } else {
                width += self.element(next).map_or(0, Element::width);
            }
        }
        width
    }

    /// Chooses the layout of the outermost operator chain `chain` that starts at `position`
    /// (decision 0032, §17), with the writer positioned where its first token goes and
    /// `contexts` the open contexts: `None` for the flat layout, or the broken chain. Inside a
    /// flat list the chain is flat. Otherwise it is broken if a comment at its top level forces
    /// a line break, or if its flat text, together with the text before it on its line and the
    /// token that must follow it, ends after the maximum width; the text is measured up to the
    /// first line break that the output must contain.
    fn open_chain(
        &self,
        writer: &Writer<'_, '_>,
        position: usize,
        chain: &Chain,
        contexts: &[Context],
    ) -> Option<BrokenChain> {
        let enclosing = contexts
            .iter()
            .rev()
            .find(|context| !context.is_transparent());
        if matches!(enclosing, Some(Context::List(list)) if !list.split) {
            return None;
        }
        let broken = BrokenChain {
            last: chain.last,
            level: writer.line_level() + 1,
        };
        if self.chain_comment_forces_break(position, chain.last) {
            return Some(broken);
        }
        let (width, ends_early) = self.flat_width(position, chain.last);
        let following = if ends_early {
            0
        } else {
            match self.kind(chain.last + 1) {
                Some(SyntaxKind::Comma | SyntaxKind::RParen | SyntaxKind::Semicolon) => 1,
                Some(_) | None => 0,
            }
        };
        (writer.column() + width + following > MAX_WIDTH).then_some(broken)
    }

    /// Whether a comment at the top level of the chain from `first` to `last` forces a line
    /// break: in a gap that is not inside parentheses, an argument list, a block or a splice of
    /// the chain.
    fn chain_comment_forces_break(&self, first: usize, last: usize) -> bool {
        let mut depth = 0_usize;
        for position in first..last {
            match self.kind(position) {
                Some(SyntaxKind::LParen | SyntaxKind::LBrace | SyntaxKind::SpliceOpen) => {
                    depth += 1;
                }
                Some(SyntaxKind::RParen | SyntaxKind::RBrace) => depth = depth.saturating_sub(1),
                Some(_) | None => {}
            }
            if depth == 0
                && self
                    .comments_after(position)
                    .any(|index| self.input.forces_line_break(index))
            {
                return true;
            }
        }
        false
    }

    /// Whether the flat layout puts a space between the tokens at `previous` and `position`
    /// of a header or of a flat list (see [`FunctionLayout::gap`]): everywhere except before
    /// the `(` of a list, `)`, `,`, `;`, `:` and `::`, after `(`, `$(`, `::` and the marker `#`,
    /// and after a prefix operator that is attached to its operand.
    fn flat_space(&self, previous: usize, position: usize) -> bool {
        let tight_before = matches!(
            self.kind(position),
            Some(
                SyntaxKind::RParen
                    | SyntaxKind::Comma
                    | SyntaxKind::Semicolon
                    | SyntaxKind::ColonColon
            )
        ) || self.is_list(position)
            || self.is_colon(position);
        let tight_after = matches!(
            self.kind(previous),
            Some(SyntaxKind::LParen | SyntaxKind::SpliceOpen | SyntaxKind::ColonColon)
        ) || self.is_marker(previous)
            || self.attached(previous, position);
        !(tight_before || tight_after)
    }
}

/// The roles of the lists of the declaration `node` whose positions are `tokens`, and the
/// position of the `{` of its body (or the number of positions if it has none), from the CST.
fn roles(input: &Input<'_>, node: &SyntaxNode, tokens: &[Unit]) -> (Vec<Option<ListRole>>, usize) {
    let mut lists = vec![None; tokens.len()];
    let mut body_open = tokens.len();
    for (position, unit) in tokens.iter().enumerate() {
        if !matches!(unit.kind, SyntaxKind::LParen | SyntaxKind::LBrace) {
            continue;
        }
        let Some(parent) = input
            .element(unit.first)
            .and_then(|element| node.token_at_offset(element.range.start()).right_biased())
            .and_then(|token| token.parent())
        else {
            continue;
        };
        let role = if unit.kind == SyntaxKind::LBrace {
            if parent.kind() == SyntaxKind::Block
                && parent.parent().as_ref() == Some(node)
                && body_open == tokens.len()
            {
                body_open = position;
            }
            continue;
        } else if parent.kind() == SyntaxKind::ParenExpr {
            ListRole::Paren
        } else if parent.kind() == SyntaxKind::ParameterList {
            ListRole::Parameters
        } else if parent
            .ancestors()
            .take_while(|ancestor| ancestor != node)
            .any(|ancestor| {
                matches!(
                    ancestor.kind(),
                    SyntaxKind::ParameterList | SyntaxKind::ReturnType
                )
            })
        {
            ListRole::HeaderType
        } else {
            ListRole::Arguments
        };
        if let Some(slot) = lists.get_mut(position) {
            *slot = Some(role);
        }
    }
    (lists, body_open)
}

/// The token of the CST of the declaration `node` at the unit `unit`.
fn unit_token(
    input: &Input<'_>,
    node: &SyntaxNode,
    unit: &Unit,
) -> Option<backseat_syntax::SyntaxToken> {
    input
        .element(unit.first)
        .and_then(|element| node.token_at_offset(element.range.start()).right_biased())
}

/// For each of the positions `tokens` of the declaration `node`: whether it is the operator of
/// a prefix operator application (decision 0032, §12).
fn operator_roles(input: &Input<'_>, node: &SyntaxNode, tokens: &[Unit]) -> Vec<bool> {
    tokens
        .iter()
        .map(|unit| {
            unit.kind == SyntaxKind::Punct
                && unit_token(input, node, unit)
                    .and_then(|token| token.parent())
                    .is_some_and(|parent| parent.kind() == SyntaxKind::PrefixExpr)
        })
        .collect()
}

/// For each of the positions `tokens` of the declaration `node`: the outermost operator chain
/// that starts at it (decision 0032, §17), outside class bodies and literals, which are laid
/// out separately.
fn chains(input: &Input<'_>, node: &SyntaxNode, tokens: &[Unit]) -> Vec<Option<Chain>> {
    let mut chains = vec![None; tokens.len()];
    let starts: Vec<usize> = tokens
        .iter()
        .filter_map(|unit| input.element(unit.first))
        .map(Element::start)
        .collect();
    // The position of the unit that starts at the byte offset `offset`, or that contains it.
    let position_at = |offset: usize| {
        starts
            .partition_point(|&start| start <= offset)
            .checked_sub(1)
    };
    let environment = input.environment();
    for root in node
        .descendants()
        .filter(|candidate| is_chain_root(candidate, node))
    {
        let Some(first) = position_at(usize::from(root.text_range().start())) else {
            continue;
        };
        let end = usize::from(root.text_range().end());
        let Some(last) = position_at(end.saturating_sub(1)) else {
            continue;
        };
        let breaks = loosest_operators(&root, environment)
            .into_iter()
            .filter_map(&position_at)
            .collect();
        if let Some(slot) = chains.get_mut(first) {
            *slot = Some(Chain { last, breaks });
        }
    }
    chains
}

/// Whether `candidate`, a node of the declaration `declaration`, is the root of an outermost
/// operator chain: an infix application that is not part of another chain (through prefix
/// operators and `comptime`) and not inside parentheses, and not inside a class body or a
/// literal of the declaration.
fn is_chain_root(candidate: &SyntaxNode, declaration: &SyntaxNode) -> bool {
    if candidate.kind() != SyntaxKind::InfixExpr {
        return false;
    }
    let inside_unit = candidate
        .ancestors()
        .skip(1)
        .take_while(|ancestor| ancestor != declaration)
        .any(|ancestor| {
            matches!(
                ancestor.kind(),
                SyntaxKind::ClassBody | SyntaxKind::TokenSequence
            )
        });
    if inside_unit {
        return false;
    }
    let above = candidate
        .ancestors()
        .skip(1)
        .find(|ancestor| {
            !matches!(
                ancestor.kind(),
                SyntaxKind::PrefixExpr | SyntaxKind::ComptimeExpr
            )
        })
        .map(|ancestor| ancestor.kind());
    !matches!(above, Some(SyntaxKind::InfixExpr | SyntaxKind::ParenExpr))
}

/// The byte offsets of the operators of the loosest group on the spine of the chain whose root
/// is the infix application `root` (decision 0032, §17): the root's operator and, for a
/// left-associative group, those of its left operands of the same group, for a
/// right-associative group those of its right operands; in source order.
fn loosest_operators(root: &SyntaxNode, environment: &OperatorEnvironment) -> Vec<usize> {
    let operator = |node: &SyntaxNode| {
        node.children_with_tokens()
            .filter_map(backseat_syntax::SyntaxElement::into_token)
            .find(|token| token.kind() == SyntaxKind::Punct)
    };
    let Some(root_operator) = operator(root) else {
        return Vec::new();
    };
    let Some(root_info) = environment.infix(root_operator.text()) else {
        return vec![usize::from(root_operator.text_range().start())];
    };
    let mut offsets = vec![usize::from(root_operator.text_range().start())];
    let mut node = root.clone();
    loop {
        let operands: Vec<SyntaxNode> = node
            .children()
            .filter(|child| child.kind() != SyntaxKind::ErrorNode)
            .collect();
        let next = match root_info.associativity() {
            Associativity::Left => operands.first().cloned(),
            Associativity::Right => operands.last().cloned(),
            Associativity::None => None,
        };
        let Some(next) = next.filter(|next| next.kind() == SyntaxKind::InfixExpr) else {
            break;
        };
        let Some(next_operator) = operator(&next) else {
            break;
        };
        let same_group = environment.infix(next_operator.text()).is_some_and(|info| {
            environment.compare(info.group(), root_info.group()) == GroupOrder::Equal
        });
        if !same_group {
            break;
        }
        offsets.push(usize::from(next_operator.text_range().start()));
        node = next;
    }
    offsets.sort_unstable();
    offsets
}
