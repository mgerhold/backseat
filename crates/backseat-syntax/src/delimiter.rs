//! Matching of the delimiters in a token group by kind (decision 0016, §1):
//! braces `{ … }` and token-sequence literals `` `{ … }` ``.
//!
//! The structural stage uses the matching to find the end of a body and to
//! report delimiter problems; the expression stage uses it to find the end
//! of every literal in a group. Both see the same tokens, so they agree on
//! the extent of each literal.

use crate::SyntaxKind;

/// The kind of an open delimiter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Delimiter {
    /// A `{`.
    Brace,
    /// A `` `{ `` that opens a token-sequence literal.
    Tokens,
}

/// The extent of a token-sequence literal in a group, by token indices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LiteralExtent {
    /// The index of the token after the last token of the literal: the
    /// token after its `` }` ``, or the token that ended an unclosed literal
    /// (a `}` that closed an outer `{`), or the end of the group.
    pub(crate) end: usize,
    /// Whether the literal is closed by a `` }` ``.
    pub(crate) closed: bool,
}

/// The extent of a `{ … }` in a group, by token indices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BraceExtent {
    /// The index of the token after the last token inside the braces: the
    /// closing token, or the token that ended an unclosed `{` (a `` }` ``
    /// that closed an outer literal).
    pub(crate) end: usize,
    /// Whether the `{` is closed by a `}` (or by a `` }` `` without an open
    /// literal, which closes a `{` like a `}`).
    pub(crate) closed: bool,
}

/// The result of matching the delimiters of a group.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct GroupMatch {
    /// The index of the token that closes the group: a `}` (or a `` }` ``
    /// without an open literal) that has no open `{` of the group to close.
    /// `None` if the tokens end first.
    pub(crate) end: Option<usize>,
    /// The delimiters that a closing delimiter of the other kind or the
    /// end of the group left unclosed, by token index, in the order in
    /// which they were found. A `{` that is still open at the end of the
    /// tokens is not listed: only the body's `{` is reported then, as
    /// before decision 0016.
    pub(crate) unclosed: Vec<(Delimiter, usize)>,
    /// The `` }` `` tokens without an open literal, which close a `{` like
    /// a `}`.
    pub(crate) stray_closers: Vec<usize>,
    /// The extent of the literal that starts at each token index, or
    /// `None` for tokens that do not open a literal. Covers the tokens up to
    /// [`end`](Self::end).
    pub(crate) literals: Vec<Option<LiteralExtent>>,
    /// The extent of the braces that start at each token index, or `None`
    /// for tokens that do not open a `{` and for a `{` that is still open at
    /// the end of the tokens. Covers the tokens up to [`end`](Self::end).
    pub(crate) braces: Vec<Option<BraceExtent>>,
}

impl GroupMatch {
    /// The extent of the literal whose `` `{ `` has the token index `index`.
    pub(crate) fn literal(&self, index: usize) -> Option<LiteralExtent> {
        self.literals.get(index).copied().flatten()
    }

    /// The extent of the braces whose `{` has the token index `index`, or
    /// `None` if the `{` is still open at the end of the tokens.
    pub(crate) fn brace(&self, index: usize) -> Option<BraceExtent> {
        self.braces.get(index).copied().flatten()
    }
}

/// Matches the delimiters of the tokens of kinds `kinds`, the contents of a
/// body after its `{`, by kind, with a stack (decision 0016, §1):
///
/// - `{` and `` `{ `` push.
/// - A closing delimiter closes the innermost open delimiter of its own
///   kind; delimiters of the other kind opened after it are unclosed and
///   end there.
/// - A `` }` `` without an open `` `{ `` is a stray closer and closes the
///   innermost `{` like a `}`.
/// - A `}` (or stray `` }` ``) without an open `{` closes the body: the
///   matching stops there, and every literal still open is unclosed.
/// - At the end of the tokens, every literal still open is unclosed.
pub(crate) fn match_group(kinds: impl IntoIterator<Item = SyntaxKind>) -> GroupMatch {
    let mut result = GroupMatch::default();
    let mut open: Vec<(Delimiter, usize)> = Vec::new();
    // The number of open literals, so that a `` }` `` need not search the
    // stack for one.
    let mut open_literals = 0_usize;
    for (index, kind) in kinds.into_iter().enumerate() {
        result.literals.push(None);
        result.braces.push(None);
        let closing = if kind == SyntaxKind::LBrace {
            open.push((Delimiter::Brace, index));
            continue;
        } else if kind == SyntaxKind::TokensOpen {
            open.push((Delimiter::Tokens, index));
            open_literals += 1;
            continue;
        } else if kind == SyntaxKind::RBrace {
            Delimiter::Brace
        } else if kind == SyntaxKind::TokensClose {
            if open_literals > 0 {
                Delimiter::Tokens
            } else {
                result.stray_closers.push(index);
                Delimiter::Brace
            }
        } else {
            continue;
        };
        let innermost = open.iter().rposition(|(kind, _)| *kind == closing);
        // The delimiters opened after the one that closes, or every open
        // delimiter if the token closes the body. Every delimiter that the
        // search passes is removed, so matching takes linear time.
        let inner = open.split_off(innermost.map_or(0, |position| position + 1));
        for (kind, start) in inner.into_iter().rev() {
            open_literals = open_literals.saturating_sub(usize::from(kind == Delimiter::Tokens));
            result.close(kind, start, index, false);
        }
        if innermost.is_none() {
            result.end = Some(index);
            return result;
        }
        if let Some((kind, start)) = open.pop() {
            open_literals = open_literals.saturating_sub(usize::from(kind == Delimiter::Tokens));
            result.close(kind, start, index + 1, true);
        }
    }
    let len = result.literals.len();
    for (kind, start) in open.into_iter().rev() {
        if kind == Delimiter::Tokens {
            result.close(kind, start, len, false);
        }
    }
    result
}

