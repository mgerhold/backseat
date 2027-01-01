//! The grammar declarations of Milestone 4 in the parser (decision 0032,
//! §4–§6; decision 0033, §8, §10): operator and precedence declarations
//! recognized by their contextual shapes, their synchronization in
//! recovery, the contextual words as ordinary names elsewhere, the prelude
//! directive, `true` and `false`, operator imports, attributes before the
//! declarations, declarations in class bodies, bodies and generated code,
//! and the parts of the expression stage that the operator sets of task 3
//! drive: known-but-unresolved symbols and the import help of `E0024`. Each
//! test compares the diagnostics (code, message, labels, notes, helps and
//! suggested edits) or the CST with a reviewed `insta` snapshot, or checks
//! them directly. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{SourceMap, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::{
    Associativity, Fixity, OperatorEnvironment, Parse, SyntaxKind, lex, parse, parse_members,
    parse_tokens, parse_with_environment,
};

/// Renders one diagnostic of `sources`: its code, message, primary label
/// (position and text), label message, secondary labels, notes, helps and
/// suggested edits.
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
            "  secondary @ {}:{} {:?}: {}",
            position.line() + 1,
            position.column() + 1,
            sources.resolve(secondary.span()).unwrap(),
            secondary.message()
        )
        .unwrap();
    }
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
                "    insert {:?} at {:?}",
                edit.new_text(),
                edit.span().range()
            )
            .unwrap();
        }
    }
}

/// Parses `text` with `environment` and renders its diagnostics, after
/// checking that the CST round-trips.
fn diagnostics_with(text: &str, environment: &OperatorEnvironment) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_with_environment(file, text, environment).unwrap();
    assert_eq!(parse.syntax().to_string(), text);
    render(&sources, &parse)
}

/// Renders the diagnostics of `parse`.
fn render(sources: &SourceMap, parse: &Parse) -> String {
    let mut output = String::new();
    for diagnostic in parse.diagnostics() {
        render_diagnostic(sources, &mut output, diagnostic);
    }
    output
}

/// Parses `text` with the empty environment and renders its diagnostics.
fn diagnostics(text: &str) -> String {
    diagnostics_with(text, &OperatorEnvironment::new())
}

/// Parses `text` and returns its CST dump, asserting that it has no
/// diagnostics.
fn clean_dump(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    assert_eq!(parse.syntax().to_string(), text);
    assert_eq!(render(&sources, &parse), "");
    parse.dump()
}

/// The declarations of decision 0032 (Examples, "Declarations").
const DECLARATIONS: &str = "// src/digits.bs
export precedence Joining above Additive below Multiplicative;

export infix operator <> (Joining, left) = join;

precedence Chaining above Additive;

infix operator ~~ (Chaining, right) = chain;

prefix operator - (core::Negation) = digits::negate;

precedence Mixing;

precedence Wide above A, B, below C, D,;
";

#[test]
fn the_declarations_of_decision_0032_parse_without_diagnostics() {
    insta::assert_snapshot!(clean_dump(DECLARATIONS));
}

#[test]
fn the_typed_views_give_the_parts_of_the_declarations() {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", DECLARATIONS).unwrap();
    let parse = parse(file, DECLARATIONS).unwrap();
    let source = parse.source_file();
    let operators: Vec<_> = source.operator_decls().collect();
    assert_eq!(operators.len(), 3);
    let joining = &operators[0];
    assert!(joining.export_kw().is_some());
    assert_eq!(joining.fixity(), Some(Fixity::Infix));
    assert_eq!(joining.symbol().unwrap().valid().as_deref(), Some("<>"));
    assert_eq!(joining.group().unwrap().text(), "Joining");
    assert_eq!(joining.associativity(), Associativity::Left);
    assert_eq!(joining.transformer().unwrap().text(), "join");
    assert!(joining.semicolon().is_some());
    assert_eq!(operators[1].associativity(), Associativity::Right);
    let negation = &operators[2];
    assert_eq!(negation.fixity(), Some(Fixity::Prefix));
    assert_eq!(negation.associativity(), Associativity::None);
    assert_eq!(negation.associativity_word(), None);
    assert_eq!(negation.group().unwrap().text(), "core::Negation");
    let segments: Vec<String> = negation
        .transformer()
        .unwrap()
        .segments()
        .map(|token| token.text().to_owned())
        .collect();
    assert_eq!(segments, ["digits", "negate"]);
    let groups: Vec<_> = source.precedence_decls().collect();
    assert_eq!(groups.len(), 4);
    assert_eq!(groups[0].name().unwrap().text(), "Joining");
    assert_eq!(groups[0].precedence_kw().unwrap().text(), "precedence");
    assert!(groups[0].export_kw().is_some());
    let relations: Vec<(bool, Vec<String>)> = groups[3]
        .relations()
        .map(|relation| {
            (
                relation.is_above(),
                relation.groups().map(|group| group.text()).collect(),
            )
        })
        .collect();
    assert_eq!(
        relations,
        [
            (true, vec!["A".to_owned(), "B".to_owned()]),
            (false, vec!["C".to_owned(), "D".to_owned()])
        ]
    );
    assert_eq!(groups[2].relations().count(), 0);
    assert!(groups[2].semicolon().is_some());
    assert_eq!(groups[0].attributes().count(), 0);
    assert_eq!(joining.attributes().count(), 0);
    assert!(source.prelude_directive().is_none());
}

