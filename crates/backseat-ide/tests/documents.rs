//! The document store: opening, changing and closing documents, version
//! handling, unknown documents, syntax diagnostics and document symbols,
//! including every prefix of the reference programs.
#![cfg(test)]

use backseat_base::{LineCol, Span, TextRange, TextSize};
use backseat_diagnostics::Severity;
use backseat_ide::{
    Document, DocumentError, DocumentId, DocumentStore, DocumentVersion, SymbolKind,
};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The reference program of Milestone 3a.1, `examples/hi.bs` (decision
/// 0017, #244): an extern declaration and a function with an unsafe block.
const FIRST_OUTPUT_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
";

/// A document identifier as the language server would pass it.
fn id() -> DocumentId {
    DocumentId::new("file:///home/user/answer.bs")
}

/// Shorthand for a version.
const fn version(number: i32) -> DocumentVersion {
    DocumentVersion::new(number)
}

/// The span `start..end` in the file of `document`.
fn span(document: &Document, start: u32, end: u32) -> Span {
    Span::new(
        document.file(),
        TextRange::new(TextSize::new(start), TextSize::new(end)),
    )
}

/// The symbols of `document` as `(name, full text, name text)` triples,
/// resolved through the document's source map.
fn resolved_symbols(document: &Document) -> Vec<(String, String, String)> {
    let sources = document.source_map();
    document
        .symbols()
        .iter()
        .map(|symbol| {
            (
                symbol.name().to_owned(),
                sources.resolve(symbol.full_span()).unwrap().to_owned(),
                sources.resolve(symbol.name_span()).unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn open_with_a_syntax_error_then_fix_it_then_close() {
    let mut store = DocumentStore::new();
    let text = "function main() I32 {\n    42\n}\n";

    let document = store.open(id(), text, version(1)).unwrap();
    assert_eq!(document.id(), &id());
    assert_eq!(document.version(), version(1));
    assert_eq!(document.text(), text);
    let diagnostics = document.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    let diagnostic = diagnostics.iter().next().unwrap();
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert_eq!(diagnostic.message(), "expected `~>`, found `I32`");
    let primary = diagnostic.primary_label().unwrap().span();
    assert_eq!(primary, span(document, 16, 19));
    let range = document.source_map().line_col_range(primary).unwrap();
    assert_eq!(
        (range.start(), range.end()),
        (LineCol::new(0, 16), LineCol::new(0, 19))
    );

    let document = store.change(&id(), REFERENCE_PROGRAM, version(2)).unwrap();
    assert_eq!(document.version(), version(2));
    assert_eq!(document.text(), REFERENCE_PROGRAM);
    assert!(document.diagnostics().is_empty());
    assert!(store.document(&id()).unwrap().diagnostics().is_empty());

    store.close(&id()).unwrap();
    assert_eq!(
        store.document(&id()).unwrap_err(),
        DocumentError::NotOpen(id())
    );
    // The identifier can be opened again after closing.
    let document = store.open(id(), "", version(1)).unwrap();
    assert!(document.diagnostics().is_empty());
    assert_eq!(document.symbols(), []);
}

#[test]
fn invalid_comptime_let_syntax_in_an_open_document() {
    // Decision 0009: the syntax diagnostics of compile-time syntax reach the
    // IDE through the existing path.
    let mut store = DocumentStore::new();
    let text = "function main() ~> I32 {\n    comptime let value = 42\n    comptime value\n}\n";
    let document = store.open(id(), text, version(1)).unwrap();
    let messages: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let label = diagnostic.primary_label().unwrap();
            let range = document.source_map().line_col_range(label.span()).unwrap();
            (
                diagnostic.message().to_owned(),
                label.message().map(str::to_owned),
                range.start(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        [(
            "expected `;`, found `comptime`".to_owned(),
            Some("expected `;`".to_owned()),
            LineCol::new(2, 4)
        )]
    );

    let text =
        "function main() ~> I32 {\n    comptime let value = comptime 42;\n    comptime value\n}\n";
    let document = store.change(&id(), text, version(2)).unwrap();
    let diagnostics = document.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    let diagnostic = diagnostics.iter().next().unwrap();
    assert_eq!(diagnostic.message(), "nested `comptime` is not allowed");
    assert_eq!(
        diagnostic
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0037")
    );
    let inner = text.rfind("comptime 42").unwrap();
    let inner = u32::try_from(inner).unwrap();
    assert_eq!(
        diagnostic.primary_label().unwrap().span(),
        span(document, inner, inner + 8)
    );
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label");
    };
    assert_eq!(secondary.span(), span(document, 29, 37));
    assert_eq!(secondary.message(), "compile-time context starts here");

    let text = "function main() ~> I32 {\n    comptime let value = 42;\n    comptime value\n}\n";
    let document = store.change(&id(), text, version(3)).unwrap();
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        resolved_symbols(document),
        [(
            "main".to_owned(),
            text.trim_end().to_owned(),
            "main".to_owned()
        )]
    );
}

#[test]
fn diagnostics_of_all_parsing_stages() {
    let mut store = DocumentStore::new();
    // A lexical error (`€`), a structural error (stray `}`) and an
    // expression error (`/`, which no module declares), in source order.
    let text = "function a() ~> I32 { € }\n}\nfunction b() ~> I32 { 1 / 2 }\n";
    let document = store.open(id(), text, version(0)).unwrap();
    let messages: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary_label().unwrap().span();
            (
                diagnostic.message(),
                document.source_map().resolve(span).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        [
            ("unexpected character `€` (U+20AC)", "€"),
            ("expected a declaration, found `}`", "}"),
            ("unknown operator `/`", "/"),
        ]
    );
}

#[test]
fn diagnostics_of_compile_time_blocks_and_token_sequences() {
    // The syntax diagnostics of decisions 0013 and 0016 are reported like
    // all others; a compile-time block is not a symbol.
    let mut store = DocumentStore::new();
    let text = "comptime answer();\ncomptime { comptime let x = 1; }\n\
                comptime { inject(`{ function f() ~> I32 { 1 } ); }\n";
    let document = store.open(id(), text, version(0)).unwrap();
    let messages: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary_label().unwrap().span();
            (
                diagnostic.message(),
                document.source_map().resolve(span).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        [
            ("expected `{`, found `answer`", "answer"),
            (
                "bindings are not supported in compile-time blocks yet",
                "comptime let"
            ),
            ("unclosed token sequence", "`{"),
        ]
    );
    assert_eq!(document.symbols(), []);
}

#[test]
fn symbols_of_the_reference_program() {
    let mut store = DocumentStore::new();
    let document = store.open(id(), REFERENCE_PROGRAM, version(1)).unwrap();
    assert!(document.diagnostics().is_empty());

    let symbols = document.symbols();
    let expected = [
        (
            "answer",
            SymbolKind::Function,
            span(document, 0, 35),
            span(document, 9, 15),
        ),
        (
            "main",
            SymbolKind::Function,
            span(document, 37, 76),
            span(document, 46, 50),
        ),
    ];
    let actual: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            (
                symbol.name(),
                symbol.kind(),
                symbol.full_span(),
                symbol.name_span(),
            )
        })
        .collect();
    assert_eq!(actual, expected);

    assert_eq!(
        resolved_symbols(document),
        [
            (
                "answer".to_owned(),
                "function answer() ~> I32 {\n    42\n}".to_owned(),
                "answer".to_owned()
            ),
            (
                "main".to_owned(),
                "function main() ~> I32 {\n    answer()\n}".to_owned(),
                "main".to_owned()
            ),
        ]
    );

    let sources = document.source_map();
    let main = &symbols[1];
    let full = sources.line_col_range(main.full_span()).unwrap();
    assert_eq!(
        (full.start(), full.end()),
        (LineCol::new(4, 0), LineCol::new(6, 1))
    );
    let name = sources.line_col_range(main.name_span()).unwrap();
    assert_eq!(
        (name.start(), name.end()),
        (LineCol::new(4, 9), LineCol::new(4, 13))
    );
}

#[test]
fn symbols_of_the_first_output_reference_program() {
    // The extern declaration is a function symbol from `unsafe` to `;`;
    // its parameter is not a child symbol.
    let mut store = DocumentStore::new();
    let document = store.open(id(), FIRST_OUTPUT_PROGRAM, version(1)).unwrap();
    assert!(document.diagnostics().is_empty());

    let symbols = document.symbols();
    let actual: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            (
                symbol.name(),
                symbol.kind(),
                symbol.full_span(),
                symbol.name_span(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (
                "putchar",
                SymbolKind::Function,
                span(document, 0, 46),
                span(document, 23, 30),
            ),
            (
                "main",
                SymbolKind::Function,
                span(document, 48, 167),
                span(document, 57, 61),
            ),
        ]
    );
    assert_eq!(
        resolved_symbols(document),
        [
            (
                "putchar".to_owned(),
                "unsafe extern function putchar(c: I32) ~> I32;".to_owned(),
                "putchar".to_owned()
            ),
            (
                "main".to_owned(),
                FIRST_OUTPUT_PROGRAM
                    .strip_prefix("unsafe extern function putchar(c: I32) ~> I32;\n\n")
                    .unwrap()
                    .trim_end()
                    .to_owned(),
                "main".to_owned()
            ),
        ]
    );

    let sources = document.source_map();
    let putchar = &symbols[0];
    let full = sources.line_col_range(putchar.full_span()).unwrap();
    assert_eq!(
        (full.start(), full.end()),
        (LineCol::new(0, 0), LineCol::new(0, 46))
    );
    let name = sources.line_col_range(putchar.name_span()).unwrap();
    assert_eq!(
        (name.start(), name.end()),
        (LineCol::new(0, 23), LineCol::new(0, 30))
    );
}

#[test]
fn functions_and_extern_declarations_are_interleaved_in_source_order() {
    let mut store = DocumentStore::new();
    let text = "function a() ~> I32 { 1 }\n\
                // A C function.\n\
                unsafe extern function b() ~> Unit; // trailing\n\
                comptime { unit }\n\
                function c(x: I32, y: I32) ~> I32 { x }\n\
                unsafe extern function d(x: I32) ~> I32;\n";
    let document = store.open(id(), text, version(1)).unwrap();
    assert!(document.diagnostics().is_empty());
    assert_eq!(
        resolved_symbols(document),
        [
            (
                "a".to_owned(),
                "function a() ~> I32 { 1 }".to_owned(),
                "a".to_owned()
            ),
            (
                "b".to_owned(),
                "unsafe extern function b() ~> Unit;".to_owned(),
                "b".to_owned()
            ),
            (
                "c".to_owned(),
                "function c(x: I32, y: I32) ~> I32 { x }".to_owned(),
                "c".to_owned()
            ),
            (
                "d".to_owned(),
                "unsafe extern function d(x: I32) ~> I32;".to_owned(),
                "d".to_owned()
            ),
        ]
    );
    assert!(
        document
            .symbols()
            .iter()
            .all(|symbol| symbol.kind() == SymbolKind::Function)
    );
}

#[test]
fn symbols_of_erroneous_extern_declarations() {
    let mut store = DocumentStore::new();
    // Without `unsafe`, the range starts at `extern`; a declaration without
    // a name is skipped; without `;`, the declaration ends at its last
    // token; a rejected `unsafe function` starts at `unsafe`.
    let text = "extern function a() ~> I32;\n\
                unsafe extern function (c: I32) ~> I32;\n\
                unsafe extern function b() ~> I32\n\
                unsafe function c() ~> I32 { 1 }\n";
    let document = store.open(id(), text, version(1)).unwrap();
    let codes: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str())
        .collect();
    assert_eq!(codes, ["E0052", "E0021", "E0021", "E0023"]);
    assert_eq!(
        resolved_symbols(document),
        [
            (
                "a".to_owned(),
                "extern function a() ~> I32;".to_owned(),
                "a".to_owned()
            ),
            (
                "b".to_owned(),
                "unsafe extern function b() ~> I32".to_owned(),
                "b".to_owned()
            ),
            (
                "c".to_owned(),
                "unsafe function c() ~> I32 { 1 }".to_owned(),
                "c".to_owned()
            ),
        ]
    );
}

#[test]
fn diagnostics_of_parameters_extern_declarations_and_unsafe_blocks() {
    // The syntax diagnostics of decision 0017 (a missing `unsafe`, a
    // parameter without a type, `unsafe` without `{`) are reported like
    // all others.
    let mut store = DocumentStore::new();
    let text = "extern function putchar(c: I32) ~> I32;\n\
                function f(x) ~> I32 { unsafe 1 }\n";
    let document = store.open(id(), text, version(0)).unwrap();
    let messages: Vec<_> = document
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary_label().unwrap().span();
            (
                diagnostic.code().unwrap().as_str(),
                diagnostic.message(),
                document.source_map().resolve(span).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        [
            (
                "E0052",
                "extern functions must be declared `unsafe`",
                "extern"
            ),
            ("E0021", "expected `:`, found `)`", ")"),
            ("E0021", "expected `{`, found `1`", "1"),
        ]
    );
}

#[test]
fn full_range_excludes_leading_comments() {
    let mut store = DocumentStore::new();
    let text = "// The answer.\n/* block */ function answer() ~> I32 { 42 } // trailing\n";
    let document = store.open(id(), text, version(1)).unwrap();
    assert_eq!(
        resolved_symbols(document),
        [(
            "answer".to_owned(),
            "function answer() ~> I32 { 42 }".to_owned(),
            "answer".to_owned()
        )]
    );
}

#[test]
fn symbols_of_erroneous_functions() {
    let mut store = DocumentStore::new();
    // A function without a name is skipped; a function with an unclosed
    // body extends to the end of the file.
    let text = "function () ~> I32 { 0 }\nfunction b() I32 { 1 }\nfunction c() ~> I32 { c()\n";
    let document = store.open(id(), text, version(1)).unwrap();
    assert_eq!(document.diagnostics().len(), 3);
    assert_eq!(
        resolved_symbols(document),
        [
            (
                "b".to_owned(),
                "function b() I32 { 1 }".to_owned(),
                "b".to_owned()
            ),
            (
                "c".to_owned(),
                "function c() ~> I32 { c()\n".to_owned(),
                "c".to_owned()
            ),
        ]
    );
}

#[test]
fn symbol_names_with_multi_byte_characters() {
    let mut store = DocumentStore::new();
    let text = "/* ä */ function größe() ~> I32 { 1 }";
    let document = store.open(id(), text, version(1)).unwrap();
    let symbols = document.symbols();
    let symbol = symbols.first().unwrap();
    assert_eq!(symbol.name(), "größe");
    let name = document
        .source_map()
        .line_col_range(symbol.name_span())
        .unwrap();
    assert_eq!(
        (name.start(), name.end()),
        (LineCol::new(0, 17), LineCol::new(0, 22))
    );
}

#[test]
fn every_prefix_of_the_reference_programs() {
    for (program, expected_names) in [
        (REFERENCE_PROGRAM.to_owned(), ["answer", "main"]),
        (REFERENCE_PROGRAM.replace('\n', "\r\n"), ["answer", "main"]),
        (FIRST_OUTPUT_PROGRAM.to_owned(), ["putchar", "main"]),
        (
            FIRST_OUTPUT_PROGRAM.replace('\n', "\r\n"),
            ["putchar", "main"],
        ),
    ] {
        let mut store = DocumentStore::new();
        store.open(id(), "", version(0)).unwrap();
        let mut number = 0;
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            number += 1;
            let prefix = program.get(..end).unwrap();
            let document = store.change(&id(), prefix, version(number)).unwrap();
            assert_eq!(document.text(), prefix);
            let sources = document.source_map();
            for diagnostic in document.diagnostics() {
                let span = diagnostic.primary_label().unwrap().span();
                assert_eq!(span.file(), document.file());
                sources.resolve(span).unwrap();
                sources.line_col_range(span).unwrap();
            }
            for symbol in document.symbols() {
                assert_ne!(symbol.name(), "");
                assert_eq!(sources.resolve(symbol.name_span()).unwrap(), symbol.name());
                assert!(
                    symbol
                        .full_span()
                        .range()
                        .contains_range(symbol.name_span().range())
                );
                sources.line_col_range(symbol.full_span()).unwrap();
            }
        }
        // The last change was the complete program.
        let document = store.document(&id()).unwrap();
        assert!(document.diagnostics().is_empty());
        let names: Vec<_> = document
            .symbols()
            .iter()
            .map(|symbol| symbol.name().to_owned())
            .collect();
        assert_eq!(names, expected_names);
    }
}

