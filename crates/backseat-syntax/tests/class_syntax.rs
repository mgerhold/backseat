//! The syntax of Milestone 3b (decisions 0020, 0021 and 0022): class
//! declarations and their members, type positions, paths, anonymous classes,
//! splices and the member entry point. Each test parses with both stages and
//! compares the CST dump and the diagnostics (code, message, primary label,
//! secondary labels, notes and help) with a reviewed `insta` snapshot, or
//! checks them directly. Every input also round-trips.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{FileId, SourceMap, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::cst::{self, ArgumentList, AstNode as _, Expr, Member, TokenSequence, Type};
use backseat_syntax::{
    Fragment, OperatorEnvironment, Parse, SyntaxKind, lex, parse, parse_members, parse_with_splices,
};

/// The reference program of Milestone 3b, `examples/reflect.bs` (decision
/// 0021 §15).
const REFLECT_PROGRAM: &str = include_str!("../../../examples/reflect.bs");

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
        writeln!(
            output,
            "  secondary: {} {:?}",
            secondary.message(),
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

/// Renders the CST dump of `parse` followed by its diagnostics.
fn render_parse(sources: &SourceMap, parse: &Parse) -> String {
    let mut output = parse.dump();
    output.push_str("--- diagnostics ---\n");
    for diagnostic in parse.diagnostics() {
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
    render_parse(&sources, &parse)
}

/// One function for each of `bodies`, so that the first error of one body
/// does not hide the errors of the others.
fn bodies(bodies: &[&str]) -> String {
    let mut text = String::new();
    for (index, body) in bodies.iter().enumerate() {
        writeln!(text, "function f{index}() ~> I32 {{ {body} }}").unwrap();
    }
    text
}

/// Parses `text` and renders only its diagnostics.
fn report(text: &str) -> String {
    let (sources, parse) = parsed(text);
    let mut output = String::new();
    for diagnostic in parse.diagnostics() {
        render_diagnostic(&sources, &mut output, diagnostic);
    }
    output
}

/// The kinds and texts of the non-trivia tokens of `text`.
fn tokens(text: &str) -> Vec<(SyntaxKind, String)> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    assert_eq!(lexed.diagnostics().as_slice(), [], "{text:?}");
    lexed
        .tokens()
        .iter()
        .filter(|token| !token.kind().is_trivia())
        .map(|token| (token.kind(), lexed.token_text(*token).to_owned()))
        .collect()
}

/// Lexes `text` in `sources` and parses all its tokens with the member
/// entry point, as if they were the contents of a literal at offset 0.
fn members_of(sources: &mut SourceMap, text: &str) -> (FileId, Parse) {
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let tokens: Vec<_> = lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), lexed.token_text(*token)))
        .collect();
    let parse = parse_members(
        file,
        TextSize::new(0),
        tokens,
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    (file, parse)
}

/// Parses `text` with the member entry point and renders the result.
fn render_members(text: &str) -> String {
    let mut sources = SourceMap::new();
    let (_, parse) = members_of(&mut sources, text);
    render_parse(&sources, &parse)
}

#[test]
fn keywords_and_new_tokens() {
    use SyntaxKind::{ClassKw, ColonColon, Ident, PrivateKw, ProtectedKw, PublicKw, Punct};
    let token = |kind: SyntaxKind, text: &str| (kind, text.to_owned());
    assert_eq!(
        tokens("class public private protected classes Public Type Self"),
        [
            token(ClassKw, "class"),
            token(PublicKw, "public"),
            token(PrivateKw, "private"),
            token(ProtectedKw, "protected"),
            token(Ident, "classes"),
            token(Ident, "Public"),
            token(Ident, "Type"),
            token(Ident, "Self"),
        ]
    );
    // `::` and `$(` by longest match; a single `:` or `$` stays a `Punct`.
    assert_eq!(
        tokens("a::b : ::: $( $ ( $"),
        [
            token(Ident, "a"),
            token(ColonColon, "::"),
            token(Ident, "b"),
            token(Punct, ":"),
            token(ColonColon, "::"),
            token(Punct, ":"),
            token(SyntaxKind::SpliceOpen, "$("),
            token(Punct, "$"),
            token(SyntaxKind::LParen, "("),
            token(Punct, "$"),
        ]
    );
}

#[test]
fn reflect_program() {
    let (_, parse) = parsed(REFLECT_PROGRAM);
    assert_eq!(parse.diagnostics().as_slice(), []);
    insta::assert_snapshot!(render(REFLECT_PROGRAM));
}

