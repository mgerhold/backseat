//! Attributes in the AST (decision 0036, §7): the attribute nodes of
//! classes, functions, extern declarations and fields, their paths, the
//! `intrinsic` flag, the span of their arguments, their provenance and
//! parent, their written order (also across `export`), the malformed
//! attributes that are not lowered, unique IDs, attributes of injected
//! classes and members, and the `dump ast` snapshot.
#![cfg(test)]

use std::collections::HashSet;

use backseat_ast::{
    Ast, AttributeId, DeclId, Expr, MemberId, NodeId, Origin, lower, lower_injected, lower_members,
};
use backseat_base::{FileId, LineIndex, SourceMap, Span, TextRange, TextSize};
use backseat_syntax::{SyntaxKind, parse, parse_members, parse_tokens};

/// A file with attributes on every kind of declaration and member that
/// holds them, with arguments, trivia between the brackets, attributes on
/// both sides of `export` and a malformed attribute.
const ATTRIBUTED: &str = "/// A point.
[[derive::add_fields]]
[ [derive::add_tag] ]
export class Point {
    [[serde::skip]] x: I32;
    [[intrinsic::make]]
    function make() ~> I32 { 0 }
}

[[a]] export [[b]] [[c d]] [[e(1, `{ x }`)]] class Q { }

[[log::trace]]
function main() ~> I32 { 0 }

[[c::pure]]
unsafe extern function putchar(c: I32) ~> I32;
";

/// Parses and lowers `text` as the file `test.bs` and returns the source
/// map and the AST.
fn lower_text(text: &str) -> (SourceMap, Ast) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let ast = lower(&parse(file, text).unwrap()).unwrap();
    (sources, ast)
}

/// The module of the file root.
fn file_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}

/// The source text of the provenance span of `node`.
fn text_of<'a>(sources: &'a SourceMap, ast: &Ast, node: impl Into<NodeId>) -> &'a str {
    let span = ast.provenance(node).unwrap().span().unwrap();
    sources.resolve(span).unwrap()
}

/// The paths of `attributes`, each with the text of its provenance span.
fn written(sources: &SourceMap, ast: &Ast, attributes: &[AttributeId]) -> Vec<(String, String)> {
    attributes
        .iter()
        .map(|&id| {
            (
                ast.attribute(id).unwrap().path_text(),
                text_of(sources, ast, id).to_owned(),
            )
        })
        .collect()
}

/// The span of the `inject` call of the tests, in a file of its own.
fn call_span(sources: &mut SourceMap) -> Span {
    let file: FileId = sources.add("call.bs", "x").unwrap();
    Span::new(file, TextRange::default())
}

/// The start and the tokens of the contents of the first literal of the
/// first compile-time block of the file root.
fn literal_tokens(ast: &Ast) -> (TextSize, Vec<(SyntaxKind, String)>) {
    let (_, block) = ast.comptime_blocks(file_module(ast)).next().unwrap();
    let body = ast.block(block.body()).unwrap();
    let Some(Expr::Call { args, .. }) = ast.expr(ast.stmt(body.statements()[0]).unwrap().expr())
    else {
        panic!("a call expected");
    };
    let Some(Expr::TokenSequence(tokens)) = ast.expr(args.as_slice()[0]) else {
        panic!("a literal expected");
    };
    let start = tokens.tokens()[0].span().range().start();
    let tokens = tokens
        .tokens()
        .iter()
        .map(|token| (token.kind(), token.text().to_owned()))
        .collect();
    (start, tokens)
}

