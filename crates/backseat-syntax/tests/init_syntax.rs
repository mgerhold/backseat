//! The initialization of Milestone 3c.2 (decision 0026, §1, §2, Grammar):
//! the keyword `init`, its position directly after the imports, a second
//! `init`, `export init`, `init` in injected tokens, in class bodies and in
//! expression positions, an `init` without `{`, and the syntax errors of its
//! body, which is parsed as the contents of a compile-time block. Each test
//! parses with both stages and compares the CST dump and the diagnostics
//! (code, message, primary label, secondary labels, notes and help) with a
//! reviewed `insta` snapshot, or checks them directly. Every input also
//! round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{FileId, SourceMap, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::cst::{AstNode as _, Expr};
use backseat_syntax::{Parse, SyntaxKind, lex, parse, parse_members, parse_tokens};

/// A function `main`, added to inputs that only test other declarations.
const MAIN: &str = "function main() ~> I32 { 0 }\n";

/// The module `shapes` of the reference program of decision 0026
/// (Examples).
const SHAPES: &str = "import census::count;
import derive::add_fields;
import derive::add_tag;

init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
}

export class Point {
    x: I32;
    y: I32;
}
";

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
fn init_is_a_keyword_only_as_a_whole_token() {
    use SyntaxKind::{Ident, InitKw};
    assert_eq!(
        kinds("init inits Init _init init_ initialize"),
        [InitKw, Ident, Ident, Ident, Ident, Ident]
    );
}

#[test]
fn initialization_directly_after_the_imports() {
    let (sources, parse) = parsed(SHAPES);
    assert_eq!(render_diagnostics(&sources, parse.diagnostics()), "");
    insta::assert_snapshot!("shapes_tokens", lex(parse.file(), SHAPES).unwrap().dump());
    insta::assert_snapshot!("shapes_cst", parse.dump());

    let inits: Vec<_> = parse.source_file().inits().collect();
    assert_eq!(inits.len(), 1);
    let init = &inits[0];
    assert!(init.export_kw().is_none());
    assert_eq!(init.init_kw().unwrap().text(), "init");
    assert_eq!(
        init.syntax().first_token().unwrap().kind(),
        SyntaxKind::InitKw
    );
    let body = init.body().unwrap();
    // Two registrations, parsed as expression statements.
    assert_eq!(body.statements().count(), 2);
    assert!(body.tail_expression().is_none());
}

#[test]
fn valid_initializations() {
    for text in [
        // In a single file, the first declaration; empty is valid.
        &format!("init {{ }}\n{MAIN}"),
        &format!("init {{}}\n{MAIN}"),
        // Comments may stand before it.
        &format!("// Hooks.\n/* first */ init {{ }}\n{MAIN}"),
        // Directly after the imports.
        &format!("import a::b;\ninit {{ }}\n{MAIN}"),
        // A registration as the tail, without `;`.
        "init { on_class_complete(add_tag) }",
        "init { on_class_complete(add_tag); on_class_complete(add_fields) }",
        // Only an initialization.
        "init { }",
    ] {
        assert_eq!(report(text), "", "{text:?}");
    }
    let (_, parse) = parsed("init { on_class_complete(add_tag) }");
    let body = parse.source_file().inits().next().unwrap().body().unwrap();
    assert_eq!(body.statements().count(), 0);
    assert!(matches!(body.tail_expression(), Some(Expr::Call(_))));
}

#[test]
fn initialization_after_a_declaration() {
    // Decision 0026, §1: `E0021` on `init`, and it is still an
    // initialization.
    let text = "function f() ~> I32 { 0 } init { }";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    assert_eq!(parse.source_file().inits().count(), 1);
    // After each kind of declaration, also an exported one.
    for declaration in [
        "export function f() ~> I32 { 0 }",
        "unsafe extern function f() ~> I32;",
        "class A { }",
        "export class A { }",
        "comptime { }",
    ] {
        assert_eq!(
            report(&format!("{declaration}\ninit {{ }}")),
            "[E0021] an initialization must come directly after the imports @ 2:1 \"init\"\n  \
             label: initialization after a declaration\n  \
             help: move `init` before the first declaration\n",
            "{declaration:?}"
        );
    }
}

#[test]
fn only_well_formed_declarations_make_an_initialization_misplaced() {
    // Owner answer 2 on #401: stray tokens, a malformed compile-time block
    // and a misplaced `project` declaration report themselves only.
    insta::assert_snapshot!(report("42 init { }"));
    insta::assert_snapshot!(report("comptime; init { }"));
    insta::assert_snapshot!(report("project x; init { }"));
}

#[test]
fn imports_after_an_initialization() {
    // `init` counts as a declaration for the import rule (decision 0025,
    // §6).
    insta::assert_snapshot!(render("init { }\nimport a::b;\n"));
}

