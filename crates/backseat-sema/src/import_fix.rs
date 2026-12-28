//! The suggestions that add an import (decision 0028-ide-semantic-services,
//! §10): an `E0005` or `E0006` whose name another module exports carries,
//! for each exporting module, the insertion of `import <module>::<Name>;`
//! into the file of the module that uses the name.
//!
//! **Where the import goes**: in sorted position by the order of decision
//! 0025-modules-imports-and-the-scheduler, §18, before the first import
//! whose path sorts after it, together with the comments that move with
//! that import when the formatter sorts; otherwise after the last import's
//! line. Without imports, it goes before the first declaration or `init`
//! and the comments that directly touch it, after the file header (the
//! comments up to the last blank line before the first declaration, as the
//! formatter's `backseat-fmt/src/imports.rs` defines it), followed by one
//! blank line (owner answer 1 on #411). The edit inserts text only; it does
//! not reorder or format anything else.
//!
//! The file is lexed again for the position: a suggestion is made only
//! while a diagnostic is created, and the AST keeps no comments.

use std::cmp::Ordering;

use backseat_base::{FileId, ModulePath, Span, TextRange, TextSize, compare_paths};
use backseat_diagnostics::{Edit, Suggestion};
use backseat_syntax::{SyntaxKind, Token};

/// An import of the file's import section, as the tokens show it.
struct Written<'a> {
    /// The index of its `import` token.
    first: usize,
    /// The index of its last token: the `;`, or the last token of its path
    /// if it has no `;`.
    last: usize,
    /// The names of its path.
    path: Vec<&'a str>,
}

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
    let (offset, inserted) = insertion(file, text, &path)?;
    let at = Span::new(file, TextRange::empty(TextSize::new(offset)));
    Some(Suggestion::new(
        format!("import `{name}` from `{module}`"),
        Edit::new(at, inserted),
    ))
}

/// The byte offset in `text`, the text of `file`, at which the import of
/// `path` goes, and the text to insert there.
fn insertion(file: FileId, text: &str, path: &[&str]) -> Option<(u32, String)> {
    let lexed = backseat_syntax::lex(file, text).ok()?;
    let tokens = lexed.tokens();
    let token_text = |index: usize| {
        tokens
            .get(index)
            .map_or("", |&token| lexed.token_text(token))
    };
    let (imports, first_item) = import_section(tokens, token_text);
    // The line break of the file: `\r\n` if the file uses it.
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let import = format!("import {};", path.join("::"));
    let start = |index: usize| tokens.get(index).map(|token| token.range().start());
    let next = imports
        .iter()
        .position(|written| compare_paths(&written.path, path) == Ordering::Greater);
    match (next, imports.last()) {
        (Some(index), _) => {
            let block = match index
                .checked_sub(1)
                .and_then(|previous| imports.get(previous))
            {
                Some(previous) => {
                    let first = imports.get(index).map_or(0, |written| written.first);
                    leading_after(tokens, token_text, previous.last, first)
                }
                None => leading_block(tokens, token_text, imports.first()?.first),
            };
            let offset = line_start_before(text, start(block)?);
            Some((offset, format!("{import}{newline}")))
        }
        (None, Some(last)) => Some(after_line(tokens, token_text, last.last, &import, newline)),
        (None, None) => {
            let block = leading_block(tokens, token_text, first_item?);
            let offset = line_start_before(text, start(block)?);
            Some((offset, format!("{import}{newline}{newline}")))
        }
    }
}