#[test]
fn attributes_of_declarations_and_members() {
    let (sources, ast) = lower_text(ATTRIBUTED);
    let module = file_module(&ast);
    let classes: Vec<_> = ast.classes(module).collect();
    let [(point_id, point), (q_id, q)] = classes.as_slice() else {
        panic!("two classes expected");
    };
    assert_eq!(
        written(&sources, &ast, point.attributes()),
        [
            ("derive::add_fields".into(), "[[derive::add_fields]]".into()),
            ("derive::add_tag".into(), "[ [derive::add_tag] ]".into()),
        ]
    );
    // The class's provenance starts at its first attribute.
    assert!(text_of(&sources, &ast, *point_id).starts_with("[[derive::add_fields]]"));
    for &attribute in point.attributes() {
        assert_eq!(ast.parent(attribute), Some(NodeId::Class(*point_id)));
        assert!(!ast.attribute(attribute).unwrap().is_intrinsic());
    }

    // Written order across `export`; the malformed `[[c d]]` is no node;
    // the arguments are kept as a span.
    assert_eq!(
        written(&sources, &ast, q.attributes()),
        [
            ("a".into(), "[[a]]".into()),
            ("b".into(), "[[b]]".into()),
            ("e".into(), "[[e(1, `{ x }`)]]".into()),
        ]
    );
    let e = ast.attribute(q.attributes()[2]).unwrap();
    assert_eq!(
        sources.resolve(e.arguments().unwrap()).unwrap(),
        "(1, `{ x }`)"
    );
    assert_eq!(ast.parent(q.attributes()[0]), Some(NodeId::Class(*q_id)));
    assert!(
        ast.attribute(q.attributes()[0])
            .unwrap()
            .arguments()
            .is_none()
    );

    // Members.
    let [MemberId::Field(x), MemberId::Function(make)] = point.members() else {
        panic!("a field and a function expected");
    };
    let field = ast.field(*x).unwrap();
    assert_eq!(
        written(&sources, &ast, field.attributes()),
        [("serde::skip".into(), "[[serde::skip]]".into())]
    );
    assert_eq!(ast.parent(field.attributes()[0]), Some(NodeId::Field(*x)));
    assert_eq!(text_of(&sources, &ast, *x), "[[serde::skip]] x: I32;");
    let make_attributes = ast.function(*make).unwrap().attributes();
    let intrinsic = ast.attribute(make_attributes[0]).unwrap();
    assert!(intrinsic.is_intrinsic());
    assert_eq!(
        intrinsic
            .path()
            .iter()
            .map(backseat_ast::Ident::text)
            .collect::<Vec<_>>(),
        ["intrinsic", "make"]
    );

    // Functions and extern declarations.
    let (main_id, main) = ast
        .functions(module)
        .find(|(_, function)| function.name().unwrap().text() == "main")
        .unwrap();
    assert_eq!(
        written(&sources, &ast, main.attributes()),
        [("log::trace".into(), "[[log::trace]]".into())]
    );
    assert_eq!(
        ast.parent(main.attributes()[0]),
        Some(NodeId::Function(main_id))
    );
    let (extern_id, putchar) = ast.extern_functions(module).next().unwrap();
    assert_eq!(
        written(&sources, &ast, putchar.attributes()),
        [("c::pure".into(), "[[c::pure]]".into())]
    );
    assert_eq!(
        ast.parent(putchar.attributes()[0]),
        Some(NodeId::ExternFunction(extern_id))
    );

    // Every attribute has its own ID.
    let ids: Vec<AttributeId> = [point.attributes(), q.attributes(), field.attributes()]
        .into_iter()
        .chain([make_attributes, main.attributes(), putchar.attributes()])
        .flatten()
        .copied()
        .collect();
    assert_eq!(ids.len(), 9);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
}

#[test]
fn declarations_without_attributes_hold_none() {
    let (_, ast) = lower_text("class P { x: I32; }\nfunction main() ~> I32 { 0 }\n");
    let module = file_module(&ast);
    let (_, class) = ast.classes(module).next().unwrap();
    assert_eq!(class.attributes(), []);
    let [MemberId::Field(x)] = class.members() else {
        panic!("a field expected");
    };
    assert_eq!(ast.field(*x).unwrap().attributes(), []);
    let (_, main) = ast.functions(module).next().unwrap();
    assert_eq!(main.attributes(), []);
}