impl GroupMatch {
    /// Records that the delimiter of `kind` at `start` ends before the token
    /// index `end`, closed or not.
    fn close(&mut self, kind: Delimiter, start: usize, end: usize, closed: bool) {
        if !closed {
            self.unclosed.push((kind, start));
        }
        match kind {
            Delimiter::Tokens => {
                if let Some(extent) = self.literals.get_mut(start) {
                    *extent = Some(LiteralExtent { end, closed });
                }
            }
            Delimiter::Brace => {
                if let Some(extent) = self.braces.get_mut(start) {
                    // A closed `{` ends before its closing token.
                    let end = if closed { end.saturating_sub(1) } else { end };
                    *extent = Some(BraceExtent { end, closed });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SyntaxKind::{Ident, LBrace, RBrace, TokensClose, TokensOpen};

    #[test]
    fn braces_without_literals_are_counted() {
        let result = match_group([LBrace, Ident, RBrace, RBrace, Ident]);
        assert_eq!(result.end, Some(3));
        assert_eq!(result.unclosed, []);
        assert_eq!(result.stray_closers, Vec::<usize>::new());
        assert_eq!(
            result.brace(0),
            Some(BraceExtent {
                end: 2,
                closed: true
            })
        );
        assert_eq!(result.brace(1), None);
    }

    #[test]
    fn literals_are_matched_by_kind() {
        // `{ `{ { } }` }`: the inner braces balance inside the literal.
        let result = match_group([TokensOpen, LBrace, RBrace, TokensClose, RBrace]);
        assert_eq!(result.end, Some(4));
        assert_eq!(
            result.literal(0),
            Some(LiteralExtent {
                end: 4,
                closed: true
            })
        );
        assert_eq!(result.unclosed, []);
    }

    #[test]
    fn a_closer_of_the_other_kind_leaves_delimiters_unclosed() {
        // `{ `{ { }` }`: the `{` inside the literal is unclosed.
        let result = match_group([TokensOpen, LBrace, TokensClose, RBrace]);
        assert_eq!(result.end, Some(3));
        assert_eq!(result.unclosed, [(Delimiter::Brace, 1)]);
        assert_eq!(
            result.brace(1),
            Some(BraceExtent {
                end: 2,
                closed: false
            })
        );
        // `{ `{ x }`: the body's `}` leaves the literal unclosed.
        let result = match_group([TokensOpen, Ident, RBrace]);
        assert_eq!(result.end, Some(2));
        assert_eq!(result.unclosed, [(Delimiter::Tokens, 0)]);
        assert_eq!(
            result.literal(0),
            Some(LiteralExtent {
                end: 2,
                closed: false
            })
        );
    }

    #[test]
    fn a_stray_closer_closes_a_brace() {
        let result = match_group([LBrace, TokensClose, TokensClose]);
        assert_eq!(result.stray_closers, [1, 2]);
        assert_eq!(result.end, Some(2));
        assert_eq!(
            result.brace(0),
            Some(BraceExtent {
                end: 1,
                closed: true
            })
        );
    }

    #[test]
    fn literals_still_open_at_the_end_are_unclosed() {
        let result = match_group([LBrace, TokensOpen, TokensOpen, TokensClose]);
        assert_eq!(result.end, None);
        assert_eq!(result.unclosed, [(Delimiter::Tokens, 1)]);
        assert_eq!(
            result.literal(1),
            Some(LiteralExtent {
                end: 4,
                closed: false
            })
        );
        assert_eq!(result.literal(0), None);
        assert_eq!(result.literal(9), None);
        assert_eq!(result.brace(0), None);
    }
}
