//! The suggestions that add an import (decision 0028-ide-semantic-services,
//! §10): an `E0005` or `E0006` whose name another module exports carries,
//! for each exporting module, the insertion of `import <module>::<Name>;`
//! into the file of the module that uses the name.
//!
//! Where the import goes is decided by `backseat_syntax::import_insertion`,
//! which the import help of `E0024` (an inactive operator, decision 0033,
//! §11) shares. The file is lexed again for the position: a suggestion is
//! made only while a diagnostic is created, and the AST keeps no comments.

use backseat_base::{FileId, ModulePath, Span, TextRange};
use backseat_diagnostics::{Edit, Suggestion};

/// The suggestion to import `name` from the module `module` into the file
/// `file` with the text `text`: the message ``import `Point` from `shapes` ``
/// and the insertion of `import shapes::Point;`. `None` if the text cannot
/// be lexed or has no declaration.
pub(crate) fn import_suggestion(
    file: FileId,
    text: &str,
    module: &ModulePath,
    name: &str,
) -> Option<Suggestion> {
    let path: Vec<&str> = module
        .segments()
        .iter()
        .map(String::as_str)
        .chain([name])
        .collect();
    let (offset, inserted) = backseat_syntax::import_insertion(file, text, &path)?;
    let at = Span::new(file, TextRange::empty(offset));
    Some(Suggestion::new(
        format!("import `{name}` from `{module}`"),
        Edit::new(at, inserted),
    ))
}

#[cfg(test)]
mod tests {
    use backseat_base::SourceMap;

    use super::*;

    /// The text `text` with the import of `path` (written `a::b::Name`)
    /// inserted where the suggestion puts it.
    fn inserted(text: &str, path: &str) -> String {
        let mut sources = SourceMap::new();
        let file = sources.add("src/census.bs", text).unwrap();
        let mut segments: Vec<&str> = path.split("::").collect();
        let name = segments.pop().unwrap();
        let module = ModulePath::new(segments);
        let suggestion = import_suggestion(file, text, &module, name).unwrap();
        let [edit] = suggestion.edits() else {
            panic!("expected one edit");
        };
        assert_eq!(edit.span().file(), file);
        assert!(edit.span().range().is_empty());
        let at = usize::try_from(u32::from(edit.span().range().start())).unwrap();
        let (before, after) = text.split_at(at);
        format!("{before}{}{after}", edit.new_text())
    }

    #[test]
    fn the_message_names_the_declaration_and_the_module() {
        let mut sources = SourceMap::new();
        let text = "function f() {}\n";
        let file = sources.add("a.bs", text).unwrap();
        let module = ModulePath::new(["geometry", "shapes"]);
        let suggestion = import_suggestion(file, text, &module, "Point").unwrap();
        assert_eq!(
            suggestion.message(),
            "import `Point` from `geometry::shapes`"
        );
        assert_eq!(
            suggestion.edits().first().unwrap().new_text(),
            "import geometry::shapes::Point;\n\n"
        );
    }

    #[test]
    fn without_imports_it_goes_before_the_first_declaration_with_a_blank_line() {
        assert_eq!(
            inserted(
                "export function count() ~> I32 {\n    0\n}\n",
                "shapes::Point"
            ),
            "import shapes::Point;\n\nexport function count() ~> I32 {\n    0\n}\n"
        );
        assert_eq!(
            inserted("\n\ninit {\n}\n", "shapes::Point"),
            "\n\nimport shapes::Point;\n\ninit {\n}\n"
        );
    }

    #[test]
    fn a_comment_that_touches_the_first_declaration_stays_with_it() {
        // The example "An import quick fix" of decision 0028: at 1:1.
        assert_eq!(
            inserted(
                "// src/census.bs\nexport function count() ~> I32 {\n    Point::fields()\n}\n",
                "shapes::Point"
            ),
            "import shapes::Point;\n\n// src/census.bs\nexport function count() ~> I32 {\n    \
             Point::fields()\n}\n"
        );
    }