#[test]
fn class_members_through_the_typed_nodes() {
    let text = "class Point {\n    x: I32;\n    function f(b: Box(I32)) ~> Box(I32)::Item { 0 }\n    \
                comptime { }\n    y: class { };\n}\n";
    let (_, parse) = parsed(text);
    assert_eq!(parse.diagnostics().as_slice(), []);
    let class = parse.source_file().classes().next().unwrap();
    assert_eq!(class.name().unwrap().text(), "Point");
    let body = class.body().unwrap();
    assert!(body.l_brace().is_some() && body.r_brace().is_some());
    let members: Vec<_> = body.members().collect();
    let [
        Member::Field(x),
        Member::Function(f),
        Member::ComptimeBlock(_),
        Member::Field(y),
    ] = members.as_slice()
    else {
        panic!("{members:#?}");
    };
    assert_eq!(x.name().unwrap().text(), "x");
    assert!(x.colon().is_some() && x.semicolon().is_some());
    assert!(matches!(x.ty(), Some(Type::Name(_))));
    let Some(Type::Expr(y_type)) = y.ty() else {
        panic!("{y:#?}");
    };
    assert!(matches!(y_type.expression(), Some(Expr::Class(_))));
    let parameter = f.parameter_list().unwrap().parameters().next().unwrap();
    let Some(Type::Expr(parameter_type)) = parameter.ty() else {
        panic!("{parameter:#?}");
    };
    assert!(matches!(parameter_type.expression(), Some(Expr::Call(_))));
    let Some(Type::Expr(return_type)) = f.return_type().unwrap().ty() else {
        panic!("{f:#?}");
    };
    let Some(Expr::Path(path)) = return_type.expression() else {
        panic!("{return_type:#?}");
    };
    assert!(matches!(path.left(), Some(Expr::Call(_))));
    assert_eq!(path.colon_colon().unwrap().text(), "::");
    assert_eq!(path.name().unwrap().text(), "Item");
}

#[test]
fn path_call_binds_like_a_call() {
    // Decision 0020 §8: `Box(I32)::get()` is `((Box(I32))::get)()`.
    insta::assert_snapshot!(render("function main() ~> I32 { Box(I32)::get() }"));
}

#[test]
fn paths_after_names_calls_and_paths() {
    // `comptime` applies to the whole path (decision 0020 §1: `comptime
    // Point::seen()`), so its operand is the left side of no `::`.
    let text = "function main() ~> I32 { a::b; f()::g; a::b::c(); a::b()::c(); comptime f()::g() }";
    let (_, parse) = parsed(text);
    assert_eq!(parse.diagnostics().as_slice(), []);
}

#[test]
fn type_positions() {
    insta::assert_snapshot!(render(
        "function f(a: Box(I32), b: Pair(I32, Box(I32))::First, c: class { x: I32; }) \
         ~> Box(I32)::Item { 0 }\n"
    ));
}

#[test]
fn anonymous_class_expressions() {
    insta::assert_snapshot!(render(
        "function make() ~> Type {\n    class {\n        x: I32;\n        function f() ~> I32 { 1 }\n    \
         }\n}\nfunction main() ~> I32 { pick(class { }, class { y: I32; }); 0 }\n"
    ));
}

#[test]
fn splices() {
    // Decision 0021 §4: a splice belongs to the innermost literal; a splice
    // in a nested literal stays tokens of the outer splice's literal.
    insta::assert_snapshot!(render(
        "comptime {\n    inject(`{ x: $(f(g(1), `{ ) }`)); y: $(g()); }`);\n    \
         inject(`{ `{ $(nested) }` $(outer) }`);\n}\n"
    ));
}

#[test]
fn dollar_followed_by_a_parenthesis_is_not_a_splice() {
    insta::assert_snapshot!(render("comptime { inject(`{ $ (x) }`); }\n"));
}

#[test]
fn syntax_errors_in_a_class() {
    // The example "Syntax errors in a class" of decision 0020.
    let text = "class Point {\n    x: I32 = 0;\n\n    public function seen() ~> I32 {\n        1\n    \
                }\n\n    y: I32;\n}\n";
    insta::assert_snapshot!(render(text));
    let (_, parse) = parsed(text);
    let class = parse.source_file().classes().next().unwrap();
    let members: Vec<_> = class.body().unwrap().members().collect();
    let [Member::Field(x), Member::Function(seen), Member::Field(y)] = members.as_slice() else {
        panic!("{members:#?}");
    };
    assert_eq!(x.name().unwrap().text(), "x");
    assert_eq!(seen.name().unwrap().text(), "seen");
    assert!(seen.body().is_some());
    assert_eq!(y.name().unwrap().text(), "y");
}

