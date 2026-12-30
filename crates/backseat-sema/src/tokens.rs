//! The handle table of token sequences (decision
//! 0016-token-sequences-and-inject, §2, amended by decision 0021-reflection,
//! §7): one [`TokenSequenceHandle`] per token-sequence literal without
//! splices, one [`SpliceLiteral`] per literal with splices, and the
//! sequences that the evaluations of the literals with splices create.
//!
//! # Literals
//!
//! A literal without splices denotes the same immutable sequence every time
//! it is evaluated. BIR therefore refers to it by the constant
//! `Constant::TokenSequence(handle)`, and the interpreter passes the handle
//! around without looking into it. A literal with splices is no constant:
//! BIR evaluates its splices and names the literal by a [`SpliceLiteral`]
//! in the terminator that creates its sequence (decision 0021-reflection,
//! §5). [`TokenSequences`] keeps both tables from the references to the
//! literals.
//!
//! Handles and references are numbered in the order of the literals in the
//! function bodies, then in the bodies of the compile-time blocks: the
//! functions in declaration order (the static functions of a class at the
//! class's position, in member order), then the blocks in source order,
//! each body in source order (its statements, then its tail expression,
//! each expression in a pre-order walk, the expressions of a literal's
//! splices after the literal). Numbering the blocks after the functions
//! keeps the handles of the functions independent of the blocks. The
//! literals of the functions that the blocks inject follow, in the order of
//! the constructed program, so the handles of the input stay the same once
//! the program is constructed (decision 0016-token-sequences-and-inject,
//! §2). The handles count only the literals without splices, so they have
//! no gaps, and the references count those with splices. The numbering is
//! deterministic, so the BIR dump is too. The table only grows within a
//! revision of the input: AST IDs are never reused, so a handle never
//! changes its literal.
//!
//! # Created sequences
//!
//! Each evaluation of a literal with splices creates a new sequence through
//! the host ([`CreatedSequences`]): a list of tokens, each with its kind,
//! text and [origin](TokenOrigin) (decision 0021-reflection, §7, §8). Its
//! handle has the bit [`CREATED`] set, so it never collides with the handle
//! of a literal. The table belongs to the input revision: it only grows,
//! internal revisions, commits and rollbacks don't discard it, and a new
//! input revision starts a new one. Handles are never reused.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use backseat_ast::{Ast, Expr, ExprId, Referent, Stmt};
use backseat_base::{Span, TextRange, TextSize};
use backseat_interpreter::{SpliceLiteral, TokenSequenceHandle};
use backseat_syntax::{SyntaxKind, TokenOrigin};

use crate::database::Database;
use crate::resolve::node_span;
use crate::scope::{all_blocks, program_functions};
use crate::walk::{ExprWalk, WalkEvent};

/// The bit of the handle of a created sequence; the handles of literals
/// stay below it.
pub(crate) const CREATED: u32 = 1 << 31;

/// The length of the closing delimiter `` }` `` of a literal.
const CLOSER_LENGTH: u32 = 2;

/// The handles of the token-sequence literals of an input.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct TokenSequences {
    /// The literal without splices of each handle, indexed by the handle's
    /// number.
    literals: Vec<ExprId>,
    /// The handle of each literal without splices.
    handles: HashMap<ExprId, TokenSequenceHandle>,
    /// The literal with splices of each reference, indexed by its number.
    spliced: Vec<ExprId>,
    /// The reference of each literal with splices.
    references: HashMap<ExprId, SpliceLiteral>,
}

impl TokenSequences {
    /// Assigns a handle or a reference to every token-sequence literal of
    /// the function bodies and the compile-time blocks of the database's
    /// input, then to the literals of the functions that the blocks
    /// injected, once the program is constructed.
    ///
    /// A literal beyond the range of handles (below [`CREATED`]) or of
    /// references gets none; the BIR builder reports it as an internal
    /// error.
    pub(crate) fn collect(db: &Database) -> Self {
        let mut table = Self::default();
        table.add_bodies(db.ast());
        table.add_bodies(db.program_now());
        table
    }

    /// This table with a handle or a reference for every literal of the
    /// function bodies and the compile-time blocks of `ast` that has none
    /// yet: the handles it has stay as they are.
    pub(crate) fn grown(mut self, ast: &Ast) -> Self {
        self.add_bodies(ast);
        self
    }

