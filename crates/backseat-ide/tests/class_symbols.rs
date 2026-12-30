//! Document symbols of classes (decision 0020, §14): a class is a symbol of
//! kind `Class` with its fields and static functions as children, in member
//! order; compile-time blocks, anonymous classes and injected members are
//! not symbols.
#![cfg(test)]

use backseat_diagnostics::Diagnostic;
use backseat_ide::{Document, DocumentId, DocumentStore, DocumentSymbol, DocumentVersion};

/// The reference program of Milestone 3b, `examples/reflect.bs`.
const REFLECT: &str = include_str!("../../../examples/reflect.bs");

/// A document identifier as the language server would pass it.
fn id() -> DocumentId {
    DocumentId::new("file:///home/user/reflect.bs")
}

/// Opens `text` in a new store and returns the store.
fn open(text: &str) -> DocumentStore {
    let mut store = DocumentStore::new();
    store.open(id(), text, DocumentVersion::new(1)).unwrap();
    store
}

/// The symbols of `document` as an outline: one line per symbol, children
/// indented by two spaces after their parent, each with its kind, its name,
/// the text of its full span and the line/column range of its name (lines
/// and columns from 0). A full text that spans several lines is shown with
/// its first line and `…`.
fn outline(document: &Document) -> Vec<String> {
    let mut lines = Vec::new();
    for symbol in document.symbols() {
        outline_symbol(document, &symbol, 0, &mut lines);
    }
    lines
}

/// Appends the lines of `symbol` and its children at `depth` to `lines`.
fn outline_symbol(
    document: &Document,
    symbol: &DocumentSymbol,
    depth: usize,
    lines: &mut Vec<String>,
) {
    let sources = document.source_map();
    let full = sources.resolve(symbol.full_span()).unwrap();
    let full = match full.split_once('\n') {
        Some((first, _)) => format!("{first}…"),
        None => full.to_owned(),
    };
    let name = sources.line_col_range(symbol.name_span()).unwrap();
    lines.push(format!(
        "{}{:?} {} `{full}` name {}:{}-{}:{}",
        "  ".repeat(depth),
        symbol.kind(),
        symbol.name(),
        name.start().line(),
        name.start().column(),
        name.end().line(),
        name.end().column(),
    ));
    for child in symbol.children() {
        // The children lie within their parent.
        assert!(
            symbol
                .full_span()
                .range()
                .contains_range(child.full_span().range())
        );
        outline_symbol(document, child, depth + 1, lines);
    }
}

#[test]
fn symbols_of_the_reference_program_are_nested() {
    // `Point` has the children `x` and `y`; the compile-time block is not a
    // symbol, and neither is the static function `seen` it injects.
    let store = open(REFLECT);
    let document = store.document(&id()).unwrap();
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        outline(document),
        [
            "Class Point `class Point {…` name 0:6-0:11",
            "  Field x `x: I32;` name 1:4-1:5",
            "  Field y `y: I32;` name 11:4-11:5",
            "Function main `function main() ~> I32 {…` name 14:9-14:13",
        ]
    );

    // The class's range runs from `class` to its `}`.
    let symbols = document.symbols();
    let point = symbols.first().unwrap();
    let full = document
        .source_map()
        .line_col_range(point.full_span())
        .unwrap();
    assert_eq!((full.start().line(), full.start().column()), (0, 0));
    assert_eq!((full.end().line(), full.end().column()), (12, 1));
    assert!(
        point
            .children()
            .iter()
            .all(|child| child.children().is_empty())
    );
}

#[test]
fn static_functions_are_function_children_in_member_order() {
    let text = "class Counter {
    function zero() ~> I32 { 0 }
    count: I32;
    comptime { }
    function one() ~> I32 { 1 }
}
";
    let store = open(text);
    let document = store.document(&id()).unwrap();
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        outline(document),
        [
            "Class Counter `class Counter {…` name 0:6-0:13",
            "  Function zero `function zero() ~> I32 { 0 }` name 1:13-1:17",
            "  Field count `count: I32;` name 2:4-2:9",
            "  Function one `function one() ~> I32 { 1 }` name 4:13-4:16",
        ]
    );
}

#[test]
fn attributes_are_no_symbols_and_outside_the_symbol_ranges() {
    // Decision 0036, §17: a declaration's range starts at `export` or at its keyword, also
    // after attributes, malformed ones included.
    let text = "/// Doc.
[[derive::add_tag]]
[ [b] ]
export class Point {
    [[intrinsic::x]] x: I32;
    [[intrinsic::f]]
    function make() ~> I32 { 0 }
}
[[intrinsic::m]] [[c d]] function main() ~> I32 { 0 }
[[intrinsic::p]] unsafe extern function putchar(c: I32) ~> I32;
";
    let store = open(text);
    let document = store.document(&id()).unwrap();
    assert_eq!(
        outline(document),
        [
            "Class Point `export class Point {…` name 3:13-3:18",
            "  Field x `x: I32;` name 4:21-4:22",
            "  Function make `function make() ~> I32 { 0 }` name 6:13-6:17",
            "Function main `function main() ~> I32 { 0 }` name 8:34-8:38",
            "Function putchar `unsafe extern function putchar(c: I32) ~> I32;` name 9:40-9:47",
        ]
    );
}