#[test]
fn unclosed_class_ends_before_the_next_class() {
    insta::assert_snapshot!(render(
        "class A {\n    x: I32;\n    function f() ~> I32 { 1 }\n\nclass B { }\n"
    ));
}

#[test]
fn several_access_modifiers_are_reported_once() {
    insta::assert_snapshot!(report(&format!(
        "class A {{\n    public private protected x: I32;\n    private comptime {{ }}\n}}\n{MAIN}"
    )));
}

#[test]
fn access_keywords_outside_classes() {
    insta::assert_snapshot!(report(&format!(
        "public function f() ~> I32 {{ 0 }}\n{MAIN}function g() ~> I32 {{ private }}\n\
         function h(public: I32) ~> I32 {{ 0 }}\n"
    )));
}

#[test]
fn stray_members() {
    insta::assert_snapshot!(render(&format!(
        "class A {{\n    42 + {{ ; }} `{{ ; }}`;\n    x: I32;\n    ) }}` y: I32;\n}}\n{MAIN}"
    )));
}

#[test]
fn erroneous_fields() {
    insta::assert_snapshot!(report(&format!(
        "class A {{\n    a I32;\n    b: ;\n    c: I32\n    d: I32;\n    e: I32 = {{ ; }};\n    \
         f: I32 g: I32;\n    h: Box(I32;\n    i: Box::;\n}}\n{MAIN}"
    )));
}

#[test]
fn unsupported_members() {
    insta::assert_snapshot!(render(&format!(
        "class A {{\n    class B {{ x: I32; }}\n    unsafe extern function putchar(c: I32) ~> I32;\n    \
         comptime f();\n    x: I32;\n}}\n{MAIN}"
    )));
}

#[test]
fn erroneous_class_headers() {
    insta::assert_snapshot!(report(&format!(
        "class {{ x: I32; }}\nclass B\nfunction f() ~> I32 {{ 0 }}\nclass C x: I32; }}\n{MAIN}"
    )));
}

#[test]
fn class_keyword_ends_a_function_header() {
    insta::assert_snapshot!(report(&format!(
        "function f(\nclass A {{ }}\nfunction g() ~> \nclass B {{ }}\n{MAIN}"
    )));
}

#[test]
fn colon_colon_in_a_parameter() {
    // Decision 0020 §8: `x::I32` is not a parameter.
    insta::assert_snapshot!(report(&format!(
        "function f(x::I32) ~> I32 {{ 0 }}\n{MAIN}"
    )));
}

#[test]
fn unclosed_argument_groups_in_type_positions() {
    insta::assert_snapshot!(report(&format!(
        "function f(a: Box(I32 {{ 0 }}\nfunction g() ~> Box(I32 ; {{ 0 }}\n\
         function h() ~> Box(\nclass A {{ x: Box(I32 }}\n{MAIN}"
    )));
}

#[test]
fn unclosed_anonymous_class_in_a_type_position() {
    insta::assert_snapshot!(report("function f(a: class { x: I32;"));
}

#[test]
fn unexpected_colon_colon() {
    // Decision 0020 §8: the left side of `::` is a name or a call.
    insta::assert_snapshot!(report(&bodies(&[
        "1::a",
        "unit::a",
        "`{ }`::a",
        "class { }::a",
        "unsafe { f() }::a",
        "a::",
        "a::1",
        "::a",
    ])));
}

#[test]
fn named_classes_outside_the_top_level() {
    insta::assert_snapshot!(report(&format!(
        "{}comptime {{ class C {{ }}; }}
",
        bodies(&[
            "class A { }; 0",
            "unsafe { class B { } }; 0",
            "f(class D { })"
        ])
    )));
}

#[test]
fn erroneous_anonymous_classes() {
    insta::assert_snapshot!(report(&bodies(&[
        "class { comptime { } x: I32; }",
        "class { comptime f(); }",
        "class",
        "class;",
        "class { x I32; }",
        "class { x: I32;",
    ])));
}

#[test]
fn compile_time_code_in_type_positions() {
    // Decision 0020 §7: a type position is a compile-time context.
    insta::assert_snapshot!(report(&format!(
        "function f(a: Box(comptime I32)) ~> Box(comptime 1) {{ 0 }}\n\
         class A {{ x: Box(comptime I32); }}\n{MAIN}"
    )));
}

#[test]
fn compile_time_code_in_a_splice() {
    // Decision 0021 §4: a splice of a literal in a compile-time context is
    // in that context.
    insta::assert_snapshot!(report(
        "comptime { inject(`{ x: $(comptime f()); }`); }\n\
         function main() ~> I32 { f(`{ $(comptime g()) }`); 0 }\n"
    ));
}

