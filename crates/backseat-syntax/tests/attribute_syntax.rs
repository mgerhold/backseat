//! Attribute lists of Milestone 4 (decision 0036, §1–§6, Grammar): the
//! attributes before classes, functions, extern declarations, fields and
//! static functions, with trivia between their brackets and in written
//! order; the attributes after `export`; the positions where attributes are
//! not supported yet or stand before no declaration; arguments; malformed
//! attributes, their recovery and `[[` as a synchronization point; and
//! attributes in injected tokens and injected members. Each test parses and
//! compares the CST dump or the diagnostics (code, message, primary label,
//! notes, help and suggested edits) with a reviewed `insta` snapshot, or
//! checks them directly. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{FileId, SourceMap, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::cst::{AstNode as _, Member};
use backseat_syntax::{Parse, SyntaxKind, lex, parse, parse_members, parse_tokens};

/// A file with attributes on classes and members, the accepted forms of
/// decision 0036 (§1–§4), with trivia between the brackets.
const ATTRIBUTED: &str = "/// A point.
[[derive::add_fields]]
// Between the attributes.
[ [derive::add_tag] ]
export class Point {
    [[serde::skip]] x: I32;
    public [[a]] export [[b]] y: I32;
    [[intrinsic::make]]
    function make() ~> I32 { 0 }
}

[/* c */[outer]] export [[inner]] class Q { }
";