    /// Assigns a handle or a reference to every literal of the function
    /// bodies and the compile-time blocks of `ast` that has none yet, in
    /// the order of the [module documentation](self).
    fn add_bodies(&mut self, ast: &Ast) {
        let bodies = program_functions(ast)
            .into_iter()
            .filter_map(|function| Some(ast.function(function)?.body()))
            .chain(
                all_blocks(ast)
                    .into_iter()
                    .filter_map(|block| Some(ast.comptime_block(block)?.body())),
            );
        for body in bodies {
            let Some(block) = ast.block(body) else {
                continue;
            };
            let roots = block
                .statements()
                .iter()
                .filter_map(|&statement| ast.stmt(statement).map(Stmt::expr))
                .chain(block.tail());
            for root in roots {
                for event in ExprWalk::new(ast, root) {
                    if let WalkEvent::Enter(id) = event
                        && let Some(Expr::TokenSequence(tokens)) = ast.expr(id)
                        && !self.handles.contains_key(&id)
                        && !self.references.contains_key(&id)
                    {
                        if tokens.splices().is_empty() {
                            self.add(id);
                        } else {
                            self.add_spliced(id);
                        }
                    }
                }
            }
        }
    }

    /// Assigns the next handle to the literal without splices `literal`,
    /// unless all handles are in use.
    fn add(&mut self, literal: ExprId) {
        let Some(index) = u32::try_from(self.literals.len())
            .ok()
            .filter(|&index| index < CREATED)
        else {
            return;
        };
        let handle = TokenSequenceHandle::new(index);
        self.literals.push(literal);
        self.handles.insert(literal, handle);
    }

    /// Assigns the next reference to the literal with splices `literal`,
    /// unless all references are in use.
    fn add_spliced(&mut self, literal: ExprId) {
        let Ok(index) = u32::try_from(self.spliced.len()) else {
            return;
        };
        let reference = SpliceLiteral::new(index);
        self.spliced.push(literal);
        self.references.insert(literal, reference);
    }

    /// The handle of the literal `literal`, or `None` if it is not a
    /// token-sequence literal without splices of a function body or a
    /// compile-time block.
    pub(crate) fn handle(&self, literal: ExprId) -> Option<TokenSequenceHandle> {
        self.handles.get(&literal).copied()
    }

    /// The literal that `handle` refers to, or `None` if no literal has the
    /// handle (a created sequence among them).
    pub(crate) fn literal(&self, handle: TokenSequenceHandle) -> Option<ExprId> {
        usize::try_from(handle.index())
            .ok()
            .and_then(|index| self.literals.get(index))
            .copied()
    }

    /// The reference of the literal with splices `literal`, or `None` if it
    /// is not one of a function body or a compile-time block.
    pub(crate) fn reference(&self, literal: ExprId) -> Option<SpliceLiteral> {
        self.references.get(&literal).copied()
    }

    /// The literal with splices that `reference` refers to, or `None` if no
    /// literal has the reference.
    pub(crate) fn spliced(&self, reference: SpliceLiteral) -> Option<ExprId> {
        usize::try_from(reference.index())
            .ok()
            .and_then(|index| self.spliced.get(index))
            .copied()
    }
}

/// A token of a token sequence: its kind, its text and its origin (decision
/// 0021-reflection, §7, §8), and for a bound name its referent (decision
/// 0035-hygiene-bound-names, §6).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SequenceToken {
    /// The kind of the token, as the lexer produced it or the splice
    /// created it.
    kind: SyntaxKind,
    /// The text of the token.
    text: Rc<str>,
    /// Where the token comes from.
    origin: TokenOrigin,
    /// What a bound name refers to; `None` for every other token.
    referent: Option<Referent>,
}

impl SequenceToken {
    /// A token with the kind `kind`, the text `text` and the origin
    /// `origin`.
    pub(crate) fn new(kind: SyntaxKind, text: impl Into<Rc<str>>, origin: TokenOrigin) -> Self {
        Self {
            kind,
            text: text.into(),
            origin,
            referent: None,
        }
    }