#[test]
fn erroneous_splices() {
    insta::assert_snapshot!(report(&format!(
        "{}$(x)\nclass A {{ $(y) }}\n",
        bodies(&[
            "$(1)",
            "f(`{ $() }`)",
            "f(`{ $( /* c */ ) }`)",
            "f(`{ $(1 }`)",
            "f(`{ $(1 2) }`)",
            "f(`{ $(1;) }`)",
            "f($(1))",
        ])
    )));
}

#[test]
fn member_entry_point_parses_valid_members() {
    let text = "x: I32;\nfunction f() ~> I32 { 1 }\ncomptime { }\n";
    let mut sources = SourceMap::new();
    let (_, parse) = members_of(&mut sources, text);
    assert_eq!(parse.diagnostics().as_slice(), []);
    let members: Vec<_> = parse.members().unwrap().members().collect();
    assert!(
        matches!(
            members.as_slice(),
            [
                Member::Field(_),
                Member::Function(_),
                Member::ComptimeBlock(_)
            ]
        ),
        "{members:#?}"
    );
    insta::assert_snapshot!(render_members(text));
}

#[test]
fn member_entry_point_reports_invalid_members() {
    insta::assert_snapshot!(render_members(
        "42 } public y: I32 = 1;\nclass B { }\n}` function f() ~> I32 { 0 }"
    ));
}

#[test]
fn a_static_function_without_a_body_stays_a_syntax_error() {
    // At the top level, a function may end in `;` instead of a body, which semantic analysis
    // reports unless it is an intrinsic declaration of `core` (`E0081`); in a class, a static
    // function without a body stays `E0021`, without the help to declare an extern function
    // (#373; decision 0033-core-library-and-prelude, §3).
    let text = "class P {\n    function f() ~> I32;\n}\nfunction g() ~> I32;\nfunction h();\n\
                function k;\n";
    let (_, parse) = parsed(text);
    let helps: Vec<(&str, Vec<String>)> = parse
        .diagnostics()
        .iter()
        .map(|diagnostic| (diagnostic.message(), diagnostic.help().to_vec()))
        .collect();
    assert_eq!(helps, [("expected `{`, found `;`", Vec::new())]);
    insta::assert_snapshot!(report(text));
}

#[test]
fn a_top_level_function_ends_in_a_semicolon_without_a_body() {
    // With or without a signature, with attributes before it (decision
    // 0033-core-library-and-prelude, §3, Grammar).
    let text = "[[intrinsic::read_env]]\nexport function read_env(name: TokenSequence) ~> I32;\n\
                [[intrinsic::Memoize]]\nexport function Memoize;\n";
    let (_, parse) = parsed(text);
    assert!(parse.diagnostics().is_empty(), "{:?}", parse.diagnostics());
    let functions: Vec<_> = parse
        .source_file()
        .syntax()
        .children()
        .filter_map(cst::Function::cast)
        .collect();
    assert_eq!(functions.len(), 2);
    for function in &functions {
        assert!(function.body().is_none());
        assert_eq!(
            function
                .semicolon()
                .map(|token| token.text().to_owned())
                .as_deref(),
            Some(";")
        );
        assert_eq!(function.attributes().count(), 1);
    }
    assert!(functions[0].return_type().is_some());
    assert!(functions[1].parameter_list().is_none());
    insta::assert_snapshot!(parse.dump());
}

#[test]
fn a_class_ends_in_a_semicolon_without_a_body() {
    // `class Name;` is `class Name {}` at the top level; in a class body it is a nested class,
    // which is not supported yet, and the `;` belongs to it; `class;` in a type position stays a
    // syntax error (decision 0033-core-library-and-prelude, §3).
    let text = "[[intrinsic::I32]]\nexport class I32;\nclass Marker;\nclass P {\n    class Inner;\n    x: I32;\n}\n";
    let (_, parse) = parsed(text);
    let classes: Vec<_> = parse
        .source_file()
        .syntax()
        .children()
        .filter_map(cst::Class::cast)
        .collect();
    assert_eq!(classes.len(), 3);
    assert!(classes[0].body().is_none());
    assert!(classes[0].semicolon().is_some());
    assert!(classes[1].semicolon().is_some());
    assert!(classes[2].semicolon().is_none());
    assert_eq!(classes[2].body().unwrap().members().count(), 1);
    insta::assert_snapshot!(report(text));
    let (_, parse) = parsed("function f() ~> class; { 0 }\n");
    let first = parse.diagnostics().iter().next().unwrap();
    assert_eq!(
        first
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0021")
    );
}

