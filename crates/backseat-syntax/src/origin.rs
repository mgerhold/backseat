//! The origins of injected tokens and the mapping from the ranges of a CST
//! to spans in the file (decision 0021, §8).

use std::sync::Arc;

use backseat_base::{FileId, Span, TextRange, TextSize};

/// Where a token of a token sequence comes from (decision 0021, §8).
///
/// - A token of a literal as written has its **source span**, and the
///   literal is the one it is written in.
/// - A token **created by a splice** (an integer, the name of a type) has
///   the span of the splice from `$(` to `)`, the literal of that splice,
///   and the splice.
/// - A token **taken over** from a token sequence by a splice keeps its
///   span and literal, and its splice becomes the splice that took it over;
///   a token without a span gets the span of that splice.
///
/// The literal is identified by its span; two tokens lie in the same
/// literal if their literals are equal. Spans of injected nodes are derived
/// from their tokens' origins (see [`Parse::span`](crate::Parse::span)).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TokenOrigin {
    /// The span of the token, or `None` for a token without source text.
    span: Option<Span>,
    /// The span of the literal that `span` lies in, if any.
    literal: Option<Span>,
    /// The span of the last splice through which the token came into its
    /// sequence, or `None` for a token of a literal as written.
    splice: Option<Span>,
}

impl TokenOrigin {
    /// The origin of a token written at `span` in the literal at `literal`,
    /// not brought in by a splice.
    #[must_use]
    pub const fn written(span: Span, literal: Span) -> Self {
        Self {
            span: Some(span),
            literal: Some(literal),
            splice: None,
        }
    }

    /// The origin of a token without source text and without a literal,
    /// such as one that the host creates (decision 0021, §7).
    #[must_use]
    pub const fn without_span() -> Self {
        Self {
            span: None,
            literal: None,
            splice: None,
        }
    }

    /// The origin of a token created by the splice at `splice` of the
    /// literal at `literal`: it has the splice's span (decision 0021, §8).
    #[must_use]
    pub const fn created(splice: Span, literal: Span) -> Self {
        Self {
            span: Some(splice),
            literal: Some(literal),
            splice: Some(splice),
        }
    }

    /// The origin of this token once the splice at `splice` of the literal
    /// at `literal` takes it over: it keeps its span and literal, or gets
    /// those of the splice if it has no span, and `splice` becomes its
    /// splice (decision 0021, §8).
    #[must_use]
    pub const fn taken_over(self, splice: Span, literal: Span) -> Self {
        match self.span {
            Some(_) => Self {
                splice: Some(splice),
                ..self
            },
            None => Self::created(splice, literal),
        }
    }

    /// The span of the token, or `None` if it has no source text.
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        self.span
    }

    /// The span of the literal that the token's span lies in, if any.
    #[must_use]
    pub const fn literal(&self) -> Option<Span> {
        self.literal
    }

    /// The span of the last splice through which the token came into its
    /// sequence, from `$(` to `)`, or `None` if it is a token of a literal
    /// as written.
    #[must_use]
    pub const fn splice(&self) -> Option<Span> {
        self.splice
    }
}

/// The mapping from the ranges of a CST to spans in the file: an offset for
/// a parsed file or contiguous tokens, or the origins of the tokens for
/// tokens with origins (see [`parse_with_origins`](crate::parse_with_origins)).
///
/// It is cheap to clone.
#[derive(Clone, Debug)]
pub struct SpanMap {
    /// The parsed file.
    file: FileId,
    /// The offset of the parsed text in the file, added to the CST's ranges
    /// of contiguous text.
    offset: TextSize,
    /// The origins of the tokens, for tokens with origins.
    origins: Option<Arc<Origins>>,
}

/// The origins of the tokens of a CST, and the span that stands for the
/// end of the tokens.
#[derive(Debug)]
pub(crate) struct Origins {
    /// The range of each token in the CST with its origin, in order.
    tokens: Vec<(TextRange, TokenOrigin)>,
    /// The end of the last token that is not trivia, in the CST, and its
    /// origin; `None` if every token is trivia.
    last: Option<(TextSize, TokenOrigin)>,
    /// The span that stands for the end of the tokens, for example the
    /// closer `` }` `` of a literal.
    end: Option<Span>,
}

impl Origins {
    /// The origins `tokens` of the tokens, each with its range in the CST,
    /// whether it is trivia and its origin, in order, and the span `end`
    /// that stands for the end of the tokens.
    pub(crate) fn new(tokens: Vec<(TextRange, bool, TokenOrigin)>, end: Option<Span>) -> Self {
        let last = tokens
            .iter()
            .rev()
            .find(|(_, trivia, _)| !trivia)
            .map(|&(range, _, origin)| (range.end(), origin));
        Self {
            tokens: tokens
                .into_iter()
                .map(|(range, _, origin)| (range, origin))
                .collect(),
            last,
            end,
        }
    }

    /// Whether the empty range at `offset` is at the end of the tokens in
    /// the sense of the owner's rule on #335 (preference 1): only trivia
    /// follows it, and the last token that is not trivia does not lie in
    /// the literal whose closer is the end, for example because a splice
    /// took it over from another literal. A sequence of a literal as
    /// written keeps the position after its last token, as before.
    fn at_end(&self, offset: TextSize) -> bool {
        let Some(end) = self.end else {
            return false;
        };
        match self.last {
            None => true,
            Some((last_end, origin)) => {
                offset >= last_end
                    && !origin.literal.is_some_and(|literal| {
                        literal.file() == end.file() && literal.range().contains_range(end.range())
                    })
            }
        }
    }