    /// A bound name ([`SyntaxKind::BoundName`]) with the marked text `text`,
    /// the origin `origin` (the span of its marked path) and the referent
    /// `referent`, if its marked path was resolved (decision
    /// 0035-hygiene-bound-names, §6).
    pub(crate) fn bound(
        text: impl Into<Rc<str>>,
        origin: TokenOrigin,
        referent: Option<Referent>,
    ) -> Self {
        Self {
            kind: SyntaxKind::BoundName,
            text: text.into(),
            origin,
            referent,
        }
    }

    /// What the token refers to if it is a bound name whose marked path was
    /// resolved (decision 0035-hygiene-bound-names, §6).
    #[must_use]
    pub const fn referent(&self) -> Option<&Referent> {
        self.referent.as_ref()
    }

    /// The kind of the token.
    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        self.kind
    }

    /// The text of the token.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the token comes from: its span, the literal it lies in and the
    /// splice that created it or took it over last (decision
    /// 0021-reflection, §8).
    #[must_use]
    pub const fn origin(&self) -> TokenOrigin {
        self.origin
    }

    /// The token with the origin it has once the splice at `splice` of the
    /// literal at `literal` takes it over.
    fn taken_over(&self, splice: Span, literal: Span) -> Self {
        Self {
            origin: self.origin.taken_over(splice, literal),
            ..self.clone()
        }
    }
}

/// The tokens of a token sequence, trivia included, and the span that
/// stands for its end: the closer `` }` `` of the literal that it is, or of
/// the literal whose evaluation created it (owner, #335).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Sequence {
    /// The tokens in order.
    pub(crate) tokens: Rc<[SequenceToken]>,
    /// The closer of the literal, if it has a span.
    pub(crate) end: Option<Span>,
}

impl Sequence {
    /// The sequence of the literal without splices `literal` of the program
    /// as it stands: its tokens, each written in it.
    pub(crate) fn of_literal(db: &Database, literal: ExprId) -> Option<Self> {
        let Some(Expr::TokenSequence(tokens)) = db.program_now().expr(literal) else {
            return None;
        };
        let span = node_span(db, literal.into());
        let mut written = Written::new(db, literal, tokens);
        let mut sequence = Vec::new();
        while let Some(token) = written.next_token() {
            let literal_span = span.unwrap_or_else(|| token.span());
            sequence.push(written.sequence_token(token, literal_span));
        }
        Some(Self {
            tokens: sequence.into(),
            end: span.map(closer_span),
        })
    }

    /// The tokens of the sequence as the splice at `splice` of the literal
    /// at `literal` takes them over.
    pub(crate) fn taken_over(&self, splice: Span, literal: Span) -> Vec<SequenceToken> {
        self.tokens
            .iter()
            .map(|token| token.taken_over(splice, literal))
            .collect()
    }
}

/// The tokens of a literal as written, in order, with each marked path of
/// the literal taken as one bound name (decision 0035-hygiene-bound-names,
/// §6).
pub(crate) struct Written<'ast> {
    /// The database, which knows the referents of the marked paths.
    db: &'ast Database,
    /// The literal.
    literal: ExprId,
    /// The tokens that remain.
    tokens: std::slice::Iter<'ast, backseat_ast::Token>,
    /// The marked paths that remain, with their indices.
    marked:
        std::iter::Peekable<std::iter::Enumerate<std::slice::Iter<'ast, backseat_ast::MarkedPath>>>,
    /// The marked path whose first token [`next_token`](Self::next_token)
    /// returned last, if it did.
    current: Option<(usize, &'ast backseat_ast::MarkedPath)>,
}

impl<'ast> Written<'ast> {
    /// The tokens of the literal `literal` with the contents `contents`.
    pub(crate) fn new(
        db: &'ast Database,
        literal: ExprId,
        contents: &'ast backseat_ast::TokenSequence,
    ) -> Self {
        Self {
            db,
            literal,
            tokens: contents.tokens().iter(),
            marked: contents.marked_paths().iter().enumerate().peekable(),
            current: None,
        }
    }