#[test]
fn member_entry_point_over_no_tokens() {
    let mut sources = SourceMap::new();
    let (_, parse) = members_of(&mut sources, "");
    assert_eq!(parse.diagnostics().as_slice(), []);
    assert_eq!(parse.members().unwrap().members().count(), 0);
    // A file parse has no members root.
    assert!(parsed("").1.members().is_none());
}

#[test]
fn typed_views_of_the_new_nodes() {
    let text = "class A { x: I32; function f() ~> I32 { 0 } comptime { \
                inject(`{ $(g(1)) `{ $(h) }` }`); } }\n\
                function main() ~> I32 { pick(class { y: I32; }, unit, `{ }`) }\n";
    let (_, parse) = parsed(text);
    assert_eq!(parse.diagnostics().as_slice(), []);
    let root = parse.syntax();

    // Members and type positions cast only from their own kinds, and their
    // syntax is the node they were cast from.
    let class = parse.source_file().classes().next().unwrap();
    assert_eq!(class.class_kw().unwrap().text(), "class");
    for member in class.body().unwrap().members() {
        assert!(Member::can_cast(member.syntax().kind()));
        assert_eq!(Member::cast(member.syntax().clone()), Some(member.clone()));
    }
    assert!(!Member::can_cast(SyntaxKind::Class));
    assert_eq!(Member::cast(class.syntax().clone()), None);
    let field_type = root.descendants().find_map(Type::cast).unwrap();
    assert_eq!(field_type.syntax().to_string(), "I32");
    assert!(Type::can_cast(SyntaxKind::TypeExpr) && !Type::can_cast(SyntaxKind::Path));
    assert_eq!(Type::cast(class.syntax().clone()), None);

    // A splice belongs to the innermost literal (decision 0021, §4).
    let literal = root.descendants().find_map(TokenSequence::cast).unwrap();
    let splices: Vec<_> = literal.splices().collect();
    let [splice] = splices.as_slice() else {
        panic!("{splices:#?}");
    };
    assert_eq!(splice.open().unwrap().text(), "$(");
    assert!(matches!(splice.expression(), Some(Expr::Call(_))));
    assert_eq!(splice.r_paren().unwrap().text(), ")");

    // The arguments of `pick`: an anonymous class, `unit` and a literal.
    let arguments: Vec<_> = root
        .descendants()
        .filter_map(ArgumentList::cast)
        .last()
        .unwrap()
        .arguments()
        .collect();
    let [Expr::Class(anonymous), unit, tokens] = arguments.as_slice() else {
        panic!("{arguments:#?}");
    };
    assert_eq!(anonymous.class_kw().unwrap().text(), "class");
    assert_eq!(anonymous.body().unwrap().members().count(), 1);
    for (argument, text) in [
        (&arguments[0], "class { y: I32; }"),
        (unit, "unit"),
        (tokens, "`{ }`"),
    ] {
        assert_eq!(argument.syntax().to_string(), text);
    }
}

#[test]
fn unsafe_function_in_a_class() {
    // As at the top level (decision 0017, §4): reported on `function`, and
    // the function is a member.
    let text = format!("class A {{\n    unsafe function f() ~> I32 {{ 0 }}\n}}\n{MAIN}");
    insta::assert_snapshot!(report(&text));
    let (_, parse) = parsed(&text);
    let class = parse.source_file().classes().next().unwrap();
    let members: Vec<_> = class.body().unwrap().members().collect();
    assert!(
        matches!(members.as_slice(), [Member::Function(_)]),
        "{members:#?}"
    );
}

#[test]
fn path_without_a_name_in_a_parameter_type() {
    // The parameter's first problem; the rest of the header is fine.
    insta::assert_snapshot!(report(&format!(
        "function f(a: Box::, b: I32) ~> I32 {{ 0 }}\n{MAIN}"
    )));
}

#[test]
fn lexical_error_after_colon_colon() {
    // The lexer reported the character; the path reports nothing more.
    let (_, parse) = parsed("function main() ~> I32 { a::€ }");
    let codes: Vec<_> = parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str().to_owned())
        .collect();
    assert_eq!(codes, ["E0014"]);
}