#[test]
fn the_contextual_words_are_names_everywhere_else() {
    let text = "import a::operator;
import a::operator::b;
function infix(left: I32, right: I32) ~> I32 { left }
function prefix() ~> I32 { postfix(operator(1), precedence) }
function prelude() ~> I32 { above(below) }
class Fields {
    precedence: I32;
    operator: I32;
    infix: I32;
    prelude: I32;
}
";
    let dump = clean_dump(text);
    assert!(!dump.contains("OperatorDecl"));
    assert!(!dump.contains("PrecedenceDecl"));
    assert!(!dump.contains("ImportOperator"));
    assert!(!dump.contains("PreludeDirective"));
}

#[test]
fn stray_contextual_words_get_the_shape_help() {
    insta::assert_snapshot!(diagnostics("infix\n\nfunction f() ~> I32 { 0 }\n"));
    insta::assert_snapshot!(diagnostics("precedence;\nprecedence 1\noperator\n"));
}

#[test]
fn the_shapes_are_synchronization_points() {
    // After stray tokens, in a header and in a class body.
    insta::assert_snapshot!(diagnostics(
        "1 2 3\ninfix operator <> (A) = f;\nfunction f(x: I32 precedence Low;\n\
         class C {\n    x I32\n    precedence Low;\n}\n"
    ));
    // Not in bodies: the body ends at its `}`.
    insta::assert_snapshot!(diagnostics(
        "function f() ~> I32 {\n    0;\n    precedence Low;\n}\n"
    ));
    // After `export`.
    insta::assert_snapshot!(clean_dump("export prefix operator ~ (G) = f;\n"));
}