#[test]
fn second_initialization() {
    // Decision 0026, §1: `E0004` on the second `init`, with the first.
    let text = "init { } init { }";
    insta::assert_snapshot!(report(text));
    let (_, parse) = parsed(text);
    assert_eq!(parse.source_file().inits().count(), 2);
    // A second one after a declaration gets only `E0004`; so does a third
    // one, which names the first.
    insta::assert_snapshot!(report(&format!(
        "init {{ }}\n{MAIN}init {{ }}\ninit {{ }}\n"
    )));
    // A misplaced first one is the first.
    insta::assert_snapshot!(report(&format!("{MAIN}init {{ }}\ninit {{ }}\n")));
}

#[test]
fn exported_initialization() {
    // Decision 0026, §1: `E0023` on `export`, parsed as if it were absent.
    let text = "export init { }";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let init = parse.source_file().inits().next().unwrap();
    assert_eq!(init.export_kw().unwrap().text(), "export");
    assert_eq!(init.init_kw().unwrap().text(), "init");
    // A run of `export` keywords before `init`.
    insta::assert_snapshot!(report("export export init { }"));
}

#[test]
fn initialization_without_a_block() {
    // Owner answer 1 on #401: an error node up to the next declaration,
    // which is no initialization.
    let text = "init;\ninit on_class_complete(f);\nfunction f() ~> I32 { 0 }\n";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    assert_eq!(parse.source_file().inits().count(), 0);
    // It is not counted: no `E0004` for the next one, no position `E0021`,
    // and the imports after it are not reported.
    assert_eq!(
        report("init; init { }"),
        "[E0021] expected `{`, found `;` @ 1:5 \";\"\n  label: expected `{`\n  \
         help: an initialization is a block: `init { … }`\n"
    );
    assert_eq!(
        report("init; import a::b;"),
        "[E0021] expected `{`, found `;` @ 1:5 \";\"\n  label: expected `{`\n  \
         help: an initialization is a block: `init { … }`\n"
    );
    // At the end of the file and before a declaration, the label is right
    // after `init`.
    insta::assert_snapshot!(report("init"));
    insta::assert_snapshot!(report(&format!("init\n{MAIN}")));
    // A splice and characters the lexer reported.
    insta::assert_snapshot!(report("init $(x)"));
    insta::assert_snapshot!(report("init § { }"));
}

#[test]
fn initialization_in_injected_tokens() {
    // Decision 0026, §1: `E0023` on `init`; the tokens are still parsed.
    insta::assert_snapshot!(report_injected("init { } function f() ~> I32 { 0 }"));
    // `export` before it is reported as before a compile-time block, and a
    // second one is not `E0004`.
    insta::assert_snapshot!(report_injected("export init { } init { }"));
    // Without a block, there is no help.
    insta::assert_snapshot!(report_injected("init;"));
}

#[test]
fn initialization_among_class_members() {
    // Decision 0026, §1: `expected a member, found `init``, a recovery
    // point; the members after its block are parsed.
    let text = "class P {\n    x: I32;\n    init { }\n    y: I32;\n}\n";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let class = parse.source_file().classes().next().unwrap();
    assert_eq!(class.body().unwrap().members().count(), 2);
    // In injected members as well, and with an access keyword before it.
    insta::assert_snapshot!(report_members("init { } y: I32;"));
    insta::assert_snapshot!(report_members("public init { }"));
    // A broken member ends before `init`; `init` without a block ends at
    // the next `;`.
    insta::assert_snapshot!(report_members("x: init y: I32;"));
    insta::assert_snapshot!(report_members("init; y: I32;"));
}

#[test]
fn initialization_in_an_expression_position() {
    // Owner answer 3 on #401: the generic `E0021`.
    insta::assert_snapshot!(report("function main() ~> I32 { init }"));
    insta::assert_snapshot!(report("comptime { init { }; }"));
    insta::assert_snapshot!(report("init { init { } }"));
}

#[test]
fn access_keyword_before_an_initialization() {
    // As before a compile-time block: a stray token, and the
    // initialization is parsed.
    let text = "public init { }";
    insta::assert_snapshot!(report(text));
    let (_, parse) = parsed(text);
    assert_eq!(parse.source_file().inits().count(), 1);
}

#[test]
fn syntax_errors_of_the_body() {
    // Decision 0026, §2: the errors of a compile-time block's body. A
    // binding is `E0023`, without the help to call a function, which an
    // initialization cannot do.
    insta::assert_snapshot!(report("init { comptime let x = 1; }"));
    insta::assert_snapshot!(report("init { let x = 1; }"));
    // A nested `comptime` (`E0037`), with the initialization as the
    // context.
    insta::assert_snapshot!(report("init { comptime f(); }"));
    insta::assert_snapshot!(report("init { f(comptime 1); }"));
    // An unexpected token and a missing `;`.
    insta::assert_snapshot!(report(
        "init { on_class_complete(f) on_class_complete(g); }"
    ));
    insta::assert_snapshot!(report("init { ; }"));
    // An unclosed body extends to the end of the file.
    insta::assert_snapshot!(render("init {\n    on_class_complete(f);\n"));
}
