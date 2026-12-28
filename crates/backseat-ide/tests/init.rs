//! Documents with an initialization `init { … }` (decision 0026, §15):
//! neither `init` nor its registrations are document symbols, and the
//! declarations after it keep theirs; formatting an open document formats
//! `init` like a compile-time block.
#![cfg(test)]

use backseat_ide::{Document, DocumentId, DocumentStore, DocumentVersion, Formatting, SymbolKind};

/// A module with imports, an initialization with registrations and
/// declarations after it.
const MODULE: &str = "import derive::add_fields;

// The hooks of this module.
init {
    on_class_complete(add_tag);
    on_class_complete(derive::add_fields);
}

function add_tag(T: Type) ~> Unit { }

class Point {
    x: I32;
}
";

/// Opens `text` as the document `file:///p/src/shapes.bs` in a new store.
fn open(text: &str) -> DocumentStore {
    let mut store = DocumentStore::new();
    store
        .open(
            DocumentId::new("file:///p/src/shapes.bs"),
            text,
            DocumentVersion::new(1),
        )
        .unwrap();
    store
}

/// The document of `store`.
fn document(store: &DocumentStore) -> &Document {
    store
        .document(&DocumentId::new("file:///p/src/shapes.bs"))
        .unwrap()
}

/// The `(kind, name)` of the symbols of `document` and their children, in
/// order, children indented.
fn symbols(document: &Document) -> Vec<(SymbolKind, String)> {
    let mut symbols = Vec::new();
    for symbol in document.symbols() {
        symbols.push((symbol.kind(), symbol.name().to_owned()));
        for child in symbol.children() {
            symbols.push((child.kind(), format!("  {}", child.name())));
        }
    }
    symbols
}

#[test]
fn init_and_its_registrations_are_not_symbols() {
    let store = open(MODULE);
    let document = document(&store);
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        symbols(document),
        [
            (SymbolKind::Function, "add_tag".to_owned()),
            (SymbolKind::Class, "Point".to_owned()),
            (SymbolKind::Field, "  x".to_owned()),
        ]
    );
}

#[test]
fn a_misplaced_and_a_second_init_are_not_symbols() {
    let store = open(
        "function main() ~> I32 { 0 }\ninit { on_class_complete(f); }\ninit { }\nfunction f(T: Type) ~> Unit { }\n",
    );
    let document = document(&store);
    assert!(!document.diagnostics().is_empty());
    assert_eq!(
        symbols(document),
        [
            (SymbolKind::Function, "main".to_owned()),
            (SymbolKind::Function, "f".to_owned()),
        ]
    );
}

#[test]
fn init_is_formatted_like_a_compile_time_block() {
    let store = open(
        "import derive::add_fields;\ninit{on_class_complete(add_tag);on_class_complete(derive::add_fields);}\nfunction add_tag(T: Type) ~> Unit { }\n",
    );
    assert_eq!(
        document(&store).format().unwrap(),
        Formatting::Changed("import derive::add_fields;\n\ninit {\n    on_class_complete(add_tag);\n    on_class_complete(derive::add_fields);\n}\n\nfunction add_tag(T: Type) ~> Unit { }\n".to_owned())
    );
}