/// Renders one diagnostic of `sources`: its code, message, primary label
/// position (1-based line and column) and text, label message, notes, help
/// texts and suggested edits.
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
    assert_eq!(diagnostic.secondary_labels().len(), 0);
    for note in diagnostic.notes() {
        writeln!(output, "  note: {note}").unwrap();
    }
    for help in diagnostic.help() {
        writeln!(output, "  help: {help}").unwrap();
    }
    for suggestion in diagnostic.suggestions() {
        writeln!(output, "  suggestion: {}", suggestion.message()).unwrap();
        for edit in suggestion.edits() {
            writeln!(
                output,
                "    replace {:?} at {:?} with {:?}",
                sources.resolve(edit.span()).unwrap(),
                edit.span().range(),
                edit.new_text()
            )
            .unwrap();
        }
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

/// Parses `text`, checks the round trip and returns the source map and the
/// parse.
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

/// Parses all tokens of `text` with the entry point for injected tokens and
/// renders the diagnostics.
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
/// CST dump and the diagnostics.
fn render_members(text: &str) -> String {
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
    let mut output = parse.dump();
    output.push_str("--- diagnostics ---\n");
    output.push_str(&render_diagnostics(&sources, parse.diagnostics()));
    output
}

/// The paths of `attributes`, joined by `::`.
fn paths(attributes: impl Iterator<Item = backseat_syntax::cst::Attribute>) -> Vec<String> {
    attributes
        .map(|attribute| {
            attribute
                .segments()
                .map(|segment| segment.text().to_owned())
                .collect::<Vec<_>>()
                .join("::")
        })
        .collect()
}

#[test]
fn attributes_on_classes_and_members() {
    // Decision 0036, §1–§4: the attributes belong to the declaration's or
    // the member's node, in written order, also after `export` and between
    // modifiers; trivia between the brackets is allowed.
    insta::assert_snapshot!(render(ATTRIBUTED));
    let (_, parse) = parsed(ATTRIBUTED);
    let classes: Vec<_> = parse.source_file().classes().collect();
    assert_eq!(classes.len(), 2);
    assert_eq!(
        paths(classes[0].attributes()),
        ["derive::add_fields", "derive::add_tag"]
    );
    // The class's text starts at its first attribute, after the doc comment.
    assert!(classes[0].syntax().to_string().starts_with("[[derive"));
    assert_eq!(paths(classes[1].attributes()), ["outer", "inner"]);
    assert!(classes[1].export_kw().is_some());
    let members: Vec<_> = classes[0].body().unwrap().members().collect();
    let [Member::Field(x), Member::Field(y), Member::Function(make)] = members.as_slice() else {
        panic!("unexpected members: {members:?}");
    };
    assert_eq!(paths(x.attributes()), ["serde::skip"]);
    assert_eq!(paths(y.attributes()), ["a", "b"]);
    assert_eq!(paths(make.attributes()), ["intrinsic::make"]);
    assert!(
        x.attributes()
            .all(|attribute| attribute.arguments().is_none())
    );
}

#[test]
fn attributes_on_functions_and_extern_declarations() {
    // Decision 0036, §4: parsed and attached, but not supported yet.
    let text = "[[log::trace]] function f() ~> I32 { 1 }\n\
                [[c::pure]] unsafe extern function putchar(c: I32) ~> I32;\n\
                [[a]] export unsafe function g() ~> I32 { 2 }\n\
                [[intrinsic::h]] function h() ~> I32 { 3 }\n";
    insta::assert_snapshot!(report(text));
    let (_, parse) = parsed(text);
    let functions: Vec<_> = parse.source_file().functions().collect();
    assert_eq!(paths(functions[0].attributes()), ["log::trace"]);
    assert_eq!(paths(functions[1].attributes()), ["a"]);
    assert_eq!(paths(functions[2].attributes()), ["intrinsic::h"]);
    let externs: Vec<_> = parse.source_file().extern_decls().collect();
    assert_eq!(paths(externs[0].attributes()), ["c::pure"]);
}

#[test]
fn attributes_on_unsupported_members() {
    // Decision 0036, §4: before a field or a static function, `E0023`;
    // before a nested class or an extern declaration in a class, only the
    // member's own diagnostic.
    insta::assert_snapshot!(report(
        "class P {\n    [[a]] x: I32;\n    [[b]] unsafe function f() ~> I32 { 0 }\n    \
         [[c]] class N { }\n    [[d]] unsafe extern function e() ~> I32;\n}\n"
    ));
}

#[test]
fn attributes_after_export() {
    // Decision 0036, §3: `E0021` with a suggested edit that moves the list
    // before `export`; the attributes are still part of the declaration.
    insta::assert_snapshot!(report("export [[derive::add_tag]] class A { }\n"));
    insta::assert_snapshot!(report("[[a]] export [[b]]  [[c::d]]\n  class P { }\n"));
    // After `export` before a function: both the export's position and the
    // attributes' position are reported.
    insta::assert_snapshot!(report("export [[a]] function f() ~> I32 { 0 }\n"));
    // A malformed list after `export` reports only its own problem.
    insta::assert_snapshot!(report("export [[a b]] class P { }\n"));
    // `export [[a]]` before a token that starts no declaration.
    insta::assert_snapshot!(report("export [[a]] 42\n"));
    let (_, parse) = parsed("[[a]] export [[b]] class P { }\n");
    let class = parse.source_file().classes().next().unwrap();
    assert_eq!(paths(class.attributes()), ["a", "b"]);
}

#[test]
fn attributes_before_no_declaration() {
    // Decision 0036, §4: `E0021` before a compile-time block, `init`, an
    // import, the directive, the `}` that closes a class or the end of the
    // file; the item that follows is still parsed.
    insta::assert_snapshot!(render("[[derive::add_tag]]\ncomptime { }\n"));
    insta::assert_snapshot!(report("[[a]] import x::y;\n"));
    insta::assert_snapshot!(report("[[a]] init { }\n"));
    insta::assert_snapshot!(report("[[a]] project p;\n"));
    insta::assert_snapshot!(report("[[a]] export comptime { }\n"));
    insta::assert_snapshot!(report("class P { x: I32; }\n[[a]]\n"));
    insta::assert_snapshot!(render("class P {\n    [[a]] comptime { }\n    [[b]]\n}\n"));
    insta::assert_snapshot!(report(
        "class P {\n    [[a]] init { }\n    [[b]] import x;\n"
    ));
    // A stray token after attributes: the attributes are part of the stray
    // tokens.
    insta::assert_snapshot!(render("[[a]] 42 class P { }\n"));
}

#[test]
fn attribute_arguments() {
    // Decision 0036, §5: parsed in balanced parentheses and reported on the
    // parentheses, on every accepted position; braces, brackets and literals
    // inside them are matched.
    let text = "[[derive::tag(1, (2), { ] }, `{ ]] }`)]] class C { }\n\
                [[intrinsic::f(x)]] function f() ~> I32 { 0 }\n";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let class = parse.source_file().classes().next().unwrap();
    let attribute = class.attributes().next().unwrap();
    assert_eq!(
        attribute.arguments().unwrap().syntax().to_string(),
        "(1, (2), { ] }, `{ ]] }`)"
    );
    // A non-intrinsic attribute on an unsupported position reports only the
    // position.
    insta::assert_snapshot!(report("[[a(1)]] function f() ~> I32 { 0 }\n"));
    // Unclosed arguments end before a synchronization point.
    insta::assert_snapshot!(render("[[a(1, 2\nclass P { }\n"));
    insta::assert_snapshot!(report("[[a(1 } class P { }\n"));
    insta::assert_snapshot!(report("[[a({ 1\n"));
}

#[test]
fn malformed_attributes() {
    // Decision 0036, §6: the first problem of a list is reported; the
    // malformed attribute is an error node, the declaration that follows is
    // parsed with the well-formed attributes.
    insta::assert_snapshot!(render(
        "[[derive::add_tag, derive::add_fields]]\nclass B { }\n"
    ));
    insta::assert_snapshot!(report("[[]] class P { }\n"));
    insta::assert_snapshot!(report("[[a class P { }\n"));
    insta::assert_snapshot!(report("[[a b]] class P { }\n"));
    insta::assert_snapshot!(report("[[a] class P { }\n"));
    insta::assert_snapshot!(report("[[Self]] class P { }\n"));
    insta::assert_snapshot!(report("[[a::]] class P { }\n"));
    insta::assert_snapshot!(report("[[a,]] class P { }\n"));
    insta::assert_snapshot!(report("[[a]] [[b c]] [[d e]] function f() ~> I32 { 0 }\n"));
    insta::assert_snapshot!(report("[[a ? ]]\n"));
    insta::assert_snapshot!(report("[["));
    let (_, parse) = parsed("[[a]] [[b c]] [[d]] class P { }\n");
    let class = parse.source_file().classes().next().unwrap();
    assert_eq!(paths(class.attributes()), ["a", "d"]);
    // In a class body, the skipping stops at the class's `}`.
    insta::assert_snapshot!(render("class P {\n    [[a b\n}\nclass Q { }\n"));
}

#[test]
fn attributes_are_a_synchronization_point() {
    // Decision 0036, §6: stray tokens, member recovery and an erroneous
    // function header stop before `[[`; a single `[` is a stray token.
    insta::assert_snapshot!(render("42 [[a]] class P { }\n"));
    insta::assert_snapshot!(render("[ class P { }\n"));
    insta::assert_snapshot!(report("class P {\n    x: ? [[a]] y: I32;\n}\n"));
    insta::assert_snapshot!(report("function f( [[a]] class P { }\n"));
    insta::assert_snapshot!(report("import a::{ [[b]] class P { }\n"));
}

#[test]
fn attributes_in_injected_tokens() {
    // Decision 0036, §1, §13: an attribute before an injected class has the
    // same form; the other positions as in a file.
    insta::assert_snapshot!(report_injected(
        "[[derive::add_tag]] class Gen { a: I32; } [[b]] function f() ~> I32 { 0 }"
    ));
    insta::assert_snapshot!(report_injected("export [[a]] class Gen { }"));
    // In injected members.
    insta::assert_snapshot!(render_members(
        "[[a]] x: I32; [[b]] function f() ~> I32 { 0 } [[c]]"
    ));
}

#[test]
fn stray_token_helps_name_attributes() {
    // Decision 0036, §6: the stray-token help and the member help.
    insta::assert_snapshot!(report("42\nclass P {\n    42\n}\n"));
}
