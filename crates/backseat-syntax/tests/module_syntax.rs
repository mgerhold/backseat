//! The syntax of Milestone 3c.1 (decision 0025): the keywords `import` and
//! `export` and the contextual keyword `project`, import declarations with
//! their position rule, unsupported forms and recovery, `export` before a
//! declaration, paths with several segments, and the project file. Each test
//! parses with both stages and compares the CST dump and the diagnostics
//! (code, message, primary label, secondary labels, notes and help) with a
//! reviewed `insta` snapshot, or checks them directly. Every input also
//! round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{FileId, SourceMap, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::cst::AstNode as _;
use backseat_syntax::{
    Parse, ProjectParse, SyntaxKind, lex, parse, parse_members, parse_project_file, parse_tokens,
};

/// A function `main`, added to inputs that only test other declarations.
const MAIN: &str = "function main() ~> I32 { 0 }\n";

/// Renders one diagnostic of `sources`: its code, message, primary label
/// position (1-based line and column) and text, label message, secondary
/// labels, notes and help texts.
fn render_diagnostic(sources: &SourceMap, output: &mut String, diagnostic: &Diagnostic) {
    let label = diagnostic.primary_label().unwrap();
    let span = label.span();
    let position = sources.line_col(span.file(), span.range().start()).unwrap();
    writeln!(
        output,
        "[{}] {} @ {}:{} {:?}",
        diagnostic.code().unwrap().as_str(),
        diagnostic.message(),
        position.line() + 1,
        position.column() + 1,
        sources.resolve(span).unwrap()
    )
    .unwrap();
    if let Some(message) = label.message() {
        writeln!(output, "  label: {message}").unwrap();
    }
    for secondary in diagnostic.secondary_labels() {
        let position = sources
            .line_col(secondary.span().file(), secondary.span().range().start())
            .unwrap();
        writeln!(
            output,
            "  secondary: {} @ {}:{} {:?}",
            secondary.message(),
            position.line() + 1,
            position.column() + 1,
            sources.resolve(secondary.span()).unwrap()
        )
        .unwrap();
    }
    for note in diagnostic.notes() {
        writeln!(output, "  note: {note}").unwrap();
    }
    for help in diagnostic.help() {
        writeln!(output, "  help: {help}").unwrap();
    }
}

/// Renders `diagnostics` of `sources`.
fn render_diagnostics<'a>(
    sources: &SourceMap,
    diagnostics: impl IntoIterator<Item = &'a Diagnostic>,
) -> String {
    let mut output = String::new();
    for diagnostic in diagnostics {
        render_diagnostic(sources, &mut output, diagnostic);
    }
    output
}

/// Parses `text` with both stages, checks the round trip and returns the
/// source map and the parse.
fn parsed(text: &str) -> (SourceMap, Parse) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    (sources, parse)
}

/// Parses `text` and renders the CST dump and the diagnostics.
fn render(text: &str) -> String {
    let (sources, parse) = parsed(text);
    let mut output = parse.dump();
    output.push_str("--- diagnostics ---\n");
    output.push_str(&render_diagnostics(&sources, parse.diagnostics()));
    output
}

/// Parses `text` and renders only its diagnostics.
fn report(text: &str) -> String {
    let (sources, parse) = parsed(text);
    render_diagnostics(&sources, parse.diagnostics())
}

/// The tokens of `text`, lexed in `file`, as the entry points for injected
/// tokens take them.
fn tokens_of(file: FileId, text: &str) -> Vec<(SyntaxKind, String)> {
    let lexed = lex(file, text).unwrap();
    lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), lexed.token_text(*token).to_owned()))
        .collect()
}