#[test]
fn changes_need_increasing_versions() {
    let mut store = DocumentStore::new();
    store
        .open(id(), "function a() ~> I32 { 1 }", version(5))
        .unwrap();

    for rejected in [version(5), version(4), version(-1)] {
        assert_eq!(
            store.change(&id(), "", rejected).unwrap_err(),
            DocumentError::VersionNotIncreasing {
                id: id(),
                current: version(5),
                new: rejected,
            }
        );
    }
    // The rejected changes left the document unchanged.
    let document = store.document(&id()).unwrap();
    assert_eq!(document.version(), version(5));
    assert_eq!(document.text(), "function a() ~> I32 { 1 }");

    // Versions need not be consecutive.
    let document = store.change(&id(), "", version(9)).unwrap();
    assert_eq!(document.version(), version(9));
    assert_eq!(document.text(), "");
}

#[test]
fn opening_an_open_document_is_rejected() {
    let mut store = DocumentStore::new();
    store
        .open(id(), "function a() ~> I32 { 1 }", version(1))
        .unwrap();
    assert_eq!(
        store.open(id(), "", version(2)).unwrap_err(),
        DocumentError::AlreadyOpen(id())
    );
    let document = store.document(&id()).unwrap();
    assert_eq!(document.version(), version(1));
    assert_eq!(document.text(), "function a() ~> I32 { 1 }");
}

