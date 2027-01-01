//! Document symbols of the grammar declarations (decision 0032, §18; decision 0033, §15;
//! decision 0036, §17): an operator declaration is a symbol of kind `Operator` named by its
//! fixity and symbol (`infix <>`, `prefix -`), a precedence group one named by its name with the
//! detail "precedence group"; the prelude directive, imports and attributes are no symbols. The
//! declarations of `core` are the symbols of its virtual document.
#![cfg(test)]

use backseat_ide::{
    CORE_DOCUMENT_URI, Document, DocumentId, DocumentStore, DocumentVersion, SymbolKind,
    core_document,
};

/// The symbols of `document`, each as its kind, name, detail, the text of its full span and the
/// text of its name span.
fn symbols(document: &Document) -> Vec<String> {
    let sources = document.source_map();
    document
        .symbols()
        .iter()
        .map(|symbol| {
            format!(
                "{:?} {} ({}) `{}` name `{}`",
                symbol.kind(),
                symbol.name(),
                symbol.detail().unwrap_or("-"),
                sources.resolve(symbol.full_span()).unwrap(),
                sources.resolve(symbol.name_span()).unwrap(),
            )
        })
        .collect()
}

/// The symbols of `text`, opened as a single file.
fn symbols_of(text: &str) -> Vec<String> {
    let mut store = DocumentStore::new();
    let id = DocumentId::new("file:///home/user/digits.bs");
    let document = store.open(id, text, DocumentVersion::new(1)).unwrap();
    symbols(document)
}

#[test]
fn operators_and_groups_are_operator_symbols() {
    let text = "prelude = false;\n\nimport core::I32;\nimport digits::operator <>;\n\n\
                // The groups.\nexport precedence Joining above Low;\n\nprecedence Low;\n\n\
                export infix operator <> (Joining, left) = join;\n\nprefix operator - (Low) = \
                negate;\n\nfunction join() ~> I32 {\n    0\n}\n";
    assert_eq!(
        symbols_of(text),
        [
            "Operator Joining (precedence group) `export precedence Joining above Low;` name \
             `Joining`",
            "Operator Low (precedence group) `precedence Low;` name `Low`",
            "Operator infix <> (-) `export infix operator <> (Joining, left) = join;` name `<>`",
            "Operator prefix - (-) `prefix operator - (Low) = negate;` name `-`",
            "Function join (-) `function join() ~> I32 {\n    0\n}` name `join`",
        ]
    );
}

#[test]
fn attributes_are_no_symbols_and_are_left_out_of_the_ranges() {
    let text = "[[doc]]\nexport precedence Joining;\n\n[[doc]]\ninfix operator <> (Joining) = \
                join;\n";
    assert_eq!(
        symbols_of(text),
        [
            "Operator Joining (precedence group) `export precedence Joining;` name `Joining`",
            "Operator infix <> (-) `infix operator <> (Joining) = join;` name `<>`",
        ]
    );
}

#[test]
fn declarations_that_declare_nothing_are_no_symbols() {
    // A postfix operator (`E0023`, not supported yet), an invalid symbol (`E0076`, an invalid
    // operator symbol) and the contextual words used as ordinary names.
    let text = "postfix operator ! (G) = f;\n\ninfix operator ( (G) = f;\n\nfunction infix() ~> \
                I32 {\n    0\n}\n";
    assert_eq!(
        symbols_of(text),
        ["Function infix (-) `function infix() ~> I32 {\n    0\n}` name `infix`"]
    );
}

#[test]
fn the_declarations_of_core_are_the_symbols_of_its_virtual_document() {
    let document = core_document(CORE_DOCUMENT_URI).unwrap();
    assert!(document.diagnostics().is_empty());
    let symbols = document.symbols();
    let listed: Vec<(SymbolKind, &str)> = symbols
        .iter()
        .map(|symbol| (symbol.kind(), symbol.name()))
        .collect();
    assert!(listed.contains(&(SymbolKind::Class, "I32")), "{listed:?}");
    assert!(
        listed.contains(&(SymbolKind::Function, "inject")),
        "{listed:?}"
    );
    assert!(
        listed.contains(&(SymbolKind::Function, "add_i32")),
        "{listed:?}"
    );
    // The full span of a declaration leaves its intrinsic attribute out.
    let sources = document.source_map();
    let i32 = symbols
        .iter()
        .find(|symbol| symbol.name() == "I32")
        .unwrap();
    assert_eq!(
        sources.resolve(i32.full_span()).unwrap(),
        "export class I32;"
    );
    assert!(core_document("file:///core.bs").is_none());
}