/// The imports before the first declaration of the file with the tokens
/// `tokens`, and the index of the first token of that declaration (or of
/// `init`); `None` if the file has none.
fn import_section<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
) -> (Vec<Written<'a>>, Option<usize>) {
    let significant = |index: usize| {
        (index..tokens.len()).find(|&at| {
            tokens
                .get(at)
                .is_some_and(|token| !token.kind().is_trivia())
        })
    };
    let mut imports = Vec::new();
    let mut index = 0;
    loop {
        let Some(first) = significant(index) else {
            return (imports, None);
        };
        if tokens.get(first).map(|token| token.kind()) != Some(SyntaxKind::ImportKw) {
            return (imports, Some(first));
        }
        let mut written = Written {
            first,
            last: first,
            path: Vec::new(),
        };
        index = first + 1;
        while let Some(at) = significant(index) {
            match tokens.get(at).map(|token| token.kind()) {
                Some(SyntaxKind::Ident) => written.path.push(token_text(at)),
                Some(SyntaxKind::ColonColon) => {}
                Some(SyntaxKind::Semicolon) => {
                    written.last = at;
                    index = at + 1;
                    break;
                }
                // An erroneous import ends before the token that does not
                // belong to it.
                _ => break,
            }
            written.last = at;
            index = at + 1;
        }
        imports.push(written);
    }
}

/// The index of the first token of the comments that move with the item
/// starting at the token `item`, the first import or the first declaration:
/// the comments before it that no blank line separates from it (the rest is
/// the file header). The item itself if there are none.
fn leading_block<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    item: usize,
) -> usize {
    let mut block = item;
    let mut index = item;
    while let Some(previous) = index.checked_sub(1) {
        match tokens.get(previous).map(|token| token.kind()) {
            Some(SyntaxKind::Whitespace) if newlines(token_text(previous)) >= 2 => break,
            Some(SyntaxKind::Whitespace) => {}
            Some(SyntaxKind::LineComment | SyntaxKind::BlockComment) => block = previous,
            _ => break,
        }
        index = previous;
    }
    block
}

/// The index of the first token of the comments that move with the import
/// starting at the token `item`, whose previous import ends with the token
/// `previous`: the comments after the line of the previous import, which
/// keeps the comments on its line. The import itself if there are none.
fn leading_after<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    previous: usize,
    item: usize,
) -> usize {
    let line_end = (previous + 1..item).find(|&index| {
        tokens.get(index).map(|token| token.kind()) == Some(SyntaxKind::Whitespace)
            && newlines(token_text(index)) > 0
    });
    line_end
        .and_then(|end| {
            (end..item).find(|&index| {
                matches!(
                    tokens.get(index).map(|token| token.kind()),
                    Some(SyntaxKind::LineComment | SyntaxKind::BlockComment)
                )
            })
        })
        .unwrap_or(item)
}

/// Where `import` goes after the import ending with the token `last`, and
/// the text to insert: at the start of the next line, after the comments on
/// the import's line; directly after the import, on a line of its own, if
/// no line break follows before the next token or the end.
fn after_line<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    last: usize,
    import: &str,
    newline: &str,
) -> (u32, String) {
    for index in last + 1..tokens.len() {
        let Some(token) = tokens.get(index) else {
            break;
        };
        if !token.kind().is_trivia() {
            break;
        }
        if token.kind() == SyntaxKind::Whitespace
            && let Some(at) = token_text(index).find('\n')
        {
            let offset = u32::from(token.range().start()) + to_u32(at) + 1;
            return (offset, format!("{import}{newline}"));
        }
    }
    let end = tokens
        .get(last)
        .map_or(0, |token| u32::from(token.range().end()));
    (end, format!("{newline}{import}"))
}

/// The number of line breaks in the whitespace `text`.
fn newlines(text: &str) -> usize {
    text.matches('\n').count()
}

/// The start of the line of `offset` in `text` if only spaces and tabs
/// precede it on its line, else `offset`.
fn line_start_before(text: &str, offset: TextSize) -> u32 {
    let offset = u32::from(offset);
    let before = text.get(..offset as usize).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let indentation = before.get(line_start..).unwrap_or_default();
    if indentation.chars().all(|c| c == ' ' || c == '\t') {
        to_u32(line_start)
    } else {
        offset
    }
}

/// `value` as `u32`; offsets of a lexed text fit (it is at most `u32::MAX`
/// bytes long).
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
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