#[test]
fn attributes_before_no_declaration_are_not_lowered() {
    // Decision 0036, §4: the list is an error node, the item after it is
    // lowered without attributes.
    let (_, ast) = lower_text("[[a]] comptime { }\nclass P {\n    [[b]]\n}\n");
    let module = file_module(&ast);
    assert_eq!(ast.comptime_blocks(module).count(), 1);
    let (_, class) = ast.classes(module).next().unwrap();
    assert_eq!(class.attributes(), []);
    assert_eq!(class.members(), []);
}

#[test]
fn attributes_of_injected_classes() {
    // Decision 0036, §13: an attribute in injected tokens belongs to the
    // injected class, with the injection's provenance.
    let text = "comptime {
    inject(`{ [[derive::add_tag]] class Gen { a: I32; } }`);
}
";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let (start, tokens) = literal_tokens(&ast);
    let injected = parse_tokens(
        file,
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert!(injected.diagnostics().is_empty());
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let call = call_span(&mut sources);
    let decls = lower_injected(&injected, &mut ast, Origin::Block(block), call, &[]).unwrap();
    let [DeclId::Class(class_id)] = decls.as_slice() else {
        panic!("a class expected: {decls:?}");
    };
    let class = ast.class(*class_id).unwrap();
    assert_eq!(
        written(&sources, &ast, class.attributes()),
        [("derive::add_tag".into(), "[[derive::add_tag]]".into())]
    );
    let attribute = class.attributes()[0];
    assert_eq!(ast.parent(attribute), Some(NodeId::Class(*class_id)));
    assert_eq!(
        ast.provenance(attribute).unwrap().injection(),
        Some((Origin::Block(block), call))
    );
}

#[test]
fn attributes_of_injected_members() {
    let text = "comptime {
    inject(`{ [[serde::skip]] a: I32; }`);
}
";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let (start, tokens) = literal_tokens(&ast);
    let members = parse_members(
        file,
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let call = call_span(&mut sources);
    let lowered = lower_members(&members, &mut ast, Origin::Block(block), call, &[]).unwrap();
    let [MemberId::Field(field_id)] = lowered.as_slice() else {
        panic!("a field expected: {lowered:?}");
    };
    let field = ast.field(*field_id).unwrap();
    assert_eq!(
        written(&sources, &ast, field.attributes()),
        [("serde::skip".into(), "[[serde::skip]]".into())]
    );
    assert_eq!(
        ast.parent(field.attributes()[0]),
        Some(NodeId::Field(*field_id))
    );
    assert_eq!(
        ast.provenance(field.attributes()[0]).unwrap().injection(),
        Some((Origin::Block(block), call))
    );
}

#[test]
fn dump_of_attributes() {
    let (_, ast) = lower_text(ATTRIBUTED);
    insta::assert_snapshot!(ast.dump(&LineIndex::new(ATTRIBUTED).unwrap()));
}

#[test]
fn attribute_ids_are_not_reused_after_a_rollback() {
    // Decision 0014, §1: an attribute allocated in a rolled-back transaction keeps its ID.
    let (_, mut ast) = lower_text("[[a]] class P { }\n");
    let (_, class) = ast.classes(file_module(&ast)).next().unwrap();
    let written = class.attributes()[0];
    let provenance = ast.provenance(written).unwrap().clone();
    let attribute = || {
        backseat_ast::Attribute::new(
            vec![backseat_ast::Ident::new("b", provenance.clone())],
            None,
        )
    };
    ast.begin(file_module(&ast)).unwrap();
    let first = ast
        .alloc_attribute(attribute(), provenance.clone())
        .unwrap();
    ast.roll_back().unwrap();
    let second = ast
        .alloc_attribute(attribute(), provenance.clone())
        .unwrap();
    assert_ne!(first, second);
    assert_ne!(first, written);
    assert_ne!(second, written);
    assert_eq!(ast.attribute(second).unwrap().path_text(), "b");
}
