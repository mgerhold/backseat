//! Smoke tests of the terminal renderer: rendered output is compared with
//! reviewed `insta` snapshots in `tests/snapshots/`.
//!
//! All tests render without color, so the snapshots contain no escape
//! sequences. File names are short relative names, never absolute paths.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::{
    ColorMode, Diagnostic, Diagnostics, Edit, PrimaryLabel, Renderer, Suggestion,
};

/// Span of the byte range `start..end` in `file`.
fn span(file: FileId, start: u32, end: u32) -> Span {
    Span::new(
        file,
        TextRange::new(TextSize::new(start), TextSize::new(end)),
    )
}

/// Span of the first occurrence of `needle` in `file`.
fn span_of(sources: &SourceMap, file: FileId, needle: &str) -> Span {
    let text = sources.get(file).unwrap().text();
    let start = text.find(needle).unwrap();
    span(
        file,
        u32::try_from(start).unwrap(),
        u32::try_from(start + needle.len()).unwrap(),
    )
}

/// Renders `diagnostic` without color.
fn render(sources: &SourceMap, diagnostic: &Diagnostic) -> String {
    let mut output = Vec::new();
    Renderer::new(sources, ColorMode::Disabled)
        .render(diagnostic, &mut output)
        .unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn error_with_primary_label() {
    let mut sources = SourceMap::new();
    let file = sources
        .add(
            "main.bs",
            "function main() ~> I32 {\n    let answer = missing();\n    answer\n}\n",
        )
        .unwrap();
    let call = span_of(&sources, file, "missing");
    let diagnostic = Diagnostic::error("cannot find function `missing`")
        .with_primary_label_message(call, "not found in this scope");

    let output = render(&sources, &diagnostic);

    assert!(output.contains("main.bs:2:18"));
    assert!(output.contains("not found in this scope"));
    insta::assert_snapshot!(output);
}

#[test]
fn all_parts_are_shown() {
    let mut sources = SourceMap::new();
    let file = sources
        .add(
            "main.bs",
            "function main() ~> I32 {\n    let flag: Bool = true;\n    flag\n}\n",
        )
        .unwrap();
    let diagnostic = Diagnostic::error("mismatched return type")
        .with_code("type-mismatch")
        .with_primary_label_message(span_of(&sources, file, "flag\n}"), "expected `I32`")
        .with_secondary_label(span_of(&sources, file, "I32"), "return type declared here")
        .with_secondary_label(span_of(&sources, file, "Bool"), "`flag` has type `Bool`")
        .with_help("convert the value with `to_i32()`")
        .with_note("`main` must return `I32`")
        .with_note("the value of `main` is the exit status");

    insta::assert_snapshot!(render(&sources, &diagnostic));
}

#[test]
fn suggestions_do_not_change_the_output() {
    let mut sources = SourceMap::new();
    let file = sources
        .add(
            "census.bs",
            "export function count() ~> I32 {\n    Point::fields()\n}\n",
        )
        .unwrap();
    let diagnostic = Diagnostic::error("unknown type `Point`")
        .with_code("E0006")
        .with_primary_label_message(span_of(&sources, file, "Point"), "not declared")
        .with_help("import it: `import shapes::Point;`");
    let suggested = diagnostic.clone().with_suggestion(Suggestion::new(
        "import `Point` from `shapes`",
        Edit::new(span(file, 0, 0), "import shapes::Point;\n\n"),
    ));

    assert_ne!(suggested, diagnostic);
    assert_eq!(render(&sources, &suggested), render(&sources, &diagnostic));
}

#[test]
fn warning_and_note_severities() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "let unused = 1;\n").unwrap();
    let name = span_of(&sources, file, "unused");

    let warning = Diagnostic::warning("unused variable `unused`").with_primary_span(name);
    let note = Diagnostic::note("`unused` is declared here").with_primary_span(name);
    let diagnostics: Diagnostics = [warning, note].into_iter().collect();

    let mut output = Vec::new();
    Renderer::new(&sources, ColorMode::Disabled)
        .render_all(&diagnostics, &mut output)
        .unwrap();
    let output = String::from_utf8(output).unwrap();

    assert!(output.starts_with("Warning: unused variable `unused`\n"));
    assert!(output.contains("\nNote: `unused` is declared here\n"));
    insta::assert_snapshot!(output);
}

#[test]
fn multi_byte_characters_before_and_inside_the_label() {
    let mut sources = SourceMap::new();
    // Two-, three- and four-byte characters before the label, and a
    // four-byte (double-width) and a two-byte character inside it.
    let file = sources
        .add("unicode.bs", "// grüße €\nlet ä€ = \"😀ö\" + größe;\n")
        .unwrap();
    let literal = span_of(&sources, file, "\"😀ö\"");
    let name = span_of(&sources, file, "größe");
    let diagnostic = Diagnostic::error("cannot add a string and a number")
        .with_primary_label_message(literal, "this is a string")
        .with_secondary_label(name, "this is a number");

    let output = render(&sources, &diagnostic);

    // The column is counted in characters: `let ä€ = ` has 9 characters but
    // 12 bytes.
    let line_col = sources.line_col_range(literal).unwrap().start().to_string();
    assert_eq!(line_col, "2:10");
    assert!(output.contains("unicode.bs:2:10"));
    insta::assert_snapshot!(output);
}