#[test]
fn paths_nested_too_deeply() {
    // Each path adds a level to its left side (decision 0020, §2, "Depth"):
    // a name and 255 paths are 256 levels, the 256th path is one too many.
    let valid = format!("function main() ~> I32 {{ a{} }}", "::b".repeat(255));
    assert_eq!(parsed(&valid).1.diagnostics().as_slice(), []);
    let text = format!("function main() ~> I32 {{ a{} }}", "::b".repeat(256));
    let (sources, parse) = parsed(&text);
    let [diagnostic] = parse.diagnostics().as_slice() else {
        panic!("{:#?}", parse.diagnostics());
    };
    assert_eq!(diagnostic.message(), "expression is nested too deeply");
    let span = diagnostic.primary_label().unwrap().span();
    assert_eq!(sources.resolve(span).unwrap(), "::");
    assert_eq!(
        usize::from(span.range().start()),
        text.rfind("::b").unwrap()
    );
}

/// The members of the unclosed anonymous classes in the regression tests
/// of unclosed anonymous classes: a field whose type is a closed anonymous
/// class, a field and a static function, followed by a top-level class.
const UNCLOSED_MEMBERS: &str =
    "a: class { b: I32; }; c: I32;\nfunction g() ~> Unit { }\nclass B { }\n";

/// Asserts that `text`, whose first line ends with the unclosed anonymous
/// class `class {`, followed by [`UNCLOSED_MEMBERS`],
/// reports only that `{` (`E0022`, decision 0020, §2), that the class has
/// the members `a`, `c` and `g`, and that `B` is a top-level class.
fn assert_unclosed_anonymous_class(text: &str) {
    let column = text.find(UNCLOSED_MEMBERS).unwrap() - 1;
    let (sources, parse) = parsed(text);
    let mut output = String::new();
    for diagnostic in parse.diagnostics() {
        render_diagnostic(&sources, &mut output, diagnostic);
    }
    assert_eq!(
        output,
        format!(
            "[E0022] unclosed `{{` @ 1:{column} \"{{\"\n  label: this `{{` is never closed\n  \
             note: the class ends before the next `class` or at the end of the file\n  \
             help: add a `}}` that closes the class\n"
        ),
        "{text:?}"
    );
    let root = parse.syntax();
    let class = root
        .descendants()
        .find(|node| node.kind() == SyntaxKind::ClassExpr)
        .unwrap();
    let body = class.children().find_map(cst::ClassBody::cast).unwrap();
    assert!(body.r_brace().is_none(), "{text:?}");
    let names: Vec<_> = body
        .members()
        .map(|member| match member {
            Member::Field(field) => field.name().unwrap().text().to_owned(),
            Member::Function(function) => function.name().unwrap().text().to_owned(),
            Member::ComptimeBlock(_) => panic!("{text:?}"),
        })
        .collect();
    assert_eq!(names, ["a", "c", "g"], "{text:?}");
    let classes: Vec<_> = parse.source_file().classes().collect();
    let [b] = classes.as_slice() else {
        panic!("{classes:#?}");
    };
    assert_eq!(b.name().unwrap().text(), "B");
    assert!(b.body().unwrap().r_brace().is_some());
}

#[test]
fn unclosed_anonymous_class_in_a_parameter_type() {
    // The class is the parameter's type, and the function ends where the
    // class ends: no missing `)` or body is reported.
    let text = format!("function f(x: class {{ {UNCLOSED_MEMBERS}");
    assert_unclosed_anonymous_class(&text);
    insta::assert_snapshot!(render(&text));
}

#[test]
fn unclosed_anonymous_class_in_a_return_type() {
    assert_unclosed_anonymous_class(&format!("function f() ~> class {{ {UNCLOSED_MEMBERS}"));
}

#[test]
fn unclosed_anonymous_class_in_an_argument_group_of_a_type_position() {
    assert_unclosed_anonymous_class(&format!(
        "function f(x: Box(I32, class {{ {UNCLOSED_MEMBERS}"
    ));
}

#[test]
fn unclosed_anonymous_class_in_a_type_position_in_a_body() {
    // The field type of an anonymous class expression in a body. Both
    // classes are unclosed, as in a declared class: each is reported, and
    // both end before `class B`.
    let text = format!("function f() ~> I32 {{ class {{ x: class {{ {UNCLOSED_MEMBERS}");
    let (sources, parse) = parsed(&text);
    let mut output = String::new();
    for diagnostic in parse.diagnostics() {
        render_diagnostic(&sources, &mut output, diagnostic);
    }
    insta::assert_snapshot!(output);
    let classes: Vec<_> = parse.source_file().classes().collect();
    assert!(
        matches!(classes.as_slice(), [b] if b.name().unwrap().text() == "B"),
        "{classes:#?}"
    );
}

