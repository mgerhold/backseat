//! Provenance: where an AST node comes from.

use backseat_base::Span;

use crate::id::ComptimeBlockId;

/// The origin of an AST node, used to associate diagnostics with source
/// text (architecture document §3.2).
///
/// Every node has exactly one provenance, given when the node is allocated.
/// A lowered source file has [`Provenance::Source`]; the declarations that a
/// compile-time block injects have [`Provenance::Injected`] (decision
/// 0014-transactions-and-compile-time-blocks, §1, decision
/// 0016-token-sequences-and-inject, §4). Later kinds of generated code may
/// add variants; the enum is therefore `#[non_exhaustive]`, and consumers
/// that only need a location should use [`Provenance::span`] instead of
/// matching.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Provenance {
    /// The node was written in source: the span covers its text.
    Source(Span),
    /// The node is part of a declaration that a compile-time block
    /// injected; every node of the declaration has it, the declaration
    /// included.
    Injected {
        /// The originating block, the injection site (language design
        /// record §15), also when a helper called by the block injected the
        /// node.
        block: ComptimeBlockId,
        /// The span of the `inject` call that injected the node, also when
        /// the call is in a helper.
        call: Span,
        /// The span of the node's tokens inside the token-sequence literal,
        /// if the sequence has source text. For tokens with different
        /// origins (decision 0021, §8), it runs from the first token's span
        /// to the last token's span if both lie in the same literal and in
        /// order, and is the first token's span otherwise; `None` if none
        /// of the node's tokens has a span.
        span: Option<Span>,
        /// The splice `$(…)` through which the node's first token came into
        /// the injected token sequence (decision 0021, §8): the splice that
        /// created it or the last one that took it over, from `$(` to `)`;
        /// `None` if the token is written in the injected literal.
        splice: Option<Span>,
    },
}

impl Provenance {
    /// The source span to which diagnostics about the node should point, if
    /// there is one.
    ///
    /// For a node written in source, the span of its text; for an injected
    /// node, the span of its tokens inside the literal, or `None` if the
    /// token sequence has no source text (then diagnostics use the
    /// originating block's span, decision
    /// 0014-transactions-and-compile-time-blocks, §1).
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        match self {
            Self::Source(span) => Some(*span),
            Self::Injected { span, .. } => *span,
        }
    }

    /// The splice `$(…)` through which the first token of an injected node
    /// came into the injected token sequence (decision 0021, §8), or `None`
    /// for a node written in source or written in the injected literal.
    ///
    /// A check of a name, for example, can point out that the name comes
    /// from this splice: for a token created by the splice, the node's span
    /// is the splice's span, and for a token taken over from another
    /// sequence, it is the token's span in its own literal.
    #[must_use]
    pub const fn splice(&self) -> Option<Span> {
        match self {
            Self::Source(_) => None,
            Self::Injected { splice, .. } => *splice,
        }
    }

    /// The originating compile-time block and the span of the `inject` call
    /// of an injected node, or `None` for a node written in source.
    #[must_use]
    pub const fn injection(&self) -> Option<(ComptimeBlockId, Span)> {
        match self {
            Self::Source(_) => None,
            Self::Injected { block, call, .. } => Some((*block, *call)),
        }
    }
}

#[cfg(test)]
mod tests {
    use backseat_base::{SourceMap, TextRange, TextSize};

    use super::*;

    #[test]
    fn source_provenance_has_its_span() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "42").unwrap();
        let span = Span::new(file, TextRange::new(TextSize::new(0), TextSize::new(2)));
        assert_eq!(Provenance::Source(span).span(), Some(span));
        assert_eq!(Provenance::Source(span).injection(), None);
    }

    #[test]
    fn injected_provenance_has_the_span_of_its_tokens_and_names_block_and_call() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "0123456789").unwrap();
        let span = |start, end| {
            Span::new(
                file,
                TextRange::new(TextSize::new(start), TextSize::new(end)),
            )
        };
        let block = ComptimeBlockId::new(1);
        let injected = Provenance::Injected {
            block,
            call: span(0, 9),
            span: Some(span(3, 5)),
            splice: None,
        };
        assert_eq!(injected.span(), Some(span(3, 5)));
        assert_eq!(injected.injection(), Some((block, span(0, 9))));
        assert_eq!(injected.splice(), None);
        let without_text = Provenance::Injected {
            block,
            call: span(0, 9),
            span: None,
            splice: Some(span(6, 8)),
        };
        assert_eq!(without_text.span(), None);
        assert_eq!(without_text.splice(), Some(span(6, 8)));
        assert_eq!(Provenance::Source(span(1, 2)).splice(), None);
    }
}