#[test]
fn labels_in_two_files() {
    let mut sources = SourceMap::new();
    let main = sources
        .add("src/main.bs", "function main() ~> I32 {\n    answer()\n}\n")
        .unwrap();
    let lib = sources
        .add("src/lib.bs", "function answer() ~> Bool {\n    true\n}\n")
        .unwrap();
    let diagnostic = Diagnostic::error("mismatched return type")
        .with_primary_label_message(
            span_of(&sources, main, "answer()"),
            "expected `I32`, found `Bool`",
        )
        .with_secondary_label(span_of(&sources, lib, "Bool"), "return type declared here");

    let output = render(&sources, &diagnostic);

    assert!(output.contains("src/main.bs:2:5"));
    assert!(output.contains("src/lib.bs:1:22"));
    insta::assert_snapshot!(output);
}

#[test]
fn line_numbers_follow_the_source_map() {
    let mut sources = SourceMap::new();
    // U+2028 and a lone `\r` do not end a line in the source map, so the
    // label is on line 2.
    let file = sources
        .add("breaks.bs", "a\u{2028}b\rc\r\nlet x = y;\n")
        .unwrap();
    let name = span_of(&sources, file, "y");
    let diagnostic = Diagnostic::error("cannot find `y`").with_primary_span(name);

    let output = render(&sources, &diagnostic);

    let line_col = sources.line_col_range(name).unwrap().start().to_string();
    assert_eq!(line_col, "2:9");
    assert!(output.contains("breaks.bs:2:9"));
    insta::assert_snapshot!(output);
}

#[test]
fn diagnostic_without_primary_label() {
    let sources = SourceMap::new();
    let diagnostic = Diagnostic::error("cannot find a linker")
        .with_code("no-linker")
        .with_help("install a C toolchain")
        .with_note("searched the directories in `PATH`\nand the configured toolchain");

    insta::assert_snapshot!(render(&sources, &diagnostic));
}

#[test]
fn diagnostic_with_only_a_secondary_label() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "use missing;\n").unwrap();
    let diagnostic = Diagnostic::warning("unused import")
        .with_secondary_label(span_of(&sources, file, "missing"), "imported here");

    let output = render(&sources, &diagnostic);

    assert!(output.contains("main.bs:1:5"));
    insta::assert_snapshot!(output);
}

#[test]
fn invalid_spans() {
    let mut other_sources = SourceMap::new();
    other_sources.add("a.bs", "a").unwrap();
    let unknown = other_sources.add("b.bs", "b").unwrap();

    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "let ä = 1;\n").unwrap();
    let diagnostic = Diagnostic::error("broken locations")
        .with_primary_label(PrimaryLabel::new(span(unknown, 0, 1)))
        .with_secondary_label(span(file, 5, 6), "inside `ä`")
        .with_secondary_label(span(file, 0, 100), "beyond the end")
        .with_help("this diagnostic has no drawable label");

    let output = render(&sources, &diagnostic);

    assert!(!output.contains("FileId("));
    assert_eq!(output.matches("`main.bs`").count(), 2);
    insta::assert_snapshot!(output);
}

#[test]
fn invalid_primary_span_with_valid_secondary_label() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "let x = 1;\n").unwrap();
    let diagnostic = Diagnostic::error("partly broken locations")
        .with_primary_label_message(span(file, 4, 50), "beyond the end")
        .with_secondary_label(span_of(&sources, file, "x"), "still shown");

    let output = render(&sources, &diagnostic);

    assert!(output.contains("main.bs:1:5"));
    assert!(output.contains("still shown"));
    assert!(output.contains("exceed the length of `main.bs`"));
    insta::assert_snapshot!(output);
}

#[test]
fn empty_spans_and_empty_files() {
    let mut sources = SourceMap::new();
    let empty = sources.add("empty.bs", "").unwrap();
    let file = sources.add("main.bs", "let x = 1\n").unwrap();
    let diagnostic = Diagnostic::error("expected `;`")
        .with_primary_label_message(span(file, 9, 9), "insert `;` here")
        .with_secondary_label(span(file, 10, 10), "end of file")
        .with_secondary_label(span(empty, 0, 0), "empty file");

    insta::assert_snapshot!(render(&sources, &diagnostic));
}

#[test]
fn color_is_explicit() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "let x = y;\n").unwrap();
    let diagnostics = [
        Diagnostic::error("cannot find `y`")
            .with_primary_label_message(span_of(&sources, file, "y"), "not found")
            .with_secondary_label(span_of(&sources, file, "x"), "declared here"),
        Diagnostic::note("no location")
            .with_note("a note")
            .with_help("a help"),
    ];

    let render_with = |color| {
        let renderer = Renderer::new(&sources, color);
        assert_eq!(renderer.color(), color);
        let mut output = Vec::new();
        renderer.render_all(&diagnostics, &mut output).unwrap();
        String::from_utf8(output).unwrap()
    };
    let plain = render_with(ColorMode::Disabled);
    let colored = render_with(ColorMode::Enabled);

    assert!(!plain.contains('\x1b'));
    assert!(colored.contains("\x1b["));
    assert_eq!(strip_ansi(&colored), plain);
}

#[test]
fn write_errors_are_returned() {
    /// A writer that always fails.
    struct FailingWriter;

    impl std::io::Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "x").unwrap();
    let renderer = Renderer::new(&sources, ColorMode::Disabled);
    let with_excerpt = Diagnostic::error("e").with_primary_span(span(file, 0, 1));
    let without_excerpt = Diagnostic::error("e").with_note("n");

    for diagnostic in [&with_excerpt, &without_excerpt] {
        let error = renderer.render(diagnostic, &mut FailingWriter).unwrap_err();
        assert_eq!(error.to_string(), "closed");
    }
    let error = renderer
        .render_all([&with_excerpt, &without_excerpt], &mut FailingWriter)
        .unwrap_err();
    assert_eq!(error.to_string(), "closed");
}

/// Removes ANSI SGR escape sequences (`ESC [ … m`) from `text`.
fn strip_ansi(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}
