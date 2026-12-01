//! Document symbols: the named declarations of a document.

use backseat_base::Span;
use backseat_syntax::Parse;
use backseat_syntax::cst::AstNode as _;

/// The kind of a [`DocumentSymbol`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum SymbolKind {
    /// A function declaration.
    Function,
}

/// A named declaration of a document, for an outline or symbol navigation.
///
/// Both spans refer to the [file](crate::Document::file) of the document
/// version the symbol comes from; see the
/// [crate documentation](crate#document-symbols).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocumentSymbol {
    /// The name, as written in the source.
    name: String,
    /// The kind of declaration.
    kind: SymbolKind,
    /// The range of the whole declaration.
    full_span: Span,
    /// The range of the name, within `full_span`.
    name_span: Span,
}

impl DocumentSymbol {
    /// The name, as written in the source; never empty.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The kind of declaration.
    #[must_use]
    pub const fn kind(&self) -> SymbolKind {
        self.kind
    }

    /// The range of the whole declaration: the range of its CST node, which
    /// excludes comments and whitespace before and after it.
    #[must_use]
    pub const fn full_span(&self) -> Span {
        self.full_span
    }

    /// The range of the name token, which lies within
    /// [`DocumentSymbol::full_span`].
    #[must_use]
    pub const fn name_span(&self) -> Span {
        self.name_span
    }
}

/// Collects the symbols of the CST of `parse`: one per function with a name,
/// in source order. Functions without a name are skipped.
pub(crate) fn document_symbols(parse: &Parse) -> Vec<DocumentSymbol> {
    let file = parse.file();
    parse
        .source_file()
        .functions()
        .filter_map(|function| {
            let name = function.name()?;
            Some(DocumentSymbol {
                name: name.text().to_owned(),
                kind: SymbolKind::Function,
                full_span: Span::new(file, function.syntax().text_range()),
                name_span: Span::new(file, name.text_range()),
            })
        })
        .collect()
}
