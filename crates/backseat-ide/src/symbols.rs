//! Document symbols: the named declarations of a document.

use backseat_base::Span;
use backseat_syntax::Parse;
use backseat_syntax::cst::{AstNode as _, ExternDecl, Function, SyntaxNode, SyntaxToken};

/// The kind of a [`DocumentSymbol`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum SymbolKind {
    /// A function declaration or an extern declaration (decision 0017,
    /// §10): both declare a function that can be called.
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

/// Collects the symbols of the CST of `parse`: one per function and per
/// extern declaration with a name, in source order. Declarations without a
/// name are skipped; parameters are not symbols.
pub(crate) fn document_symbols(parse: &Parse) -> Vec<DocumentSymbol> {
    let file = parse.file();
    parse
        .source_file()
        .syntax()
        .children()
        .filter_map(|node| {
            let (name, syntax) = declaration_name(node)?;
            Some(DocumentSymbol {
                name: name.text().to_owned(),
                kind: SymbolKind::Function,
                full_span: Span::new(file, syntax.text_range()),
                name_span: Span::new(file, name.text_range()),
            })
        })
        .collect()
}

/// The name token and the node of the declaration `node` if it is a
/// function or an extern declaration with a name.
fn declaration_name(node: SyntaxNode) -> Option<(SyntaxToken, SyntaxNode)> {
    let name = if let Some(function) = Function::cast(node.clone()) {
        function.name()
    } else {
        ExternDecl::cast(node.clone())?.name()
    };
    Some((name?, node))
}
