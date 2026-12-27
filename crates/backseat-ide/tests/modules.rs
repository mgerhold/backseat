//! Documents with imports and exported declarations, and project files
//! (decision 0025, §18 and §19): document symbols, syntax diagnostics and
//! formatting.
#![cfg(test)]

use backseat_ide::{
    Document, DocumentId, DocumentKind, DocumentStore, DocumentSymbol, DocumentVersion, Formatting,
    SymbolKind,
};

/// A module with imports and exported declarations of every form.
const MODULE: &str = "// The shapes.

import census::count; // the census
import derive::add_fields;

export class Point {
    x: I32;

    function seen() ~> I32 {
        1
    }
}

export unsafe extern function putchar(c: I32) ~> I32;

export function total() ~> I32 {
    count()
}

function helper() ~> I32 {
    0
}
";

/// Opens `text` as a document of `kind` in a new store.
fn open(kind: DocumentKind, name: &str, text: &str) -> DocumentStore {
    let mut store = DocumentStore::new();
    store
        .open_as(DocumentId::new(name), kind, text, DocumentVersion::new(1))
        .unwrap();
    store
}

/// The document `name` of `store`.
fn document<'s>(store: &'s DocumentStore, name: &str) -> &'s Document {
    store.document(&DocumentId::new(name)).unwrap()
}

/// The `(kind, name, full text)` of the symbols of `document` and their
/// children, in order, children indented.
fn symbols(document: &Document) -> Vec<(SymbolKind, String, String)> {
    let sources = document.source_map();
    let mut symbols = Vec::new();
    for symbol in document.symbols() {
        let text = sources.resolve(symbol.full_span()).unwrap();
        let first_line = text.lines().next().unwrap().to_owned();
        symbols.push((symbol.kind(), symbol.name().to_owned(), first_line));
        for child in symbol.children() {
            symbols.push((child.kind(), format!("  {}", child.name()), String::new()));
        }
    }
    symbols
}

/// The `(code, message)` of the diagnostics of `document`.
fn diagnostics(document: &Document) -> Vec<(String, String)> {
    document
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic
                    .code()
                    .map(|code| code.as_str().to_owned())
                    .unwrap_or_default(),
                diagnostic.message().to_owned(),
            )
        })
        .collect()
}

#[test]
fn imports_are_not_symbols_and_exported_declarations_are() {
    let store = open(DocumentKind::SourceFile, "file:///p/src/shapes.bs", MODULE);
    let document = document(&store, "file:///p/src/shapes.bs");
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        symbols(document),
        [
            (
                SymbolKind::Class,
                "Point".to_owned(),
                "export class Point {".to_owned()
            ),
            (SymbolKind::Field, "  x".to_owned(), String::new()),
            (SymbolKind::Function, "  seen".to_owned(), String::new()),
            (
                SymbolKind::Function,
                "putchar".to_owned(),
                "export unsafe extern function putchar(c: I32) ~> I32;".to_owned()
            ),
            (
                SymbolKind::Function,
                "total".to_owned(),
                "export function total() ~> I32 {".to_owned()
            ),
            (
                SymbolKind::Function,
                "helper".to_owned(),
                "function helper() ~> I32 {".to_owned()
            ),
        ]
    );
}

#[test]
fn a_module_with_imports_is_formatted_with_sorted_imports() {
    let store = open(
        DocumentKind::SourceFile,
        "file:///p/src/main.bs",
        "import shapes::Point;\nimport census::count;\nfunction main() ~> I32 { 0 }\n",
    );
    let main = document(&store, "file:///p/src/main.bs");
    assert_eq!(
        main.format().unwrap(),
        Formatting::Changed(
            "import census::count;\nimport shapes::Point;\n\nfunction main() ~> I32 {\n    0\n}\n"
                .to_owned()
        )
    );
    let store = open(DocumentKind::SourceFile, "file:///p/src/shapes.bs", MODULE);
    assert_eq!(
        document(&store, "file:///p/src/shapes.bs")
            .format()
            .unwrap(),
        Formatting::Unchanged
    );
}

#[test]
fn a_project_file_is_parsed_as_a_project_file() {
    let name = "file:///p/project.bs";
    let mut store = open(
        DocumentKind::ProjectFile,
        name,
        "// The demo.\nproject shapes_demo;\n",
    );
    let project = document(&store, name);
    assert_eq!(project.kind(), DocumentKind::ProjectFile);
    assert!(project.diagnostics().is_empty());
    // The `project` declaration is not a symbol.
    assert_eq!(project.symbols(), Vec::<DocumentSymbol>::new());
    assert_eq!(project.format().unwrap(), Formatting::Unchanged);

    // A change keeps the kind: the diagnostics are those of the project-file
    // entry (`E0063` for a function), not of a source file.
    let id = DocumentId::new(name);
    let changed = store
        .change(
            &id,
            "project shapes_demo;\nfunction main() ~> I32 { 0 }\n",
            DocumentVersion::new(2),
        )
        .unwrap();
    assert_eq!(changed.kind(), DocumentKind::ProjectFile);
    assert_eq!(
        diagnostics(changed),
        [(
            "E0063".to_owned(),
            "the project file contains only the `project` declaration".to_owned()
        )]
    );
    assert_eq!(changed.symbols(), Vec::<DocumentSymbol>::new());
}

#[test]
fn the_same_text_as_a_source_file_reports_the_declaration() {
    // Outside `project.bs`, the declaration is `E0063` (decision 0025, §1).
    let store = open(
        DocumentKind::SourceFile,
        "file:///p/src/project.bs",
        "project shapes_demo;\n",
    );
    let document = document(&store, "file:///p/src/project.bs");
    assert_eq!(document.kind(), DocumentKind::SourceFile);
    assert_eq!(
        diagnostics(document),
        [(
            "E0063".to_owned(),
            "a `project` declaration is only allowed in `project.bs`".to_owned()
        )]
    );
}

#[test]
fn a_project_file_is_formatted_with_the_project_file_entry() {
    let name = "file:///p/project.bs";
    let store = open(
        DocumentKind::ProjectFile,
        name,
        "\n// The demo.\n\n\nproject   shapes_demo ; // name\n\n",
    );
    let project = document(&store, name);
    assert_eq!(
        project.format().unwrap(),
        Formatting::Changed("// The demo.\n\nproject shapes_demo; // name\n".to_owned())
    );
    // An erroneous project file is kept verbatim.
    let store = open(DocumentKind::ProjectFile, name, "project  shapes-demo;\n");
    let project = document(&store, name);
    assert_eq!(
        diagnostics(project),
        [("E0021".to_owned(), "expected `;`, found `-`".to_owned())]
    );
    assert_eq!(project.format().unwrap(), Formatting::Unchanged);
}

#[test]
fn documents_are_source_files_by_default() {
    let mut store = DocumentStore::new();
    let id = DocumentId::new("file:///p/project.bs");
    let document = store
        .open(id, "project shapes_demo;\n", DocumentVersion::new(1))
        .unwrap();
    assert_eq!(document.kind(), DocumentKind::SourceFile);
    assert_eq!(DocumentKind::default(), DocumentKind::SourceFile);
}