#[test]
fn a_class_without_members_has_no_children() {
    let store = open("class Empty { comptime { } }");
    let document = store.document(&id()).unwrap();
    assert_eq!(
        outline(document),
        ["Class Empty `class Empty { comptime { } }` name 0:6-0:11"]
    );
}

#[test]
fn anonymous_classes_are_not_symbols() {
    // Neither the anonymous classes in a parameter type, a return type and
    // a body nor their members are symbols; the functions are.
    let text = "function make(x: class { a: I32; }) ~> class { b: I32; } {
    class { c: I32; function d() ~> I32 { 0 } }
}
class Outer {
    inner: class { e: I32; };
}
";
    let store = open(text);
    let document = store.document(&id()).unwrap();
    assert_eq!(
        outline(document),
        [
            "Function make `function make(x: class { a: I32; }) ~> class { b: I32; } {…` name 0:9-0:13",
            "Class Outer `class Outer {…` name 3:6-3:11",
            "  Field inner `inner: class { e: I32; };` name 4:4-4:9",
        ]
    );
}

#[test]
fn a_class_without_a_name_has_no_symbols() {
    // Owner preference on #340 (1): like a function without a name, a
    // class without a name (`E0021`) is not a symbol, and neither are its
    // members.
    let store = open("class { x: I32; function f() ~> I32 { 0 } }\nfunction g() ~> I32 { 1 }\n");
    let document = store.document(&id()).unwrap();
    let messages: Vec<_> = document
        .diagnostics()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(messages, ["expected a class name, found `{`"]);
    assert_eq!(
        outline(document),
        ["Function g `function g() ~> I32 { 1 }` name 1:9-1:10"]
    );
}

#[test]
fn erroneous_members_with_a_name_are_symbols() {
    // As for erroneous declarations, a member with a syntax error is a
    // symbol if it has a name. Unsupported members (a nested class and an
    // extern declaration, both `E0023`) are not symbols (owner preference
    // on #340 (2)); a member without a name and a stray token are not
    // either.
    let text = "class A {
    public z: I32;
    unsafe extern function h() ~> I32;
    class B { q: I32; }
    y: I32
    f: 42;
    : I32;
    function () ~> I32 { 0 }
    function g() I32 { 0 }
    42
}
";
    let store = open(text);
    let document = store.document(&id()).unwrap();
    let codes: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "E0023", "E0023", "E0023", "E0021", "E0021", "E0021", "E0021", "E0021", "E0021"
        ]
    );
    assert_eq!(
        outline(document),
        [
            "Class A `class A {…` name 0:6-0:7",
            "  Field z `public z: I32;` name 1:11-1:12",
            "  Field y `y: I32` name 4:4-4:5",
            "  Field f `f: 42;` name 5:4-5:5",
            "  Function g `function g() I32 { 0 }` name 8:13-8:14",
        ]
    );
}

#[test]
fn an_unclosed_class_ends_before_the_next_class() {
    // The unclosed `A` ends before `class B`, which is a symbol of its own
    // (decision 0020, §2).
    let text = "class A {\n    x: I32;\nclass B { y: I32; }\n";
    let store = open(text);
    let document = store.document(&id()).unwrap();
    assert_eq!(
        outline(document),
        [
            "Class A `class A {…` name 0:6-0:7",
            "  Field x `x: I32;` name 1:4-1:5",
            "Class B `class B { y: I32; }` name 2:6-2:7",
            "  Field y `y: I32;` name 2:10-2:11",
        ]
    );
    let symbols = document.symbols();
    let a = symbols.first().unwrap();
    assert_eq!(
        document.source_map().resolve(a.full_span()).unwrap(),
        "class A {\n    x: I32;"
    );
}

#[test]
fn every_prefix_of_the_reference_program() {
    // Every prefix of `examples/reflect.bs` (also with CRLF line endings)
    // gives symbols with names, whose name spans lie within their full spans
    // and whose children lie within their parents.
    for program in [REFLECT.to_owned(), REFLECT.replace('\n', "\r\n")] {
        let mut store = DocumentStore::new();
        store.open(id(), "", DocumentVersion::new(0)).unwrap();
        let mut number = 0;
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            number += 1;
            let prefix = program.get(..end).unwrap();
            let document = store
                .change(&id(), prefix, DocumentVersion::new(number))
                .unwrap();
            for symbol in document.symbols() {
                check_symbol(document, &symbol);
            }
        }
        let document = store.document(&id()).unwrap();
        let names: Vec<_> = document
            .symbols()
            .iter()
            .map(|symbol| {
                let children: Vec<_> = symbol.children().iter().map(DocumentSymbol::name).collect();
                format!("{} {children:?}", symbol.name())
            })
            .collect();
        assert_eq!(names, ["Point [\"x\", \"y\"]", "main []"]);
    }
}

/// Checks that `symbol` and its children have names that match their name
/// spans, which lie within their full spans, and that the children lie
/// within their parent.
fn check_symbol(document: &Document, symbol: &DocumentSymbol) {
    let sources = document.source_map();
    assert_ne!(symbol.name(), "");
    assert_eq!(sources.resolve(symbol.name_span()).unwrap(), symbol.name());
    assert!(
        symbol
            .full_span()
            .range()
            .contains_range(symbol.name_span().range())
    );
    for child in symbol.children() {
        assert!(
            symbol
                .full_span()
                .range()
                .contains_range(child.full_span().range())
        );
        check_symbol(document, child);
    }
}
