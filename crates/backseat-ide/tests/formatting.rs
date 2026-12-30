//! The formatting service: an open document is formatted exactly as by
//! `backseat fmt`, also with syntax errors, and an already formatted
//! document is unchanged.
#![cfg(test)]

use backseat_ide::{Document, DocumentId, DocumentStore, DocumentVersion, Formatting};

/// The reference program of Milestone 3a.1, `examples/hi.bs` (decision
/// 0017), which is formatted.
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

/// `examples/hi.bs` in a compressed form: the same tokens with as little
/// whitespace as possible.
const COMPRESSED_FIRST_OUTPUT_PROGRAM: &str = "unsafe extern function putchar(c:I32)~>I32;\
function main()~>I32{unsafe{putchar(72);putchar(105);putchar(10);0}}";

/// Opens `text` as a document of a new store and formats it; checks that
/// the result agrees with `backseat_fmt::format` and that formatting does
/// not change the document.
fn format(text: &str) -> Formatting {
    let mut store = DocumentStore::new();
    let id = DocumentId::new("file:///home/user/hi.bs");
    let document = store
        .open(id.clone(), text, DocumentVersion::new(1))
        .unwrap();
    let formatting = document.format().unwrap();
    assert_matches_the_formatter(document, &formatting);
    let document = store.document(&id).unwrap();
    assert_eq!(document.text(), text);
    assert_eq!(document.version(), DocumentVersion::new(1));
    formatting
}

/// Checks that `formatting` of `document` is the result of
/// `backseat_fmt::format` for the document's text.
fn assert_matches_the_formatter(document: &Document, formatting: &Formatting) {
    let formatted = backseat_fmt::format(
        document.file(),
        document.text(),
        &backseat_fmt::OperatorEnvironment::new(),
    )
    .unwrap();
    let expected = formatting.new_text().unwrap_or_else(|| document.text());
    assert_eq!(formatted.text(), expected);
}

#[test]
fn the_compressed_first_output_program_is_formatted_into_the_reference_program() {
    assert_eq!(
        format(COMPRESSED_FIRST_OUTPUT_PROGRAM),
        Formatting::Changed(FIRST_OUTPUT_PROGRAM.to_owned())
    );
}

#[test]
fn a_formatted_document_is_unchanged() {
    assert_eq!(format(FIRST_OUTPUT_PROGRAM), Formatting::Unchanged);
    assert_eq!(format("\n"), Formatting::Unchanged);
}

#[test]
fn an_empty_document_becomes_a_single_line_break() {
    // Decision 0008, §9: a file without elements is a single `\n`.
    assert_eq!(format(""), Formatting::Changed("\n".to_owned()));
}

#[test]
fn verbatim_regions_of_a_document_with_a_syntax_error_are_kept() {
    // The first function lacks its return type; it is kept as written,
    // together with the line break after it (decision 0008, §7), while the
    // second one is formatted.
    let text = "function   broken( ) {  1 }\nfunction answer()~>I32{42}";
    let formatting = format(text);
    assert_eq!(
        formatting,
        Formatting::Changed(
            "function   broken( ) {  1 }\nfunction answer() ~> I32 {\n    42\n}\n".to_owned()
        )
    );
}

#[test]
fn a_class_is_formatted() {
    // A class with an anonymous class, a path and a literal whose contents are class members
    // with a splice (decisions 0020, §12 and 0021, §15).
    let text = "class Pair{a:class{x:I32;};comptime{inject(`{ b: $(T); function size() ~> I32 { 2 } }`);}}\nfunction main()~>I32{Pair::size()}";
    assert_eq!(
        format(text),
        Formatting::Changed(
            "class Pair {\n    a: class {\n        x: I32;\n    };\n\n    comptime {\n        inject(`{\n            b: $(T);\n\n            function size() ~> I32 {\n                2\n            }\n        }`);\n    }\n}\n\nfunction main() ~> I32 {\n    Pair::size()\n}\n"
                .to_owned()
        )
    );
    assert_eq!(
        format(include_str!("../../../examples/reflect.bs")),
        Formatting::Unchanged
    );
}

#[test]
fn the_current_version_is_formatted() {
    let mut store = DocumentStore::new();
    let id = DocumentId::new("file:///home/user/hi.bs");
    store
        .open(id.clone(), FIRST_OUTPUT_PROGRAM, DocumentVersion::new(1))
        .unwrap();
    let document = store
        .change(
            &id,
            COMPRESSED_FIRST_OUTPUT_PROGRAM,
            DocumentVersion::new(2),
        )
        .unwrap();
    assert_eq!(
        document.format().unwrap().new_text(),
        Some(FIRST_OUTPUT_PROGRAM)
    );
}