#[test]
fn malformed_operator_declarations_report_their_first_problem() {
    let cases = [
        "postfix operator ! (A) = f;\n",
        "postfix operator ++ (A) = f; function g() ~> I32 { 0 }\n",
        "infix operator ~~ (Chaining)=-f;\n",
        "infix operator and (Logic, left) = f;\n",
        "infix operator (Additive) = f;\n",
        "infix operator ;\n",
        "infix operator\n",
        "prefix operator - (Negation, left) = negate;\n",
        "prefix operator - (Negation left) = negate;\n",
        "infix operator <> = f;\n",
        "infix operator <> (Joining, up) = join;\n",
        "infix operator <> (Joining left) = join;\n",
        "infix operator <> (Joining, left = join;\n",
        "infix operator <> (Joining, left) join;\n",
        "infix operator <> (Joining, left) = ;\n",
        "infix operator <> (Joining, left) = join\nfunction f() ~> I32 { 0 }\n",
        "infix operator <> () = join;\n",
        "infix operator <> (core::) = join;\n",
        "infix operator <> (A, left) = a::b::;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn invalid_operator_symbols_are_e0076() {
    let cases = [
        "infix operator => (A, left) = f;\n",
        "infix operator = (A, left) = f;\n",
        "infix operator : (A, left) = f;\n",
        "infix operator :: (A, left) = f;\n",
        "infix operator ~~> (A, left) = f;\n",
        "infix operator +! (A, left) = f;\n",
        "infix operator ! (A, left) = f;\n",
        "infix operator ~> (A, left) = f;\n",
        "import a::operator +::;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn precedence_declarations_and_their_lists() {
    let cases = [
        "precedence A above;\n",
        "precedence A above ,;\n",
        "precedence A above B,, C;\n",
        "precedence A below B above C;\n",
        "precedence A above B above C;\n",
        "precedence A 1;\n",
        "precedence A above B C;\n",
        "precedence A above B\nfunction f() ~> I32 { 0 }\n",
        "precedence A above core::;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
    // `above` and `below` are keywords only by position: here `below` is
    // the group's name and `above` both the keyword and a group in its list.
    let mut sources = SourceMap::new();
    let text = "precedence below above above;\n";
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    assert_eq!(render(&sources, &parse), "");
    let group = parse.source_file().precedence_decls().next().unwrap();
    assert_eq!(group.name().unwrap().text(), "below");
    let relation = group.relations().next().unwrap();
    assert!(relation.is_above());
    assert_eq!(
        relation
            .groups()
            .map(|group| group.text())
            .collect::<Vec<_>>(),
        ["above"]
    );
}

#[test]
fn declarations_in_class_bodies_bodies_and_blocks_are_reported() {
    insta::assert_snapshot!(diagnostics(
        "class C {\n    infix operator <> (A, left) = f;\n    export precedence Low above \
         High;\n    x: I32;\n}\n"
    ));
    insta::assert_snapshot!(diagnostics(
        "function f() ~> I32 {\n    infix operator <> (A, left) = f;\n    0\n}\n"
    ));
    insta::assert_snapshot!(diagnostics(
        "comptime {\n    precedence Low above High;\n}\n"
    ));
}

#[test]
fn declarations_in_generated_code_are_rejected() {
    let mut sources = SourceMap::new();
    for text in [
        "infix operator <+> (Additive, left) = f;",
        "export precedence Low above High;",
        "prelude = false;",
        "function f() ~> I32 { 0 }\nprelude = true;",
        "import a::operator <>;",
        "export import a::operator <>;",
        "import a::b;",
    ] {
        let file = sources.add("injected.bs", text).unwrap();
        let lexed = lex(file, text).unwrap();
        let parse = parse_tokens(
            file,
            TextSize::new(0),
            lexed
                .tokens()
                .iter()
                .map(|token| (token.kind(), lexed.token_text(*token))),
            &OperatorEnvironment::new(),
        )
        .unwrap();
        insta::assert_snapshot!(render(&sources, &parse));
        let members = parse_members(
            file,
            TextSize::new(0),
            lexed
                .tokens()
                .iter()
                .map(|token| (token.kind(), lexed.token_text(*token))),
            &OperatorEnvironment::new(),
        )
        .unwrap();
        insta::assert_snapshot!(render(&sources, &members));
    }
}

#[test]
fn the_prelude_directive() {
    let dump = clean_dump("// Header.\nprelude = false;\n\nimport a::b;\n");
    insta::assert_snapshot!(dump);
    let mut sources = SourceMap::new();
    for (text, opts_out) in [("prelude = false;", true), ("prelude = true;", false)] {
        let file = sources.add("test.bs", text).unwrap();
        let parse = parse(file, text).unwrap();
        let directive = parse.source_file().prelude_directive().unwrap();
        assert_eq!(directive.opts_out(), opts_out);
        assert_eq!(directive.prelude_kw().unwrap().text(), "prelude");
    }
    let cases = [
        "import a::b;\nprelude = false;\n",
        "function f() ~> I32 { 0 }\nprelude = false;\n",
        "init {}\nprelude = false;\n",
        "prelude = false;\nprelude = true;\n",
        "prelude = none;\nfunction f() ~> I32 { 0 }\n",
        "prelude = false\nfunction f() ~> I32 { 0 }\n",
        "prelude = 1;\n",
        "prelude =false;\n",
        "[[a]]\nprelude = false;\n",
        "export prelude = false;\n",
        "prelude == false;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn true_and_false_are_reserved_keywords() {
    let lexed = lex(
        SourceMap::new().add("test.bs", "true false truth").unwrap(),
        "true false truth",
    )
    .unwrap();
    let kinds: Vec<SyntaxKind> = lexed
        .tokens()
        .iter()
        .map(|token| token.kind())
        .filter(|kind| !kind.is_trivia())
        .collect();
    assert_eq!(
        kinds,
        [SyntaxKind::TrueKw, SyntaxKind::FalseKw, SyntaxKind::Ident]
    );
    let cases = [
        "function main() ~> I32 { true }\n",
        "function main() ~> I32 { f(false) }\n",
        "function main() ~> I32 { comptime let x = true; x }\n",
        "function true() ~> I32 { 0 }\n",
        "function f(false: I32) ~> I32 { 0 }\n",
        "class true {}\n",
        "class C { true: I32; }\n",
        "function f() ~> I32 { comptime let false = 1; 0 }\n",
        "import true::x;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn operator_imports() {
    let text = "import digits::operator <>;\nimport core::operator -;\nimport m::operator *;\n";
    let dump = clean_dump(text);
    insta::assert_snapshot!(dump);
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let imports: Vec<_> = parse.source_file().imports().collect();
    let first = imports[0].operator().unwrap();
    assert_eq!(first.operator_kw().unwrap().text(), "operator");
    assert_eq!(first.symbol().unwrap().valid().as_deref(), Some("<>"));
    let segments: Vec<String> = imports[0]
        .segments()
        .map(|token| token.text().to_owned())
        .collect();
    assert_eq!(segments, ["digits"]);
    let cases = [
        "import m::*;\n",
        "import m::operator <> extra;\n",
        "import m::operator <>\nfunction f() ~> I32 { 0 }\n",
        "import m::operator !;\n",
        "import m::operator =;\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics(case)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn attributes_before_the_declarations_are_not_supported_yet() {
    let text = "[[a]]\n[[b(1)]]\nexport infix operator <> (A, left) = f;\n\n[[c]]\nprecedence \
                A;\n\n[[intrinsic::x]]\nprefix operator - (B) = g;\n\nexport [[d]] precedence B;\n";
    insta::assert_snapshot!(diagnostics(text));
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let source = parse.source_file();
    let operators: Vec<_> = source.operator_decls().collect();
    assert_eq!(operators[0].attributes().count(), 2);
    assert_eq!(operators[1].attributes().count(), 1);
    let groups: Vec<_> = source.precedence_decls().collect();
    assert_eq!(groups[0].attributes().count(), 1);
    assert_eq!(groups[1].attributes().count(), 1);
    // Before a declaration in a class body, only the position is reported.
    insta::assert_snapshot!(diagnostics(
        "class C {\n    [[a]] infix operator <> (A) = f;\n}\n"
    ));
}

/// An environment with the infix operator `+` and the import index of
/// decision 0033 (§11): `<>` exported by `digits`, `~~` by `digits` and
/// `joins`, and the known but unresolved symbol `**`.
fn environment() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let additive = environment.add_group("Additive");
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_exporter("<>", Fixity::Infix, "digits");
    environment.add_exporter("~~", Fixity::Infix, "digits");
    environment.add_exporter("~~", Fixity::Infix, "joins");
    environment.add_exporter("-", Fixity::Prefix, "core");
    environment.add_known("**");
    environment
}

#[test]
fn an_inactive_operator_gets_the_import_help() {
    let environment = environment();
    assert!(environment.is_known("**"));
    assert!(!environment.is_known("+"));
    assert_eq!(environment.exporters("<>", Fixity::Prefix).len(), 0);
    let cases = [
        "import a::x;\n\nfunction f() ~> I32 {\n    1 <> 2\n}\n",
        "function f() ~> I32 {\n    1 ~~ 2\n}\n",
        "prelude = false;\n\nfunction f() ~> I32 {\n    -1\n}\n",
        "function f() ~> I32 {\n    1 <> 2 + 3\n}\n",
    ];
    let mut output = String::new();
    for case in cases {
        writeln!(output, "{case}{}", diagnostics_with(case, &environment)).unwrap();
    }
    insta::assert_snapshot!(output);
}

#[test]
fn a_known_but_unresolved_symbol_stops_the_body_silently() {
    let environment = environment();
    for text in [
        "function f() ~> I32 { 1 ** 2 }\n",
        "function f() ~> I32 { ** 2 }\n",
        "function f() ~> I32 { g(1 ** 2, 3 <> 4) }\n",
    ] {
        assert_eq!(diagnostics_with(text, &environment), "", "{text}");
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = parse_with_environment(file, text, &environment).unwrap();
        assert!(
            parse
                .syntax()
                .descendants()
                .any(|node| node.kind() == SyntaxKind::ErrorNode),
            "{text}"
        );
    }
}