#[test]
fn unclosed_anonymous_class_in_an_expression() {
    // The body ends where the class ends, and only the class is reported.
    assert_unclosed_anonymous_class(&format!(
        "function f() ~> I32 {{ class {{ {UNCLOSED_MEMBERS}"
    ));
    assert_unclosed_anonymous_class(&format!(
        "function f() ~> I32 {{ pick(1, class {{ {UNCLOSED_MEMBERS}"
    ));
    assert_unclosed_anonymous_class(&format!(
        "comptime {{ unsafe {{ f(class {{ {UNCLOSED_MEMBERS}"
    ));
}

#[test]
fn unclosed_anonymous_class_in_a_declared_class() {
    // Both classes are unclosed; each ends before `class B`.
    let text = format!("class A {{ x: class {{ {UNCLOSED_MEMBERS}");
    insta::assert_snapshot!(report(&text));
    let (_, parse) = parsed(&text);
    let names: Vec<_> = parse
        .source_file()
        .classes()
        .map(|class| class.name().unwrap().text().to_owned())
        .collect();
    assert_eq!(names, ["A", "B"]);
}

#[test]
fn unclosed_anonymous_class_at_the_end_of_the_file() {
    assert_eq!(
        report("function f(x: class { a: class { b: I32; }; c: I32;"),
        "[E0022] unclosed `{` @ 1:21 \"{\"\n  label: this `{` is never closed\n  \
         note: the class ends before the next `class` or at the end of the file\n  \
         help: add a `}` that closes the class\n"
    );
    assert_eq!(
        report("function f() ~> I32 { f(class { a: I32;")
            .lines()
            .next(),
        Some("[E0022] unclosed `{` @ 1:31 \"{\"")
    );
}

#[test]
fn comptime_without_a_block_in_an_anonymous_class() {
    // As in a declared class (owner decision on #330): `E0021`, not
    // `E0023`.
    insta::assert_snapshot!(report(
        "function f() ~> I32 { class { comptime f(); x: I32; } }"
    ));
}

#[test]
fn unclosed_unsafe_block_in_an_argument_group() {
    // Not a class: the argument group ends before it, as at any `{`.
    insta::assert_snapshot!(report(&format!(
        "function f(x: Box(unsafe {{ 1 ) ~> I32 {{ 0 }}\n{MAIN}"
    )));
}

#[test]
fn deeply_nested_unclosed_anonymous_classes() {
    // Beyond the depth limit, the members of an unclosed class are not
    // parsed to find its end: it extends to the end of the file, and the
    // expression stage reports the depth.
    let text = format!(
        "function f(x: {}I32;\nclass B {{ }}\n",
        "class { a: ".repeat(257)
    );
    let (_, parse) = parsed(&text);
    let codes: Vec<_> = parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str().to_owned())
        .collect();
    assert_eq!(codes.first().map(String::as_str), Some("E0022"));
    assert!(codes.iter().any(|code| code == "E0025"), "{codes:?}");
    // The innermost classes extend to the end of the file, so `B` is a
    // member there.
    assert_eq!(parse.source_file().classes().count(), 0);
}

#[test]
fn missing_parts_of_the_last_member_are_labeled_after_it() {
    // A part that is missing before the `}` that closes the class, or
    // before the next field, is labeled with an empty label directly after
    // the member's last token, not on the `}` or the next field (owner,
    // #339), as before a member keyword. The message keeps the token found.
    insta::assert_snapshot!(report(&format!(
        "class A {{ x: I32; y: I32 }}\nclass B {{ x }}\nclass C {{ x: }}\n\
         class D {{ function f() ~> I32 }}\nclass E {{ comptime }}\n\
         class F {{ x: Box(I32 }}\nclass G {{ x: I32 y: I32; }}\n\
         class H {{ x: I32 }}` }}\n{MAIN}"
    )));
}

#[test]
fn missing_parts_in_an_anonymous_class_are_labeled_after_the_member() {
    insta::assert_snapshot!(report(&format!(
        "class A {{ inner: class {{ x: I32 }}; }}\n\
         function f() ~> I32 {{ class {{ y: I32 }} }}\n{MAIN}"
    )));
}

/// Parses `text` as `fragment` in the parse mode with splices, checks the
/// round trip and renders the CST dump and the diagnostics.
fn render_spliced(text: &str, fragment: Fragment) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_with_splices(file, text, fragment, &OperatorEnvironment::new()).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    render_parse(&sources, &parse)
}

