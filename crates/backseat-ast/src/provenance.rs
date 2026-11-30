//! Provenance: where an AST node comes from.

use backseat_base::Span;

/// The origin of an AST node, used to associate diagnostics with source
/// text (architecture document §3.2).
///
/// Every node has exactly one provenance, given when the node is allocated.
/// Milestone 1 only lowers source text, so the only variant is
/// [`Provenance::Source`]. Generated code will add variants that name the
/// transformation responsible for a node; the enum is therefore
/// `#[non_exhaustive]`, and consumers that only need a location should use
/// [`Provenance::span`] instead of matching.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Provenance {
    /// The node was written in source: the span covers its text.
    Source(Span),
}

impl Provenance {
    /// The source span to which diagnostics about the node should point, if
    /// there is one.
    ///
    /// Every current provenance has a span; later kinds of provenance (for
    /// example code generated without a source location) may return `None`.
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        match self {
            Self::Source(span) => Some(*span),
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
    }
}