    #[test]
    fn without_imports_it_goes_after_the_file_header() {
        assert_eq!(
            inserted(
                "// Census.\n/* (c) */\n\n// Counts.\nfunction count() {}\n",
                "shapes::Point"
            ),
            "// Census.\n/* (c) */\n\nimport shapes::Point;\n\n// Counts.\nfunction count() {}\n"
        );
        assert_eq!(
            inserted("// Census.\n\nfunction count() {}\n", "shapes::Point"),
            "// Census.\n\nimport shapes::Point;\n\nfunction count() {}\n"
        );
    }

    #[test]
    fn it_goes_before_the_first_import_that_sorts_after_it() {
        let text = "import census::count;\nimport shapes::geometry::area;\n\nfunction f() {}\n";
        assert_eq!(
            inserted(text, "shapes::Point"),
            "import census::count;\nimport shapes::Point;\nimport shapes::geometry::area;\n\n\
             function f() {}\n"
        );
        assert_eq!(
            inserted(text, "a::b"),
            "import a::b;\nimport census::count;\nimport shapes::geometry::area;\n\nfunction f() \
             {}\n"
        );
    }

    #[test]
    fn it_goes_before_the_comments_that_move_with_the_next_import() {
        let text = "// Header.\n\n// First.\nimport b::x;\n\n// Third.\nimport d::x; // d\n// \
                    Fourth.\nimport e::x;\n\nfunction f() {}\n";
        assert_eq!(
            inserted(text, "a::x"),
            "// Header.\n\nimport a::x;\n// First.\nimport b::x;\n\n// Third.\nimport d::x; // \
             d\n// Fourth.\nimport e::x;\n\nfunction f() {}\n"
        );
        assert_eq!(
            inserted(text, "c::x"),
            "// Header.\n\n// First.\nimport b::x;\n\nimport c::x;\n// Third.\nimport d::x; // \
             d\n// Fourth.\nimport e::x;\n\nfunction f() {}\n"
        );
        assert_eq!(
            inserted(text, "d::y"),
            "// Header.\n\n// First.\nimport b::x;\n\n// Third.\nimport d::x; // d\nimport \
             d::y;\n// Fourth.\nimport e::x;\n\nfunction f() {}\n"
        );
    }

    #[test]
    fn it_goes_after_the_line_of_the_last_import() {
        assert_eq!(
            inserted(
                "import a::x; /* a\n */ // a\n\nfunction f() {}\n",
                "shapes::Point"
            ),
            "import a::x; /* a\n */ // a\nimport shapes::Point;\n\nfunction f() {}\n"
        );
        assert_eq!(
            inserted("import a::x;", "b::y"),
            "import a::x;\nimport b::y;"
        );
        assert_eq!(
            inserted("import a::x; function f() {}\n", "b::y"),
            "import a::x;\nimport b::y; function f() {}\n"
        );
    }

    #[test]
    fn imports_on_one_line_and_indented_imports_are_kept() {
        assert_eq!(
            inserted("import a::x; import c::x;\n\nfunction f() {}\n", "b::x"),
            "import a::x; import b::x;\nimport c::x;\n\nfunction f() {}\n"
        );
        assert_eq!(
            inserted("  import c::x;\n\nfunction f() {}\n", "b::x"),
            "import b::x;\n  import c::x;\n\nfunction f() {}\n"
        );
    }

    #[test]
    fn an_erroneous_import_ends_before_the_token_that_does_not_belong_to_it() {
        assert_eq!(
            inserted("import a::\nfunction f() {}\n", "b::y"),
            "import a::\nimport b::y;\nfunction f() {}\n"
        );
    }

    #[test]
    fn the_line_break_of_the_file_is_used() {
        assert_eq!(
            inserted("import a::x;\r\n\r\nfunction f() {}\r\n", "b::y"),
            "import a::x;\r\nimport b::y;\r\n\r\nfunction f() {}\r\n"
        );
        assert_eq!(
            inserted("function f() {}\r\n", "b::y"),
            "import b::y;\r\n\r\nfunction f() {}\r\n"
        );
    }

    #[test]
    fn a_file_without_declarations_gets_no_suggestion() {
        let mut sources = SourceMap::new();
        let text = "// Nothing.\n";
        let file = sources.add("a.bs", text).unwrap();
        assert_eq!(
            import_suggestion(file, text, &ModulePath::new(["a"]), "x"),
            None
        );
    }
}