    /// The next token of the literal. A marked path is returned as its first
    /// token, `#`, and the rest of its tokens are skipped; then
    /// [`sequence_token`](Self::sequence_token) makes it the bound name.
    pub(crate) fn next_token(&mut self) -> Option<&'ast backseat_ast::Token> {
        let token = self.tokens.next()?;
        self.current = None;
        let starts = self.marked.peek().and_then(|(_, marked)| {
            let span = marked.provenance().span()?;
            (span.file() == token.span().file()
                && span.range().start() == token.span().range().start())
            .then_some(span)
        });
        if let Some(span) = starts {
            self.current = self.marked.next();
            while self
                .tokens
                .as_slice()
                .first()
                .is_some_and(|next| next.span().range().end() <= span.range().end())
            {
                self.tokens.next();
            }
        }
        Some(token)
    }

    /// The token of the sequence for `token`, the last token that
    /// [`next_token`](Self::next_token) returned, written in the literal at
    /// `literal_span`: the bound name if `token` starts a marked path,
    /// otherwise the token itself.
    pub(crate) fn sequence_token(
        &self,
        token: &backseat_ast::Token,
        literal_span: Span,
    ) -> SequenceToken {
        match self.current {
            Some((index, marked)) => {
                let span = marked.provenance().span().unwrap_or_else(|| token.span());
                SequenceToken::bound(
                    marked.bound_text(),
                    TokenOrigin::written(span, literal_span),
                    self.db.marked_referent(self.literal, index),
                )
            }
            None => SequenceToken::new(
                token.kind(),
                token.text(),
                TokenOrigin::written(token.span(), literal_span),
            ),
        }
    }
}

/// The sequences that the evaluations of literals with splices created in
/// the current input revision (see the [module documentation](self)).
#[derive(Default, Debug)]
pub(crate) struct CreatedSequences {
    /// The created sequences, indexed by the handle's number without the
    /// bit [`CREATED`].
    sequences: RefCell<Vec<Sequence>>,
}

impl CreatedSequences {
    /// Adds `sequence` and returns its handle, or `None` if all handles are
    /// in use.
    pub(crate) fn add(&self, sequence: Sequence) -> Option<TokenSequenceHandle> {
        let mut sequences = self.sequences.borrow_mut();
        let index = u32::try_from(sequences.len())
            .ok()
            .filter(|&index| index < CREATED)?;
        sequences.push(sequence);
        Some(TokenSequenceHandle::new(CREATED | index))
    }

    /// The created sequence of `handle`, or `None` if `handle` is not the
    /// handle of a created sequence.
    pub(crate) fn get(&self, handle: TokenSequenceHandle) -> Option<Sequence> {
        let index = handle.index().checked_sub(CREATED)?;
        let index = usize::try_from(index).ok()?;
        self.sequences.borrow().get(index).cloned()
    }

    /// The number of created sequences.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.sequences.borrow().len()
    }
}

/// The span of the closer `` }` `` of a literal whose span is `literal`.
pub(crate) fn closer_span(literal: Span) -> Span {
    let range = literal.range();
    let start = range
        .end()
        .checked_sub(TextSize::new(CLOSER_LENGTH))
        .filter(|&start| start >= range.start())
        .unwrap_or_else(|| range.start());
    Span::new(literal.file(), TextRange::new(start, range.end()))
}

#[cfg(test)]
mod tests {
    use backseat_base::SourceMap;

    use super::*;

    #[test]
    fn the_closer_is_the_end_of_the_literal() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "`{ x }`").unwrap();
        let span = |start, end| {
            Span::new(
                file,
                TextRange::new(TextSize::new(start), TextSize::new(end)),
            )
        };
        assert_eq!(closer_span(span(0, 7)), span(5, 7));
        // A span shorter than a closer is kept.
        assert_eq!(closer_span(span(3, 4)), span(3, 4));
    }

    #[test]
    fn created_handles_never_collide_with_the_handles_of_literals() {
        let created = CreatedSequences::default();
        let sequence = Sequence {
            tokens: Rc::from(Vec::new()),
            end: None,
        };
        let first = created.add(sequence.clone()).unwrap();
        let second = created.add(sequence.clone()).unwrap();
        assert_eq!(first.index(), CREATED);
        assert_eq!(second.index(), CREATED | 1);
        assert_eq!(created.get(first), Some(sequence));
        assert_eq!(created.get(TokenSequenceHandle::new(0)), None);
        assert_eq!(created.get(TokenSequenceHandle::new(CREATED | 2)), None);
        assert_eq!(created.len(), 2);
    }
}