/// The messages of the diagnostics of `text` parsed as `fragment` in the
/// parse mode with splices.
fn spliced_messages(text: &str, fragment: Fragment) -> Vec<String> {
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let parse = parse_with_splices(file, text, fragment, &OperatorEnvironment::new()).unwrap();
    assert_eq!(parse.syntax().to_string(), text, "not lossless");
    parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect()
}

#[test]
fn splices_as_names_of_members() {
    // The example "A spliced name" of decision 0021, §15: the splices are
    // the names of a field and a static function (owner, #339).
    insta::assert_snapshot!(render_spliced(
        "$(field_name(T, 0)): I32; function $(field_name(T, 0))() ~> I32 { 0 }",
        Fragment::Members
    ));
}

#[test]
fn splices_as_names_types_and_expressions_of_declarations() {
    insta::assert_snapshot!(render_spliced(
        "class $(name) { x: $(T); y: Box($(T))::Make(); }
         unsafe extern function $(name)(c: $(T)) ~> $(T);
         function seen() ~> I32 { comptime let x = $(v); f($(a), `{ $(b) }`)($(c)::d()) }",
        Fragment::Declarations
    ));
}

#[test]
fn splices_in_anonymous_classes_and_unsafe_blocks() {
    insta::assert_snapshot!(render_spliced(
        "inner: class { $(n): $(T); }; function f() ~> I32 { unsafe { $(x) } }",
        Fragment::Members
    ));
}

#[test]
fn splices_elsewhere_are_errors_in_the_parse_mode_with_splices() {
    let declarations = |text: &str| spliced_messages(text, Fragment::Declarations);
    // A parameter name, the name after `::`, a keyword and a delimiter.
    assert_eq!(
        declarations("function f($(n): I32) ~> I32 { 0 }"),
        ["unexpected `$(`"]
    );
    assert_eq!(
        declarations("function f() ~> I32 { A::$(n)() }"),
        ["unexpected `$(`"]
    );
    assert_eq!(declarations("$(k) f() ~> I32 { 0 }"), ["unexpected `$(`"]);
    assert_eq!(
        declarations("function f$(x) ~> I32 { 0 }"),
        ["unexpected `$(`"]
    );
    // Two names in a row, and a splice as a statement keyword.
    assert_eq!(
        spliced_messages("x $(y): I32;", Fragment::Members),
        ["unexpected `$(`"]
    );
    // An empty and an unclosed splice in a name position.
    assert_eq!(
        declarations("function $()() ~> I32 { 0 }"),
        ["expected an expression, found `)`"]
    );
    assert_eq!(
        declarations("function $(f( ~> I32 { 0 }")
            .first()
            .map(String::as_str),
        Some("unclosed `$(`")
    );
    // A missing `;` before a field with a spliced name is its only problem,
    // labeled directly after the field. In this parse mode, every
    // diagnostic about a `$(` is ``unexpected `$(` ``.
    let text = "x: I32 $(y): I32;";
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let parse =
        parse_with_splices(file, text, Fragment::Members, &OperatorEnvironment::new()).unwrap();
    let [diagnostic] = parse.diagnostics().as_slice() else {
        panic!("expected one diagnostic: {:?}", parse.diagnostics());
    };
    assert_eq!(diagnostic.message(), "unexpected `$(`");
    let range = diagnostic.primary_label().unwrap().span().range();
    assert_eq!(range, TextRange::empty(TextSize::new(6)));
    assert_eq!(parse.members().unwrap().members().count(), 2);
}

#[test]
fn outside_the_parse_mode_with_splices_a_splice_is_unexpected() {
    let (_, parse) = parsed("function $(n)() ~> I32 { $(x) }");
    let messages: Vec<_> = parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect();
    assert_eq!(messages, ["unexpected `$(`", "unexpected `$(`"]);
    let mut sources = SourceMap::new();
    let (_, parse) = members_of(&mut sources, "$(n): I32;");
    assert_eq!(
        parse.diagnostics().as_slice()[0].message(),
        "unexpected `$(`"
    );
}

#[test]
fn deeply_nested_splices_in_the_parse_mode_with_splices() {
    // Splices in a name, a type and an expression count toward the depth
    // limit, so hostile input cannot overflow the stack.
    let nested = format!("{}x{}", "$(".repeat(300), ")".repeat(300));
    for text in [
        format!("function {nested}() ~> I32 {{ 0 }}"),
        format!("function f() ~> {nested} {{ 0 }}"),
        format!("function f() ~> I32 {{ {nested} }}"),
    ] {
        let messages = spliced_messages(&text, Fragment::Declarations);
        assert!(
            messages
                .iter()
                .any(|message| message == "expression is nested too deeply"),
            "{messages:?}"
        );
    }
}
