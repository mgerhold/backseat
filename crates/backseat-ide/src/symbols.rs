//! Document symbols: the named declarations of a document, with the
//! members of classes as children.

use backseat_base::{FileId, Span, TextRange};
use backseat_syntax::cst::{
    AstNode as _, Class, ExternDecl, Function, Member, SyntaxNode, SyntaxToken,
};
use backseat_syntax::{Parse, SyntaxKind};

/// The kind of a [`DocumentSymbol`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum SymbolKind {
    /// A function declaration, an extern declaration (decision 0017, §10)
    /// or a static function of a class (decision 0020, §14): each declares
    /// a function that can be called.
    Function,
    /// A class declaration (decision 0020, §14), whose fields and static
    /// functions are its children.
    Class,
    /// A field of a class (decision 0020, §14).
    Field,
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
    /// The symbols of the members of a class, in member order; empty for
    /// every other symbol.
    children: Vec<Self>,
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
    /// excludes comments and whitespace before and after it, without the
    /// attributes before it (decision 0036, §17): it starts at `export`, an
    /// access keyword or the declaration's keyword, as without attributes.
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

    /// The nested symbols: for a class, its fields and static functions in
    /// member order; empty for functions, extern declarations and fields.
    /// Their spans lie within [`DocumentSymbol::full_span`].
    #[must_use]
    pub fn children(&self) -> &[Self] {
        &self.children
    }
}

/// Collects the symbols of the CST of `parse`: one per function, extern
/// declaration and class with a name, in source order, with the fields and
/// static functions of each class as its children. Declarations without a
/// name are skipped; parameters, compile-time blocks, initializations and
/// anonymous classes are not symbols.
pub(crate) fn document_symbols(parse: &Parse) -> Vec<DocumentSymbol> {
    let file = parse.file();
    parse
        .source_file()
        .syntax()
        .children()
        .filter_map(|node| declaration_symbol(file, &node))
        .collect()
}

/// The symbol of the top-level declaration `node` if it is a function, an
/// extern declaration or a class with a name.
fn declaration_symbol(file: FileId, node: &SyntaxNode) -> Option<DocumentSymbol> {
    if let Some(function) = Function::cast(node.clone()) {
        return Some(symbol(file, SymbolKind::Function, &function.name()?, node));
    }
    if let Some(extern_decl) = ExternDecl::cast(node.clone()) {
        return Some(symbol(
            file,
            SymbolKind::Function,
            &extern_decl.name()?,
            node,
        ));
    }
    let class = Class::cast(node.clone())?;
    let mut symbol = symbol(file, SymbolKind::Class, &class.name()?, node);
    if let Some(body) = class.body() {
        symbol.children = body
            .members()
            .filter_map(|member| member_symbol(file, &member))
            .collect();
    }
    Some(symbol)
}

/// The symbol of the class member `member` if it is a field or a static
/// function with a name; compile-time blocks are not symbols.
fn member_symbol(file: FileId, member: &Member) -> Option<DocumentSymbol> {
    let (kind, name) = match member {
        Member::Field(field) => (SymbolKind::Field, field.name()?),
        Member::Function(function) => (SymbolKind::Function, function.name()?),
        Member::ComptimeBlock(_) => return None,
    };
    Some(symbol(file, kind, &name, member.syntax()))
}

/// A symbol of `kind` without children, named by the token `name`, for the
/// declaration `node`.
fn symbol(file: FileId, kind: SymbolKind, name: &SyntaxToken, node: &SyntaxNode) -> DocumentSymbol {
    // The attributes, and the malformed ones in error nodes, are left out
    // (decision 0036, §17).
    let start = node
        .children_with_tokens()
        .find(|element| {
            !element.kind().is_trivia()
                && !matches!(
                    element.kind(),
                    SyntaxKind::Attribute | SyntaxKind::ErrorNode
                )
        })
        .map_or_else(
            || node.text_range().start(),
            |element| element.text_range().start(),
        );
    let range = TextRange::new(start, node.text_range().end().max(start));
    DocumentSymbol {
        name: name.text().to_owned(),
        kind,
        full_span: Span::new(file, range),
        name_span: Span::new(file, name.text_range()),
        children: Vec::new(),
    }
}