/// Parses all tokens of `text` with the entry point for injected tokens, as
/// if they were the contents of a literal at offset 0, and renders the
/// diagnostics.
fn report_injected(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let tokens = tokens_of(file, text);
    let parse = parse_tokens(
        file,
        TextSize::new(0),
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    render_diagnostics(&sources, parse.diagnostics())
}

/// Parses all tokens of `text` with the member entry point and renders the
/// diagnostics.
fn report_members(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let tokens = tokens_of(file, text);
    let parse = parse_members(
        file,
        TextSize::new(0),
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    render_diagnostics(&sources, parse.diagnostics())
}

/// Parses `text` as the project file `project.bs` with `suggested_name`
/// and returns the source map and the result, after checking the round
/// trip.
fn project(text: &str, suggested_name: Option<&str>) -> (SourceMap, ProjectParse) {
    let mut sources = SourceMap::new();
    let file = sources.add("project.bs", text).unwrap();
    let parse = parse_project_file(file, text, suggested_name).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    assert_eq!(parse.file(), file);
    (sources, parse)
}

/// Parses `text` as a project file and renders its diagnostics and name.
fn report_project(text: &str, suggested_name: Option<&str>) -> String {
    let (sources, parse) = project(text, suggested_name);
    let mut output = render_diagnostics(&sources, parse.diagnostics());
    match parse.name() {
        Some(name) => writeln!(
            output,
            "name: {} {:?}",
            name.text(),
            sources.resolve(name.span()).unwrap()
        )
        .unwrap(),
        None => output.push_str("no name\n"),
    }
    output
}

/// The kinds of the non-trivia tokens of `text`.
fn kinds(text: &str) -> Vec<SyntaxKind> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    assert_eq!(lexed.diagnostics().as_slice(), [], "{text:?}");
    lexed
        .tokens()
        .iter()
        .map(|token| token.kind())
        .filter(|kind| !kind.is_trivia())
        .collect()
}

#[test]
fn import_and_export_are_keywords_and_project_is_not() {
    use SyntaxKind::{ExportKw, Ident, ImportKw};
    assert_eq!(
        kinds("import export project imports exported Import _export projects"),
        [ImportKw, ExportKw, Ident, Ident, Ident, Ident, Ident, Ident]
    );
}

#[test]
fn project_is_an_identifier_outside_its_declaration() {
    for text in [
        "function project() ~> I32 { 0 }",
        "function main() ~> I32 { comptime let project = 1; project }",
        "function main() ~> I32 { project() }",
        "function main() ~> I32 { project; 0 }",
        "class Settings { project: I32; function project() ~> I32 { 0 } }",
        "function f(project: I32) ~> I32 { project }",
    ] {
        assert_eq!(report(text), "", "{text:?}");
    }
    // In a body, the shape `project IDENT ;` is no declaration.
    insta::assert_snapshot!(report("function main() ~> I32 { project x; }"));
    // `project x;` in a class is a field without `:`.
    assert_eq!(
        report_members("project x;"),
        "[E0021] expected `:`, found `x` @ 1:9 \"x\"\n  label: expected `:`\n"
    );
}

#[test]
fn project_declaration_outside_the_project_file() {
    insta::assert_snapshot!(render(&format!("project shapes_demo;\n{MAIN}")));
    // In injected code as well.
    insta::assert_snapshot!(report_injected("project x; function f() ~> I32 { 0 }"));
    // Only the shape `project IDENT ;` is a declaration.
    insta::assert_snapshot!(report("project x\nproject;\n"));
}

#[test]
fn imports_and_exported_declarations() {
    let text = "// The imports of a module.\nimport shapes::Point;\n/* between */ import \
                geometry::shapes::area;\nimport self::x;\nimport super::y;\nimport this::z;\n\
                import single;\n\nexport function count() ~> I32 {\n    area(Point::seen())\n}\n\
                export class Box {\n    p: shapes::Point;\n}\n\
                export unsafe extern function putchar(c: I32) ~> I32;\n";
    let (sources, parse) = parsed(text);
    assert_eq!(render_diagnostics(&sources, parse.diagnostics()), "");
    insta::assert_snapshot!(
        "imports_and_exports_tokens",
        lex(parse.file(), text).unwrap().dump()
    );
    insta::assert_snapshot!("imports_and_exports_cst", parse.dump());

    let source_file = parse.source_file();
    let imports: Vec<Vec<String>> = source_file
        .imports()
        .map(|import| {
            assert!(import.import_kw().is_some());
            assert!(import.export_kw().is_none());
            assert!(import.semicolon().is_some());
            import
                .segments()
                .map(|segment| segment.text().to_owned())
                .collect()
        })
        .collect();
    assert_eq!(
        imports,
        [
            vec!["shapes", "Point"],
            vec!["geometry", "shapes", "area"],
            vec!["self", "x"],
            vec!["super", "y"],
            vec!["this", "z"],
            vec!["single"],
        ]
    );
    let function = source_file.functions().next().unwrap();
    assert_eq!(function.export_kw().unwrap().text(), "export");
    assert_eq!(function.name().unwrap().text(), "count");
    // The declaration starts at `export` (owner, #386).
    assert_eq!(
        function.syntax().first_token().unwrap().kind(),
        SyntaxKind::ExportKw
    );
    let class = source_file.classes().next().unwrap();
    assert!(class.export_kw().is_some());
    assert_eq!(class.name().unwrap().text(), "Box");
    let extern_decl = source_file.extern_decls().next().unwrap();
    assert!(extern_decl.export_kw().is_some());
    assert!(extern_decl.unsafe_kw().is_some());
    assert_eq!(extern_decl.name().unwrap().text(), "putchar");
}

#[test]
fn declarations_without_export_have_no_export_keyword() {
    let (_, parse) = parsed(&format!(
        "class A {{ }}\nunsafe extern function f() ~> I32;\ncomptime {{ }}\n{MAIN}"
    ));
    let source_file = parse.source_file();
    assert!(
        source_file
            .functions()
            .next()
            .unwrap()
            .export_kw()
            .is_none()
    );
    assert!(source_file.classes().next().unwrap().export_kw().is_none());
    assert!(
        source_file
            .extern_decls()
            .next()
            .unwrap()
            .export_kw()
            .is_none()
    );
    assert!(
        source_file
            .comptime_blocks()
            .next()
            .unwrap()
            .export_kw()
            .is_none()
    );
}

#[test]
fn import_after_a_declaration() {
    // Decision 0025, §21: `E0021` on `import`, and the import is still
    // parsed.
    let text = "function f() ~> I32 { 0 } import a::g;";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let import = parse.source_file().imports().next().unwrap();
    let segments: Vec<_> = import
        .segments()
        .map(|token| token.text().to_owned())
        .collect();
    assert_eq!(segments, ["a", "g"]);
    // After each kind of declaration, also an exported or erroneous one;
    // each import is reported.
    insta::assert_snapshot!(report(
        "import a::b;\nclass A { }\nimport c::d;\nimport e::f;\n\
         unsafe extern function g() ~> I32;\nimport h::i;"
    ));
    insta::assert_snapshot!(report(
        "comptime { }\nimport a::b;\nexport function f( import c::d;"
    ));
}

#[test]
fn only_declarations_end_the_imports() {
    // Owner, #386: stray tokens and a `project` declaration between imports
    // get their own diagnostics, but the imports after them are not
    // reported.
    insta::assert_snapshot!(report(&format!(
        "import a::b;\n42 +\nimport c::d;\nproject x;\nimport e::f;\ncomptime\nimport g::h;\n{MAIN}"
    )));
}

#[test]
fn unsupported_import_forms() {
    // Decision 0025, Examples, "Unsupported forms": the syntax stage
    // reports lines 1 and 2 (`E0023` at 1:16 and 2:22); lines 3 and 4 are
    // name resolution's.
    insta::assert_snapshot!(render(
        "import shapes::*;\nimport shapes::Point as P;\nimport geometry::shapes;\n\
         import shapes::Point::seen;\n"
    ));
    insta::assert_snapshot!(render(
        "import shapes::{Point, Line};\nimport a::{b, {c}} x;\nexport import shapes::Point;\n"
    ));
}

#[test]
fn malformed_imports() {
    insta::assert_snapshot!(report(&format!(
        "import ;\nimport a::;\nimport a b;\nimport a::b\nimport c::d\n{MAIN}import \
         a::{{b\n{MAIN}import a::* `{{ ; }}` ;\nimport a"
    )));
    insta::assert_snapshot!(render("import a::b c::d } ;\nimport 42;\nimport"));
}

#[test]
fn imports_in_injected_code() {
    insta::assert_snapshot!(report_injected(
        "import a::b;\nfunction f() ~> I32 { 0 }\nimport c::*;\nexport import d::e;"
    ));
}

#[test]
fn imports_in_classes_and_bodies() {
    // Owner, #386: `E0021`, and `import` is a recovery point.
    insta::assert_snapshot!(render(
        "class A {\n    import a::b;\n    x: I32 import c::d;\n    y: I32;\n}\n\
         function f() ~> I32 {\n    import a::b;\n    0\n}\n"
    ));
    insta::assert_snapshot!(report_members("import a::b; x: I32;"));
}

#[test]
fn import_and_export_end_headers_and_parameter_lists() {
    insta::assert_snapshot!(report(
        "function f(x: I32\nimport a::b;\nfunction g() ~> I32\nexport function h() ~> I32 { 0 }\n\
         function i(x: Box(I32\nexport class A { }\nunsafe extern function j(\nimport c::d;\n"
    ));
}

#[test]
fn export_before_each_declaration_form() {
    insta::assert_snapshot!(render(
        "export function f() ~> I32 { 0 }\nexport class P { }\n\
         export unsafe extern function putchar(c: I32) ~> I32;\n\
         export unsafe function g() ~> I32 { 0 }\nexport extern function h() ~> I32;\n"
    ));
}

#[test]
fn export_after_unsafe() {
    // Decision 0025, §8 and §21: `E0021` on `export` with the help `write
    // `export` first`; the declaration keeps the `export`.
    let text = "unsafe export extern function putchar(c: I32) ~> I32;";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let declaration = parse.source_file().extern_decls().next().unwrap();
    assert!(declaration.export_kw().is_some());
    assert_eq!(declaration.name().unwrap().text(), "putchar");
    // Only the first problem of the header is reported.
    insta::assert_snapshot!(report(&format!(
        "unsafe export function f() ~> I32 {{ 0 }}\nunsafe export\n{MAIN}"
    )));
}

#[test]
fn export_where_it_is_not_supported() {
    // Decision 0025, §8: `E0023` on `export`, and the declaration or
    // member is parsed as if it were absent.
    insta::assert_snapshot!(render(&format!(
        "export comptime {{ }}\nclass A {{\n    export x: I32;\n    export function f() ~> I32 {{ \
         0 }}\n    export public comptime {{ }}\n}}\n{MAIN}"
    )));
    insta::assert_snapshot!(report(
        "function main() ~> I32 { pick(class { export y: I32; }) }\n\
         export comptime x\nclass B { public export y: I32; }"
    ));
    insta::assert_snapshot!(report_members(
        "export x: I32; export function f() ~> I32 { 0 }"
    ));
    insta::assert_snapshot!(report_injected(
        "export function f() ~> I32 { 0 }\nexport class A { }\n\
         export unsafe extern function g() ~> I32;\nexport comptime { }"
    ));
}

#[test]
fn export_without_a_declaration() {
    // Owner, #386: `E0021`, once for a run of `export` keywords.
    insta::assert_snapshot!(render(&format!(
        "export 42 x\nexport export function f() ~> I32 {{ 0 }}\nexport export export 1\n\
         export }}\nexport $(x)\n{MAIN}export"
    )));
    insta::assert_snapshot!(report("export\nexport € x"));
}

#[test]
fn unclosed_class_ends_before_an_exported_class() {
    // Owner, #386: as before `class`.
    insta::assert_snapshot!(render(
        "class A {\n    x: I32;\nexport class B { }\nexport function f() ~> I32 { 0 }\n"
    ));
    insta::assert_snapshot!(report(
        "function f(x: class { a: I32;\nexport class B { }\nfunction g() ~> I32 { pick(class { \
         b: I32;\nexport class C { }\n"
    ));
}

#[test]
fn paths_with_several_segments() {
    // Decision 0025, Grammar, "Paths".
    insta::assert_snapshot!(render(
        "class Box {\n    p: shapes::Point;\n    q: a::b::C;\n}\n\
         function f(x: a::b::C) ~> geometry::shapes::Shape {\n    \
         geometry::shapes::area();\n    shapes::Point::seen();\n    census::count\n}\n"
    ));
    // `::` after a literal stays an error (decision 0020, §8).
    insta::assert_snapshot!(report("function f() ~> I32 { 1::a::b }"));
}

#[test]
fn project_file() {
    let text = "// The project.\nproject shapes_demo; /* the name */\n";
    let (sources, parse) = project(text, None);
    assert_eq!(render_diagnostics(&sources, parse.diagnostics()), "");
    insta::assert_snapshot!(
        "project_file_tokens",
        lex(parse.file(), text).unwrap().dump()
    );
    insta::assert_snapshot!("project_file_cst", parse.dump());
    let name = parse.name().unwrap();
    assert_eq!(name.text(), "shapes_demo");
    assert_eq!(sources.resolve(name.span()).unwrap(), "shapes_demo");
    let declaration = parse.project_file().declaration().unwrap();
    assert_eq!(declaration.project_kw().unwrap().text(), "project");
    assert_eq!(declaration.name().unwrap().text(), "shapes_demo");
    assert!(declaration.semicolon().is_some());
    assert_eq!(usize::from(parse.green().text_len()), text.len());
    assert_eq!(parse.syntax().kind(), SyntaxKind::ProjectFile);
    // Names that are no keywords, `project` included.
    for text in [
        "project project;",
        "project _x;",
        "project 日本;",
        "project x1_2;",
    ] {
        assert_eq!(report_project(text, None).lines().count(), 1, "{text:?}");
        assert!(project(text, None).1.name().is_some(), "{text:?}");
    }
}

#[test]
fn malformed_project_files() {
    // Decision 0025, §21: `E0063` at 1:12 with the secondary label.
    insta::assert_snapshot!(report_project("project a; project b;", None));
    insta::assert_snapshot!(report_project("project ShapesDemo;", None));
    insta::assert_snapshot!(report_project("project shapes-demo;", None));
    // Owner, #386: only `E0021`, and the project has no name.
    insta::assert_snapshot!(report_project("project ;", None));
    insta::assert_snapshot!(report_project("project shapes_demo", None));
    insta::assert_snapshot!(report_project("project shapes_demo function main", None));
    // One `E0063` per file, at the first extra token.
    insta::assert_snapshot!(report_project(
        "project a;\nfunction main() ~> I32 { 0 }\nproject b;",
        None
    ));
    insta::assert_snapshot!(report_project("import a::b;\nproject a;\n42", None));
    insta::assert_snapshot!(report_project("project a; € project b;", None));
    // Characters that the lexer reported get no `E0063`.
    insta::assert_snapshot!(report_project("project a; €", None));
    insta::assert_snapshot!(report_project("project _Demo;", None));
    // A rename to a keyword is no help.
    insta::assert_snapshot!(report_project("project Import;", None));
}

#[test]
fn project_file_without_a_declaration() {
    // The help names the directory's name if it is a valid project name
    // (owner, #386).
    insta::assert_snapshot!(report_project("", Some("shapes_demo")));
    insta::assert_snapshot!(report_project("// nothing\n", None));
    insta::assert_snapshot!(report_project(
        "function main() ~> I32 { 0 }\n",
        Some("shapes-demo")
    ));
    for invalid in ["ShapesDemo", "import", "a b", "", "e\u{301}", "_"] {
        let output = report_project("", Some(invalid));
        assert!(
            output.contains("help: add `project <name>;`"),
            "{invalid:?}: {output}"
        );
    }
    let (sources, parse) = project("x", Some("demo"));
    let output = render_diagnostics(&sources, parse.diagnostics());
    assert_eq!(output.matches("E0063").count(), 1, "{output}");
    assert!(parse.project_file().declaration().is_none());
}