#[test]
fn unknown_documents_are_errors() {
    let mut store = DocumentStore::new();
    let unknown = DocumentId::new("file:///unknown.bs");
    store.open(id(), "", version(1)).unwrap();

    let not_open = DocumentError::NotOpen(unknown.clone());
    assert_eq!(store.document(&unknown).unwrap_err(), not_open);
    assert_eq!(
        store.change(&unknown, "", version(2)).unwrap_err(),
        not_open
    );
    assert_eq!(store.close(&unknown).unwrap_err(), not_open);

    store.close(&id()).unwrap();
    assert_eq!(
        store.close(&id()).unwrap_err(),
        DocumentError::NotOpen(id())
    );
}

#[test]
fn documents_are_independent() {
    let mut store = DocumentStore::new();
    let a = DocumentId::new("a");
    let b = DocumentId::new("b");
    store
        .open(a.clone(), "function a() ~> I32 { 1 }", version(1))
        .unwrap();
    store
        .open(b.clone(), "function b() I32 { 1 }", version(7))
        .unwrap();
    store
        .change(&a, "function x() ~> I32 { 1 }", version(2))
        .unwrap();

    let document_a = store.document(&a).unwrap();
    let document_b = store.document(&b).unwrap();
    assert_eq!(document_a.symbols().first().unwrap().name(), "x");
    assert!(document_a.diagnostics().is_empty());
    assert_eq!(document_b.version(), version(7));
    assert_eq!(document_b.diagnostics().len(), 1);
    // The document identifier is the display name of its source file.
    assert_eq!(
        document_a
            .source_map()
            .get(document_a.file())
            .unwrap()
            .name(),
        "a"
    );

    store.close(&a).unwrap();
    assert!(store.document(&b).is_ok());
}
