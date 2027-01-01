//! Provenance: where an AST node comes from.

use backseat_base::Span;

use crate::id::{AttributeId, ClassId, ComptimeBlockId, ExprId, FunctionId, OperatorId};

/// The run that injected a node (decision 0026-initialization-hooks-and-edit-ownership, §10):
/// a compile-time block's run, a hook run or an attribute run (decision 0036-attributes, §12).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Origin {
    /// The run of a compile-time block (decision
    /// 0014-transactions-and-compile-time-blocks, §1): the injection site.
    Block(ComptimeBlockId),
    /// A hook run (decision 0026-initialization-hooks-and-edit-ownership,
    /// §7): the registration, named by its call of `on_class_complete`, and
    /// the class it ran for, into which it injects.
    Hook {
        /// The call of `on_class_complete` that registered the hook.
        registration: ExprId,
        /// The class for which the hook ran.
        class: ClassId,
    },
    /// An attribute run (decision 0036-attributes, §10, §12): the hook run of
    /// an attribute's handler for the class that the attribute stands
    /// before, into which it injects.
    Attribute {
        /// The attribute whose handler ran.
        attribute: AttributeId,
        /// The class for which the attribute ran.
        class: ClassId,
    },
}

impl Origin {
    /// The originating compile-time block, or `None` for a hook or attribute
    /// run.
    #[must_use]
    pub const fn block(self) -> Option<ComptimeBlockId> {
        match self {
            Self::Block(block) => Some(block),
            Self::Hook { .. } | Self::Attribute { .. } => None,
        }
    }

    /// The class of a hook or attribute run, into which it injects, or
    /// `None` for a block's run.
    #[must_use]
    pub const fn class(self) -> Option<ClassId> {
        match self {
            Self::Block(_) => None,
            Self::Hook { class, .. } | Self::Attribute { class, .. } => Some(class),
        }
    }
}

/// The origin of an AST node, used to associate diagnostics with source
/// text (architecture document §3.2).
///
/// Every node has exactly one provenance, given when the node is allocated.
/// A lowered source file has [`Provenance::Source`]; the declarations and
/// members that a compile-time block, a hook run or an attribute run
/// injects have [`Provenance::Injected`] (decision
/// 0014-transactions-and-compile-time-blocks, §1, decision
/// 0016-token-sequences-and-inject, §4, decision
/// 0026-initialization-hooks-and-edit-ownership, §10, decision
/// 0036-attributes, §12). Later kinds of generated code may
/// add variants; the enum is therefore `#[non_exhaustive]`, and consumers
/// that only need a location should use [`Provenance::span`] instead of
/// matching.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Provenance {
    /// The node was written in source: the span covers its text.
    Source(Span),
    /// The node is part of a declaration or member that a compile-time
    /// block, a hook run or an attribute run injected; every node of the
    /// declaration has it, the declaration included.
    Injected {
        /// The originating run: a block, the injection site (language
        /// design record §15), a hook run or an attribute run, also when a
        /// helper called by the run injected the node.
        origin: Origin,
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
    /// The node is part of the expansion of an operator use (decision
    /// 0034, §10): the output of the use's transformer, parsed and lowered
    /// as a detached subtree linked from the use.
    Expanded {
        /// The use, an [`Expr::Operator`](crate::Expr::Operator) node; a
        /// use in the output of another expansion has `Expanded`
        /// provenance itself, and a use in injected code `Injected`.
        use_: ExprId,
        /// The operator declaration that the use resolved to.
        operator: OperatorId,
        /// The transformer function that the expansion ran.
        transformer: FunctionId,
        /// The span of the node's tokens, by the rule of `Injected`: in the
        /// transformer's literal for tokens written there, at the use site
        /// for the tokens of an operand; `None` if no token has a span.
        span: Option<Span>,
        /// The splice through which the node's first token came into the
        /// output, as for `Injected`.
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
            Self::Injected { span, .. } | Self::Expanded { span, .. } => *span,
        }
    }

    /// The use, the operator declaration and the transformer of a node of
    /// an expansion (decision 0034, §10), or `None` for any other node.
    #[must_use]
    pub const fn expansion(&self) -> Option<(ExprId, OperatorId, FunctionId)> {
        match self {
            Self::Expanded {
                use_,
                operator,
                transformer,
                ..
            } => Some((*use_, *operator, *transformer)),
            Self::Source(_) | Self::Injected { .. } => None,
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
            Self::Injected { splice, .. } | Self::Expanded { splice, .. } => *splice,
        }
    }

    /// The originating run and the span of the `inject` call of an
    /// injected node, or `None` for a node written in source.
    #[must_use]
    pub const fn injection(&self) -> Option<(Origin, Span)> {
        match self {
            Self::Source(_) | Self::Expanded { .. } => None,
            Self::Injected { origin, call, .. } => Some((*origin, *call)),
        }
    }

    /// The originating compile-time block of a node that a block's run
    /// injected, or `None` for a node written in source or injected by a
    /// hook or attribute run.
    #[must_use]
    pub const fn injecting_block(&self) -> Option<ComptimeBlockId> {
        match self {
            Self::Injected {
                origin: Origin::Block(block),
                ..
            } => Some(*block),
            Self::Source(_) | Self::Injected { .. } | Self::Expanded { .. } => None,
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
            origin: Origin::Block(block),
            call: span(0, 9),
            span: Some(span(3, 5)),
            splice: None,
        };
        assert_eq!(injected.span(), Some(span(3, 5)));
        assert_eq!(
            injected.injection(),
            Some((Origin::Block(block), span(0, 9)))
        );
        assert_eq!(injected.injecting_block(), Some(block));
        assert_eq!(injected.splice(), None);
        let hook = Origin::Hook {
            registration: ExprId::new(3),
            class: ClassId::new(0),
        };
        let without_text = Provenance::Injected {
            origin: hook,
            call: span(0, 9),
            span: None,
            splice: Some(span(6, 8)),
        };
        assert_eq!(without_text.span(), None);
        assert_eq!(without_text.splice(), Some(span(6, 8)));
        assert_eq!(without_text.injection(), Some((hook, span(0, 9))));
        assert_eq!(without_text.injecting_block(), None);
        assert_eq!(hook.block(), None);
        assert_eq!(hook.class(), Some(ClassId::new(0)));
        let attribute = Origin::Attribute {
            attribute: AttributeId::new(2),
            class: ClassId::new(1),
        };
        assert_eq!(attribute.block(), None);
        assert_eq!(attribute.class(), Some(ClassId::new(1)));
        assert_eq!(Origin::Block(block).class(), None);
        assert_eq!(Origin::Block(block).block(), Some(block));
        assert_eq!(Provenance::Source(span(1, 2)).injecting_block(), None);
        assert_eq!(Provenance::Source(span(1, 2)).splice(), None);
    }
}