    /// The token whose range contains `offset`, with its range.
    fn at(&self, offset: TextSize) -> Option<&(TextRange, TokenOrigin)> {
        let index = self
            .tokens
            .partition_point(|(range, _)| range.end() <= offset);
        self.tokens
            .get(index)
            .filter(|(range, _)| range.start() <= offset)
    }

    /// The span of `range` (see [`SpanMap::span`]), before an empty range
    /// is made an empty span.
    fn span(&self, range: TextRange) -> Option<Span> {
        let Some((first_range, first)) = self.at(range.start()) else {
            return self.end;
        };
        if range.is_empty() && self.at_end(range.start()) {
            return self.end;
        }
        if range.is_empty() {
            return first.span.map(|span| {
                Span::new(
                    span.file(),
                    TextRange::empty(shifted(span, *first_range, range.start())),
                )
            });
        }
        let last = range
            .end()
            .checked_sub(TextSize::new(1))
            .and_then(|offset| self.at(offset));
        if let (Some(start), Some((last_range, last))) = (first.span, last)
            && let Some(end) = last.span
            && first.literal.is_some()
            && first.literal == last.literal
            && start.file() == end.file()
        {
            let from = shifted(start, *first_range, range.start());
            let to = if is_exact(end, *last_range) {
                last_range
                    .end()
                    .checked_sub(range.end())
                    .and_then(|rest| end.range().end().checked_sub(rest))
            } else {
                Some(end.range().end())
            };
            if let Some(to) = to.filter(|&to| from <= to) {
                return Some(Span::new(start.file(), TextRange::new(from, to)));
            }
        }
        // The first token's span, or the first span among the tokens.
        first.span.or_else(|| {
            self.tokens
                .iter()
                .skip_while(|(token, _)| token.end() <= range.start())
                .take_while(|(token, _)| token.start() < range.end())
                .find_map(|(_, origin)| origin.span)
        })
    }
}

/// Whether `span` has the length of the token `range`, so that offsets
/// inside the token are offsets inside the span: true for a token of a
/// literal, false for one created by a splice.
fn is_exact(span: Span, range: TextRange) -> bool {
    span.range().len() == range.len()
}

/// The offset in the file of `offset`, an offset inside the token `range`
/// whose span is `span`: the same offset inside the span if the span has
/// the token's length, its start otherwise.
fn shifted(span: Span, range: TextRange, offset: TextSize) -> TextSize {
    offset
        .checked_sub(range.start())
        .filter(|_| is_exact(span, range))
        .and_then(|inside| span.range().start().checked_add(inside))
        .unwrap_or_else(|| span.range().start())
}

impl SpanMap {
    /// The mapping of a CST of contiguous text of `file` that starts at
    /// `offset`.
    pub(crate) const fn contiguous(file: FileId, offset: TextSize) -> Self {
        Self {
            file,
            offset,
            origins: None,
        }
    }

    /// The mapping of a CST of tokens with the origins `origins`.
    pub(crate) fn with_origins(file: FileId, origins: Origins) -> Self {
        Self {
            file,
            offset: TextSize::new(0),
            origins: Some(Arc::new(origins)),
        }
    }

    /// The span in the file of `range`, a range of the CST, or `None` if
    /// it has none.
    ///
    /// For contiguous text, the range moved by the offset. For tokens with
    /// origins (decision 0021, §8):
    ///
    /// - a range from the first token to the last runs from the first
    ///   token's span to the last token's span if both lie in the same
    ///   literal and in order; otherwise it is the first token's span (or,
    ///   if that token has none, the first span among its tokens);
    /// - a range inside one token whose span has the token's length keeps
    ///   its offsets inside the token;
    /// - an empty range is the empty span at its place in its token, except
    ///   at the end of the tokens: after the last token that is not trivia,
    ///   if that token does not lie in the literal of the end given with the
    ///   tokens, or if there is none, and after all tokens, it is the empty
    ///   span at the start of the end (owner preference 1 on #335);
    /// - a range none of whose tokens has a span has none.
    #[must_use]
    pub fn span(&self, range: TextRange) -> Option<Span> {
        self.origins.as_ref().map_or_else(
            || {
                Some(Span::new(
                    self.file,
                    range.checked_add(self.offset).unwrap_or(range),
                ))
            },
            // The end of the tokens is an empty span at the start of the
            // span that stands for it.
            |origins| {
                origins.span(range).map(|span| {
                    if range.is_empty() {
                        Span::new(span.file(), TextRange::empty(span.range().start()))
                    } else {
                        span
                    }
                })
            },
        )
    }

    /// The splice through which the token at the start of `range` came into
    /// the injected sequence (see [`TokenOrigin::splice`]), or `None` for
    /// contiguous text and a token of a literal as written.
    #[must_use]
    pub fn splice(&self, range: TextRange) -> Option<Span> {
        self.origins
            .as_ref()
            .and_then(|origins| origins.at(range.start()))
            .and_then(|(_, origin)| origin.splice)
    }

    /// The origin of the token that contains the start of `range`, for
    /// tokens with origins, or `None` for contiguous text (whose tokens are
    /// written where the CST's ranges say).
    #[must_use]
    pub fn origin(&self, range: TextRange) -> Option<TokenOrigin> {
        self.origins
            .as_ref()
            .and_then(|origins| origins.at(range.start()))
            .map(|&(_, origin)| origin)
    }

    /// The file of the parsed text.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.file
    }

    /// The offset of the parsed text in the file: `0` for tokens with
    /// origins.
    #[must_use]
    pub const fn offset(&self) -> TextSize {
        self.offset
    }
}
