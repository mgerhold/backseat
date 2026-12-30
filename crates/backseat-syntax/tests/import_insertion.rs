//! Where the suggested edit of an import help inserts an import (decision 0028, §10; decision
//! 0033, §11): an operator import sorts with `operator <symbol>` as its last segment, among
//! name imports and other operator imports, and a prelude directive stays before the imports.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_syntax::import_insertion;

/// The text of `text` with the import of `path` inserted.
fn inserted(text: &str, path: &[&str]) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", text).unwrap();
    let (offset, import) = import_insertion(file, text, path).unwrap();
    let (before, after) = text.split_at(usize::from(offset));
    format!("{before}{import}{after}")
}

#[test]
fn an_operator_import_sorts_after_the_name_imports_of_its_module() {
    assert_eq!(
        inserted(
            "import digits::Joining;\nimport shapes::Point;\n\nfunction f() ~> I32 { 0 }\n",
            &["digits", "operator <>"],
        ),
        "import digits::Joining;\nimport digits::operator <>;\nimport shapes::Point;\n\n\
         function f() ~> I32 { 0 }\n"
    );
}

#[test]
fn written_operator_imports_are_read_with_their_symbol() {
    // `import a::operator +;` sorts before `a::operator <>`, `import a::operator ~~;` after it.
    assert_eq!(
        inserted(
            "import a::operator +;\nimport a::operator ~~;\n\nfunction f() ~> I32 { 0 }\n",
            &["a", "operator <>"],
        ),
        "import a::operator +;\nimport a::operator <>;\nimport a::operator ~~;\n\n\
         function f() ~> I32 { 0 }\n"
    );
}

#[test]
fn a_name_import_sorts_after_a_written_operator_import_of_an_earlier_module() {
    assert_eq!(
        inserted(
            "import a::operator <>;\n\nfunction f() ~> I32 { 0 }\n",
            &["b", "Point"],
        ),
        "import a::operator <>;\nimport b::Point;\n\nfunction f() ~> I32 { 0 }\n"
    );
}

#[test]
fn a_module_named_operator_is_a_name_segment() {
    // `operator` followed by `::` is a module name, not the operator part.
    assert_eq!(
        inserted(
            "import operator::Thing;\n\nfunction f() ~> I32 { 0 }\n",
            &["a", "operator <>"],
        ),
        "import a::operator <>;\nimport operator::Thing;\n\nfunction f() ~> I32 { 0 }\n"
    );
}

#[test]
fn the_prelude_directive_stays_before_the_imports() {
    assert_eq!(
        inserted(
            "prelude = false;\n\nfunction f() ~> I32 { 0 }\n",
            &["digits", "operator <>"],
        ),
        "prelude = false;\n\nimport digits::operator <>;\n\nfunction f() ~> I32 { 0 }\n"
    );
}
