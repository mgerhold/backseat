//! Tests of the syntax of Milestone 3b in the AST (#331): classes and their
//! members, type positions, paths, anonymous class expressions and splices.
//! They cover the IDs, parents and provenance of each new node kind, the
//! member order, the lowering of erroneous members, nested calls and chains
//! in type positions, anonymous classes in field types, splices of nested
//! literals, the lowering of injected members and injected classes, the
//! store's building methods and expression edits for the new nodes, deep
//! nesting, and `dump ast` snapshots.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{
    Ast, AstError, Class, ClassId, DeclId, DeclPosition, Expr, ExprId, ExprSlot, Field, FunctionId,
    Ident, MemberId, NodeId, Provenance, TypeExpr, TypeExprId, lower, lower_injected,
    lower_members,
};
use backseat_base::{FileId, LineIndex, SourceMap, Span, TextRange, TextSize};
use backseat_syntax::{Parse, parse, parse_members, parse_tokens};

/// The reference program of Milestone 3b, `examples/reflect.bs` (decision
/// 0021, §15).
const REFLECT_PROGRAM: &str = include_str!("../../../examples/reflect.bs");

/// A class with every kind of member, every kind of type position, a
/// chain of paths, an anonymous class in a field type and in a body, and a
/// literal with splices, one of them in a nested literal and one with a
/// literal inside.
const CLASS_PROGRAM: &str = "class Outer {
    x: Box(Box(I32));

    comptime {
        inject(`{ y: $(FieldType(Self, 0)); `{ $(nested) }` }`);
    }

    function get(p: P::Make()) ~> Outer(I32)::Make() {
        Outer(I32)::Make()::get()
    }

    inner: class {
        z: I32;

        function zero() ~> I32 {
            0
        }
    };

    w: I32;
}

function main() ~> I32 {
    comptime class { a: I32; };
    `{ $(`{ $(1) }`) }`;
    Outer::get()
}
";

/// Parses and lowers `text` as the file `test.bs` and returns the source
/// map, the parse and the AST.
fn lower_text(text: &str) -> (SourceMap, Parse, Ast) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let ast = lower(&parse).unwrap();
    (sources, parse, ast)
}

/// Renders the source text, the AST dump and the syntax diagnostics of
/// `text`, for snapshots.
fn render(text: &str) -> String {
    let (_, parse, ast) = lower_text(text);
    let mut output = format!(
        "--- source ---\n{text}\n--- ast ---\n{}",
        ast.dump(&LineIndex::new(text).unwrap())
    );
    output.push_str("--- syntax diagnostics ---\n");
    for diagnostic in parse.diagnostics() {
        let span = diagnostic.primary_label().unwrap().span();
        writeln!(
            output,
            "{} @ {}..{}",
            diagnostic.message(),
            u32::from(span.range().start()),
            u32::from(span.range().end()),
        )
        .unwrap();
    }
    output
}

/// The children of `node` in the AST, in order: those of the earlier node
/// kinds and those of the new ones (members, type positions, paths,
/// anonymous classes and splices).
fn children(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    match node {
        NodeId::Module(module) => ast.decls(module).map(NodeId::from).collect(),
        NodeId::Function(id) => {
            let function = ast.function(id).unwrap();
            function
                .attributes()
                .iter()
                .map(|&attribute| attribute.into())
                .chain([
                    function.params().into(),
                    function.return_type().into(),
                    function.body().into(),
                ])
                .collect()
        }
        NodeId::ExternFunction(id) => {
            let function = ast.extern_function(id).unwrap();
            function
                .attributes()
                .iter()
                .map(|&attribute| attribute.into())
                .chain([function.params().into(), function.return_type().into()])
                .collect()
        }
        NodeId::ComptimeBlock(id) => vec![ast.comptime_block(id).unwrap().body().into()],
        NodeId::Class(id) => {
            let class = ast.class(id).unwrap();
            class
                .attributes()
                .iter()
                .map(|&attribute| attribute.into())
                .chain(class.members().iter().map(|&member| member.into()))
                .collect()
        }
        NodeId::Field(id) => {
            let field = ast.field(id).unwrap();
            field
                .attributes()
                .iter()
                .map(|&attribute| attribute.into())
                .chain([field.ty().into()])
                .collect()
        }
        NodeId::ParamList(id) => ast.params(id).iter().map(|&param| param.into()).collect(),
        NodeId::Param(id) => vec![ast.param(id).unwrap().ty().into()],
        NodeId::TypeExpr(id) => match ast.type_expr(id).unwrap() {
            TypeExpr::Expr(expr) => vec![(*expr).into()],
            TypeExpr::Name(_) | TypeExpr::Error => Vec::new(),
        },
        NodeId::Block(id) => {
            let block = ast.block(id).unwrap();
            block
                .statements()
                .iter()
                .map(|&statement| statement.into())
                .chain(block.tail().map(NodeId::from))
                .collect()
        }
        NodeId::Stmt(id) => match ast.stmt(id).unwrap() {
            backseat_ast::Stmt::ComptimeLet {
                binding,
                initializer,
            } => vec![(*binding).into(), (*initializer).into()],
            backseat_ast::Stmt::Expr { expr } => vec![(*expr).into()],
        },
        NodeId::Expr(id) => match ast.expr(id).unwrap() {
            Expr::Call { callee, args } => std::iter::once(*callee)
                .chain(args.iter().copied())
                .map(NodeId::from)
                .collect(),
            Expr::Comptime { operand } => vec![(*operand).into()],
            Expr::Unsafe { body } => vec![(*body).into()],
            Expr::TokenSequence(tokens) => tokens
                .splices()
                .iter()
                .map(|splice| splice.expr().into())
                .collect(),
            Expr::Path { left, .. } => vec![(*left).into()],
            Expr::Class(class) => vec![(*class).into()],
            Expr::Group { inner } => vec![(*inner).into()],
            Expr::Operator { operands, .. } => operands.iter().copied().map(NodeId::from).collect(),
            Expr::IntLiteral(_) | Expr::Name(_) | Expr::Unit | Expr::Error => Vec::new(),
        },
        NodeId::Init(id) => vec![ast.init(id).unwrap().body().into()],
        NodeId::Import(_) | NodeId::Binding(_) | NodeId::Attribute(_) => Vec::new(),
    }
}

/// Every node reachable from the file root, in preorder.
fn reachable(ast: &Ast) -> Vec<NodeId> {
    let mut nodes = Vec::new();
    let mut stack = vec![NodeId::Module(file_module(ast))];
    while let Some(node) = stack.pop() {
        nodes.push(node);
        stack.extend(children(ast, node).into_iter().rev());
    }
    nodes
}

/// The source text of the provenance span of `node`.
fn text_of<'a>(sources: &'a SourceMap, ast: &Ast, node: impl Into<NodeId>) -> &'a str {
    let span = ast.provenance(node).unwrap().span().unwrap();
    sources.resolve(span).unwrap()
}

/// The source text of `span`.
fn resolve(sources: &SourceMap, span: Span) -> &str {
    sources.resolve(span).unwrap()
}

/// The only class declaration of the file root.
fn only_class(ast: &Ast) -> (ClassId, &Class) {
    let mut classes = ast.classes(file_module(ast));
    let class = classes.next().unwrap();
    assert!(classes.next().is_none());
    class
}

/// The type position of the field `field`.
fn field_type(ast: &Ast, field: MemberId) -> TypeExprId {
    let MemberId::Field(field) = field else {
        panic!("a field expected: {field}");
    };
    ast.field(field).unwrap().ty()
}

/// The expression of the type position `ty`, which must not be a name.
fn type_expression(ast: &Ast, ty: TypeExprId) -> ExprId {
    match ast.type_expr(ty).unwrap() {
        TypeExpr::Expr(expr) => *expr,
        other @ (TypeExpr::Name(_) | TypeExpr::Error) => {
            panic!("an expression type position expected: {other:?}")
        }
    }
}

/// The tail of the body of the function `function`.
fn tail(ast: &Ast, function: FunctionId) -> ExprId {
    let body = ast.function(function).unwrap().body();
    ast.block(body).unwrap().tail().unwrap()
}

/// The tail of the body of the module-level function named `name`.
fn tail_of_function(ast: &Ast, name: &str) -> ExprId {
    let (id, _) = ast
        .functions(file_module(ast))
        .find(|(_, function)| function.name().unwrap().text() == name)
        .unwrap();
    tail(ast, id)
}

/// The statement expressions of the body of the module-level function
/// named `name`.
fn statements_of_function(ast: &Ast, name: &str) -> Vec<ExprId> {
    let (_, function) = ast
        .functions(file_module(ast))
        .find(|(_, function)| function.name().unwrap().text() == name)
        .unwrap();
    let body = ast.block(function.body()).unwrap();
    body.statements()
        .iter()
        .map(|&statement| ast.stmt(statement).unwrap().expr())
        .collect()
}

// Snapshots of the dump.

#[test]
fn reflect_program_dump() {
    insta::assert_snapshot!(render(REFLECT_PROGRAM));
}

#[test]
fn class_with_all_member_kinds_paths_type_positions_anonymous_classes_and_splices() {
    insta::assert_snapshot!(render(CLASS_PROGRAM));
}

#[test]
fn erroneous_members() {
    let text = "class A {
    public z: I32;
    unsafe extern function h() ~> I32;
    42;
    f: 42;
    class B { }
    unsafe function u() ~> I32 { 1 }
    y;
    : I32;
    q: I32
}
class { a: I32; }
class C
";
    insta::assert_snapshot!(render(text));
}

#[test]
fn erroneous_type_positions_paths_anonymous_classes_and_splices() {
    let text = "class A {
    x: Box(I32;
    inner: class { comptime { 1 } };
}
function f() ~> I32 {
    g(A::, A::B::c(), 1::x(), class, `{ $() $(1 2) }`, `{ $(z }`)
}
";
    insta::assert_snapshot!(render(text));
}

// IDs, parents and provenance.

#[test]
fn every_new_node_has_an_id_a_parent_and_the_provenance_of_its_text() {
    let (sources, _, ast) = lower_text(CLASS_PROGRAM);
    let (class, node) = only_class(&ast);
    assert_eq!(ast.parent(class), Some(NodeId::Module(file_module(&ast))));
    assert_eq!(
        text_of(&sources, &ast, class),
        CLASS_PROGRAM
            .split_inclusive("\n}\n")
            .next()
            .unwrap()
            .trim_end()
    );
    assert_eq!(
        resolve(&sources, node.name().unwrap().provenance().span().unwrap()),
        "Outer"
    );
    assert!(!node.is_anonymous());

    // Every member has the class as its parent and the span of its text.
    let members = node.members();
    for &member in members {
        assert_eq!(ast.parent(member), Some(NodeId::Class(class)));
    }
    let texts: Vec<&str> = members
        .iter()
        .map(|&member| text_of(&sources, &ast, member))
        .map(|text| text.lines().next().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "x: Box(Box(I32));",
            "comptime {",
            "function get(p: P::Make()) ~> Outer(I32)::Make() {",
            "inner: class {",
            "w: I32;",
        ]
    );
    let MemberId::Field(x) = members[0] else {
        panic!("a field expected");
    };
    let field = ast.field(x).unwrap();
    assert_eq!(
        resolve(&sources, field.name().unwrap().provenance().span().unwrap()),
        "x"
    );
    assert_eq!(ast.parent(field.ty()), Some(NodeId::Field(x)));
    assert_eq!(text_of(&sources, &ast, field.ty()), "Box(Box(I32))");

    // Every reachable node has its parent's ID as its parent and a source
    // span, and every node of the AST is reachable: the root, 2 classes, 5
    // fields, 3 functions, 1 block and the other nodes.
    let nodes = reachable(&ast);
    for &node in &nodes {
        for child in children(&ast, node) {
            assert_eq!(ast.parent(child), Some(node), "{child}");
        }
        assert!(matches!(
            ast.provenance(node).unwrap(),
            Provenance::Source(_)
        ));
    }
    let count = |kind: fn(&NodeId) -> bool| nodes.iter().filter(|node| kind(node)).count();
    assert_eq!(count(|node| matches!(node, NodeId::Class(_))), 3);
    assert_eq!(count(|node| matches!(node, NodeId::Field(_))), 5);
    assert_eq!(count(|node| matches!(node, NodeId::Function(_))), 3);
    assert_eq!(count(|node| matches!(node, NodeId::ComptimeBlock(_))), 1);
    // Each class ID is used once: declared and anonymous classes share the
    // ID space. An anonymous class is allocated when its expression is
    // lowered, before the class whose field type contains it.
    let classes: Vec<String> = nodes
        .iter()
        .filter(|node| matches!(node, NodeId::Class(_)))
        .map(ToString::to_string)
        .collect();
    assert_eq!(classes, ["class1", "class0", "class2"]);
}

#[test]
fn the_file_root_lists_classes_with_the_other_declarations_in_source_order() {
    let text = "function a() ~> I32 { 1 }\nclass B { }\ncomptime { }\nclass C { }\n\
                unsafe extern function d() ~> I32;\n";
    let (sources, _, ast) = lower_text(text);
    let decls: Vec<String> = ast
        .decls(file_module(&ast))
        .map(|decl| format!("{decl} {}", text_of(&sources, &ast, decl)))
        .collect();
    assert_eq!(
        decls,
        [
            "fn0 function a() ~> I32 { 1 }",
            "class0 class B { }",
            "comptime0 comptime { }",
            "class1 class C { }",
            "extern0 unsafe extern function d() ~> I32;",
        ]
    );
    let classes: Vec<ClassId> = ast.classes(file_module(&ast)).map(|(id, _)| id).collect();
    assert_eq!(classes.len(), 2);
    let names: Vec<&str> = classes
        .iter()
        .map(|&class| ast.decl_name(class.into()).unwrap().text())
        .collect();
    assert_eq!(names, ["B", "C"]);
    // Classes are no functions, extern declarations or blocks.
    assert_eq!(ast.functions(file_module(&ast)).count(), 1);
    assert_eq!(ast.extern_functions(file_module(&ast)).count(), 1);
    assert_eq!(ast.comptime_blocks(file_module(&ast)).count(), 1);
}

#[test]
fn members_keep_their_member_order() {
    let text = "class A {
    x: I32;
    comptime { 1 }
    function f() ~> I32 { 2 }
    y: I32;
    function g() ~> I32 { 3 }
    comptime { 4 }
}
";
    let (sources, _, ast) = lower_text(text);
    let (_, class) = only_class(&ast);
    let members: Vec<String> = class
        .members()
        .iter()
        .map(|&member| {
            let kind = match member {
                MemberId::Field(_) => "field",
                MemberId::Function(_) => "function",
                MemberId::ComptimeBlock(_) => "block",
            };
            format!("{kind} {}", text_of(&sources, &ast, member))
        })
        .collect();
    assert_eq!(
        members,
        [
            "field x: I32;",
            "block comptime { 1 }",
            "function function f() ~> I32 { 2 }",
            "field y: I32;",
            "function function g() ~> I32 { 3 }",
            "block comptime { 4 }",
        ]
    );
    // Static functions and class-level blocks are not declarations of the
    // file root.
    assert_eq!(ast.decls(file_module(&ast)).count(), 1);
    assert_eq!(ast.functions(file_module(&ast)).count(), 0);
    assert_eq!(ast.comptime_blocks(file_module(&ast)).count(), 0);
    // A class-level block is named after its position like any other.
    let MemberId::ComptimeBlock(block) = class.members()[1] else {
        panic!("a block expected");
    };
    assert_eq!(
        ast.comptime_block_name(block, &LineIndex::new(text).unwrap()),
        "comptime@3:5"
    );
}

#[test]
fn erroneous_members_are_lowered_by_the_top_level_precedent() {
    let text = "class A {
    public z: I32;
    unsafe extern function h() ~> I32;
    42;
    f: 42;
    class B { }
    unsafe function u() ~> I32 { 1 }
    y;
}
function g() ~> I32 { comptime class { comptime { 2 } } }
";
    let (sources, parse, ast) = lower_text(text);
    assert!(!parse.diagnostics().is_empty());
    let (_, class) = only_class(&ast);
    // The field with an access keyword and the unsafe function are members;
    // the extern declaration, the stray `42;` and the nested class are not.
    let members: Vec<&str> = class
        .members()
        .iter()
        .map(|&member| text_of(&sources, &ast, member))
        .collect();
    assert_eq!(
        members,
        [
            "public z: I32;",
            "f: 42;",
            "unsafe function u() ~> I32 { 1 }",
            "y;"
        ]
    );
    let z = field_type(&ast, class.members()[0]);
    assert_eq!(ast.type_expr(z), Some(&TypeExpr::Name("I32".into())));
    // A field whose type is an error node, or missing, has an error type
    // position with an empty span after its last part (as a parameter's),
    // before its `;`.
    for (member, at) in [(class.members()[1], 85), (class.members()[3], 145)] {
        let ty = field_type(&ast, member);
        assert_eq!(ast.type_expr(ty), Some(&TypeExpr::Error));
        let span = ast.provenance(ty).unwrap().span().unwrap();
        assert_eq!(span.range(), TextRange::empty(TextSize::new(at)));
    }
    // The compile-time block of an anonymous class (`E0023`) is a member.
    let Some(Expr::Comptime { operand }) = ast.expr(tail_of_function(&ast, "g")) else {
        panic!("a compile-time expression expected");
    };
    let Some(Expr::Class(anonymous)) = ast.expr(*operand) else {
        panic!("an anonymous class expected");
    };
    let members = ast.class(*anonymous).unwrap().members();
    assert!(matches!(members, [MemberId::ComptimeBlock(_)]));
    assert_eq!(text_of(&sources, &ast, members[0]), "comptime { 2 }");
}

#[test]
fn a_class_without_a_name_or_body_is_lowered() {
    let (sources, _, ast) = lower_text("class { a: I32; }\nclass C\n");
    let classes: Vec<(ClassId, &Class)> = ast.classes(file_module(&ast)).collect();
    assert_eq!(classes.len(), 2);
    // A missing name: a declared class without a name, not an anonymous one.
    assert_eq!(classes[0].1.name(), None);
    assert!(!classes[0].1.is_anonymous());
    assert_eq!(classes[0].1.members().len(), 1);
    assert_eq!(ast.decl_name(classes[0].0.into()), None);
    // A missing body: a class without members.
    assert_eq!(classes[1].1.name().unwrap().text(), "C");
    assert_eq!(classes[1].1.members(), &[]);
    assert_eq!(text_of(&sources, &ast, classes[1].0), "class C");
}

// Type positions.

#[test]
fn a_type_position_with_nested_calls_is_an_expression_tree() {
    let (sources, _, ast) = lower_text("class A { x: Box(Box(I32)); }\n");
    let (_, class) = only_class(&ast);
    let ty = field_type(&ast, class.members()[0]);
    let outer = type_expression(&ast, ty);
    assert_eq!(ast.parent(outer), Some(NodeId::TypeExpr(ty)));
    let Some(Expr::Call { callee, args }) = ast.expr(outer) else {
        panic!("a call expected");
    };
    assert_eq!(ast.expr(*callee), Some(&Expr::Name("Box".into())));
    let [inner] = args.as_slice() else {
        panic!("one argument expected");
    };
    // The argument is an ordinary expression, not a type position.
    assert_eq!(text_of(&sources, &ast, *inner), "Box(I32)");
    assert_eq!(ast.parent(*inner), Some(NodeId::Expr(outer)));
    let Some(Expr::Call { callee, args }) = ast.expr(*inner) else {
        panic!("a call expected");
    };
    assert_eq!(ast.expr(*callee), Some(&Expr::Name("Box".into())));
    assert_eq!(
        ast.expr(args.as_slice()[0]),
        Some(&Expr::Name("I32".into()))
    );
}

#[test]
fn parameter_and_return_types_are_full_type_positions() {
    let text = "function f(a: I32, b: Box(I32), c: class { }) ~> P::Make() { 1 }\n";
    let (sources, _, ast) = lower_text(text);
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let types: Vec<TypeExprId> = ast
        .params(function.params())
        .iter()
        .map(|&param| ast.param(param).unwrap().ty())
        .chain([function.return_type()])
        .collect();
    let texts: Vec<&str> = types
        .iter()
        .map(|&ty| text_of(&sources, &ast, ty))
        .collect();
    assert_eq!(texts, ["I32", "Box(I32)", "class { }", "P::Make()"]);
    assert_eq!(ast.type_expr(types[0]), Some(&TypeExpr::Name("I32".into())));
    assert!(matches!(
        ast.expr(type_expression(&ast, types[1])),
        Some(Expr::Call { .. })
    ));
    assert!(matches!(
        ast.expr(type_expression(&ast, types[2])),
        Some(Expr::Class(_))
    ));
    let Some(Expr::Call { callee, .. }) = ast.expr(type_expression(&ast, types[3])) else {
        panic!("a call expected");
    };
    let Some(Expr::Path { left, name }) = ast.expr(*callee) else {
        panic!("a path expected");
    };
    assert_eq!(ast.type_expr(*left), Some(&TypeExpr::Name("P".into())));
    assert_eq!(name.as_ref().unwrap().text(), "Make");
}

#[test]
fn each_left_side_of_a_chain_is_a_nested_type_position() {
    let text = "function f() ~> I32 { Outer(I32)::Make()::get() }\n";
    let (sources, _, ast) = lower_text(text);
    let outer_call = tail_of_function(&ast, "f");
    let Some(Expr::Call { callee, args }) = ast.expr(outer_call) else {
        panic!("a call expected");
    };
    assert!(args.is_empty());
    let Some(Expr::Path { left: outer, name }) = ast.expr(*callee) else {
        panic!("a path expected");
    };
    assert_eq!(name.as_ref().unwrap().text(), "get");
    assert_eq!(
        resolve(
            &sources,
            name.as_ref().unwrap().provenance().span().unwrap()
        ),
        "get"
    );
    // The outermost left side, the evaluation site of later tasks.
    assert_eq!(text_of(&sources, &ast, *outer), "Outer(I32)::Make()");
    assert_eq!(ast.parent(*outer), Some(NodeId::Expr(*callee)));
    let Some(Expr::Call { callee, .. }) = ast.expr(type_expression(&ast, *outer)) else {
        panic!("a call expected");
    };
    let Some(Expr::Path { left: inner, name }) = ast.expr(*callee) else {
        panic!("a path expected");
    };
    assert_eq!(name.as_ref().unwrap().text(), "Make");
    // The inner left side is a type position of its own, nested in the
    // outer one.
    assert_eq!(text_of(&sources, &ast, *inner), "Outer(I32)");
    let inner_call = type_expression(&ast, *inner);
    let Some(Expr::Call { callee, args }) = ast.expr(inner_call) else {
        panic!("a call expected");
    };
    assert_eq!(ast.expr(*callee), Some(&Expr::Name("Outer".into())));
    assert_eq!(
        ast.expr(args.as_slice()[0]),
        Some(&Expr::Name("I32".into()))
    );
    // Walking up from the inner type position reaches the outer one.
    let mut ancestors = Vec::new();
    let mut node = NodeId::TypeExpr(*inner);
    while let Some(parent) = ast.parent(node) {
        if let NodeId::TypeExpr(ty) = parent {
            ancestors.push(ty);
        }
        node = parent;
    }
    assert_eq!(ancestors, [*outer]);
}

#[test]
fn a_path_of_a_path_and_erroneous_paths_are_lowered() {
    let text = "function f() ~> I32 { g(A::B::c(), A::, 1::x()) }\n";
    let (sources, _, ast) = lower_text(text);
    let Some(Expr::Call { args, .. }) = ast.expr(tail_of_function(&ast, "f")) else {
        panic!("a call expected");
    };
    // `A::B::c()`: the left side of `::c` is the path `A::B`, a type
    // position whose expression is a path.
    let Some(Expr::Call { callee, .. }) = ast.expr(args.as_slice()[0]) else {
        panic!("a call expected");
    };
    let Some(Expr::Path { left, .. }) = ast.expr(*callee) else {
        panic!("a path expected");
    };
    assert_eq!(text_of(&sources, &ast, *left), "A::B");
    assert!(matches!(
        ast.expr(type_expression(&ast, *left)),
        Some(Expr::Path { .. })
    ));
    // `A::` has no name; `1::x()` is not a path (the parser reports it), so
    // the argument is an error.
    let Some(Expr::Path { name, .. }) = ast.expr(args.as_slice()[1]) else {
        panic!("a path expected");
    };
    assert_eq!(name, &None);
    assert_eq!(ast.expr(args.as_slice()[2]), Some(&Expr::Error));
    assert!(args.is_malformed());
}

// Anonymous classes.

#[test]
fn an_anonymous_class_in_a_field_type_is_a_class_without_a_name() {
    let text =
        "class Outer {\n    inner: class {\n        x: I32;\n    };\n    other: class { };\n}\n";
    let (sources, _, ast) = lower_text(text);
    let (outer, class) = only_class(&ast);
    let mut anonymous = Vec::new();
    for &member in class.members() {
        let ty = field_type(&ast, member);
        let expr = type_expression(&ast, ty);
        let Some(Expr::Class(id)) = ast.expr(expr) else {
            panic!("an anonymous class expected");
        };
        assert_eq!(ast.parent(*id), Some(NodeId::Expr(expr)));
        assert_eq!(ast.parent(expr), Some(NodeId::TypeExpr(ty)));
        assert_eq!(ast.parent(ty), Some(member.into()));
        assert_eq!(text_of(&sources, &ast, *id), text_of(&sources, &ast, ty));
        anonymous.push(*id);
    }
    // Each occurrence is a class node of its own, in the ID space of the
    // declared classes.
    assert_eq!(anonymous.len(), 2);
    assert_ne!(anonymous[0], anonymous[1]);
    assert!(!anonymous.contains(&outer));
    let first = ast.class(anonymous[0]).unwrap();
    assert!(first.is_anonymous());
    assert_eq!(first.name(), None);
    assert_eq!(first.members().len(), 1);
    assert_eq!(text_of(&sources, &ast, first.members()[0]), "x: I32;");
    assert_eq!(ast.class(anonymous[1]).unwrap().members(), &[]);
    // Anonymous classes are not declarations of the file root.
    assert_eq!(ast.classes(file_module(&ast)).count(), 1);
}

#[test]
fn an_anonymous_class_in_a_body_is_an_expression() {
    let text = "function f() ~> I32 { comptime class { function g() ~> I32 { 1 } } }\n";
    let (sources, _, ast) = lower_text(text);
    let Some(Expr::Comptime { operand }) = ast.expr(tail_of_function(&ast, "f")) else {
        panic!("a compile-time expression expected");
    };
    let Some(Expr::Class(class)) = ast.expr(*operand) else {
        panic!("an anonymous class expected");
    };
    let members = ast.class(*class).unwrap().members();
    let [MemberId::Function(g)] = members else {
        panic!("one static function expected");
    };
    assert_eq!(ast.parent(*g), Some(NodeId::Class(*class)));
    assert_eq!(text_of(&sources, &ast, tail(&ast, *g)), "1");
    // `class` without a body is an error.
    let (_, _, ast) = lower_text("function f() ~> I32 { class }\n");
    assert_eq!(ast.expr(tail_of_function(&ast, "f")), Some(&Expr::Error));
}

// Splices.

#[test]
fn a_literal_has_its_own_splices_but_not_those_of_nested_literals() {
    let text = "function f() ~> I32 {\n    `{ a $(x) `{ $(y) }` $(g(1)) }`;\n    `{ $(`{ $(z) }`) }`;\n    0\n}\n";
    let (sources, _, ast) = lower_text(text);
    let statements = statements_of_function(&ast, "f");

    // The first literal keeps every token, those of its splices and of the
    // nested literal included, and has two splices: `$(x)` and `$(g(1))`.
    let Some(Expr::TokenSequence(tokens)) = ast.expr(statements[0]) else {
        panic!("a literal expected");
    };
    let all: String = tokens
        .tokens()
        .iter()
        .map(backseat_ast::Token::text)
        .collect();
    assert_eq!(all, " a $(x) `{ $(y) }` $(g(1)) ");
    let splices: Vec<(&str, &str)> = tokens
        .splices()
        .iter()
        .map(|splice| {
            (
                resolve(&sources, splice.provenance().span().unwrap()),
                text_of(&sources, &ast, splice.expr()),
            )
        })
        .collect();
    assert_eq!(splices, [("$(x)", "x"), ("$(g(1))", "g(1)")]);
    for splice in tokens.splices() {
        assert_eq!(ast.parent(splice.expr()), Some(NodeId::Expr(statements[0])));
    }
    // `y`, the splice of the nested literal, has no node.
    assert!(
        !reachable(&ast).iter().any(|&node| {
            matches!(node, NodeId::Expr(_)) && text_of(&sources, &ast, node) == "y"
        })
    );

    // A literal inside a splice is a node with splices of its own.
    let Some(Expr::TokenSequence(tokens)) = ast.expr(statements[1]) else {
        panic!("a literal expected");
    };
    let [splice] = tokens.splices() else {
        panic!("one splice expected");
    };
    assert_eq!(
        resolve(&sources, splice.provenance().span().unwrap()),
        "$(`{ $(z) }`)"
    );
    let Some(Expr::TokenSequence(inner)) = ast.expr(splice.expr()) else {
        panic!("a literal expected");
    };
    let [inner] = inner.splices() else {
        panic!("one splice expected");
    };
    assert_eq!(text_of(&sources, &ast, inner.expr()), "z");
    assert_eq!(ast.parent(inner.expr()), Some(NodeId::Expr(splice.expr())));
}

#[test]
fn erroneous_splices_have_error_expressions() {
    let text = "function f() ~> I32 { g(`{ $() $(1 2) }`, `{ $(z }`, `{ $(1) ) }`) }\n";
    let (sources, parse, ast) = lower_text(text);
    assert!(!parse.diagnostics().is_empty());
    let Some(Expr::Call { args, .. }) = ast.expr(tail_of_function(&ast, "f")) else {
        panic!("a call expected");
    };
    let splices = |literal: ExprId| -> Vec<(String, String, Expr)> {
        let Some(Expr::TokenSequence(tokens)) = ast.expr(literal) else {
            panic!("a literal expected");
        };
        tokens
            .splices()
            .iter()
            .map(|splice| {
                let span = ast.provenance(splice.expr()).unwrap().span().unwrap();
                (
                    resolve(&sources, splice.provenance().span().unwrap()).to_owned(),
                    format!("{:?}", span.range()),
                    ast.expr(splice.expr()).unwrap().clone(),
                )
            })
            .collect()
    };
    // An empty splice is an error after `$(`; a splice that is not exactly
    // one expression is an error over its contents.
    assert_eq!(
        splices(args.as_slice()[0]),
        [
            ("$()".to_owned(), "29..29".to_owned(), Expr::Error),
            ("$(1 2)".to_owned(), "33..36".to_owned(), Expr::Error),
        ]
    );
    // An unclosed splice is incomplete.
    assert_eq!(
        splices(args.as_slice()[1]),
        [("$(z".to_owned(), "47..48".to_owned(), Expr::Error)]
    );
    // A `)` after the splice is a token of the literal.
    let [(splice, _, expr)] = splices(args.as_slice()[2]).try_into().unwrap();
    assert_eq!(splice, "$(1)");
    assert!(matches!(expr, Expr::IntLiteral(_)));
}

// Injected members and classes.

/// The tokens of the literal in the first statement of the first
/// compile-time block of `ast`, as `(kind, text)` pairs, and the start of
/// the first token.
fn literal_tokens(ast: &Ast) -> (TextSize, Vec<(backseat_syntax::SyntaxKind, String)>) {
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

/// The span of the `inject` call of the tests, in a file of its own.
fn call_span(sources: &mut SourceMap) -> Span {
    let file: FileId = sources.add("call.bs", "x").unwrap();
    Span::new(file, TextRange::default())
}

#[test]
fn injected_members_are_lowered_detached_with_injected_provenance() {
    let text = "comptime {
    inject(`{ x: Box(I32); function seen() ~> I32 { 1 } comptime { 2 } y: class { }; }`);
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
    assert!(members.diagnostics().is_empty());
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let call = call_span(&mut sources);
    let before = ast.clone();

    let lowered = lower_members(
        &members,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    // Fields and static functions in member order; the compile-time block
    // is not lowered, since injecting one is an error the caller reports.
    assert!(matches!(
        lowered.as_slice(),
        [
            MemberId::Field(_),
            MemberId::Function(_),
            MemberId::Field(_)
        ]
    ));
    let texts: Vec<&str> = lowered
        .iter()
        .map(|&member| text_of(&sources, &ast, member))
        .collect();
    assert_eq!(
        texts,
        [
            "x: Box(I32);",
            "function seen() ~> I32 { 1 }",
            "y: class { };"
        ]
    );
    // Detached, and the file root is unchanged.
    assert_eq!(
        ast.decls(file_module(&ast)).collect::<Vec<_>>(),
        before.decls(file_module(&before)).collect::<Vec<_>>()
    );
    for &member in &lowered {
        assert_eq!(ast.parent(member), None);
        // Every node of the member has injected provenance with the span of
        // its tokens in the literal.
        let mut stack = vec![NodeId::from(member)];
        while let Some(node) = stack.pop() {
            let provenance = ast.provenance(node).unwrap();
            assert_eq!(
                provenance.injection(),
                Some((backseat_ast::Origin::Block(block), call)),
                "{node}"
            );
            assert_eq!(provenance.span().unwrap().file(), file);
            stack.extend(children(&ast, node));
        }
    }
    let MemberId::Field(x) = lowered[0] else {
        panic!("a field expected");
    };
    let name = ast.field(x).unwrap().name().unwrap();
    assert_eq!(
        name.provenance().injection(),
        Some((backseat_ast::Origin::Block(block), call))
    );
    assert_eq!(resolve(&sources, name.provenance().span().unwrap()), "x");
    assert_eq!(
        text_of(&sources, &ast, ast.field(x).unwrap().ty()),
        "Box(I32)"
    );

    // A parse that is not one of members has none.
    let tokens = parse_tokens(
        file,
        start,
        [(backseat_syntax::SyntaxKind::Whitespace, " ")],
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert_eq!(
        lower_members(
            &tokens,
            &mut ast,
            backseat_ast::Origin::Block(block),
            call,
            &[]
        )
        .unwrap(),
        &[]
    );
}

#[test]
fn an_injected_class_declaration_is_lowered_detached_with_its_members() {
    let text = "comptime {
    inject(`{ class Early { a: I32; function b() ~> I32 { 1 } } function c() ~> I32 { 2 } }`);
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

    let decls = lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    let [DeclId::Class(class), DeclId::Function(_)] = decls.as_slice() else {
        panic!("a class and a function expected: {decls:?}");
    };
    assert_eq!(ast.parent(*class), None);
    assert_eq!(ast.classes(file_module(&ast)).count(), 0);
    let node = ast.class(*class).unwrap();
    assert_eq!(node.name().unwrap().text(), "Early");
    assert_eq!(
        node.name().unwrap().provenance().injection(),
        Some((backseat_ast::Origin::Block(block), call))
    );
    assert_eq!(node.members().len(), 2);
    for &member in node.members() {
        assert_eq!(ast.parent(member), Some(NodeId::Class(*class)));
        assert_eq!(
            ast.provenance(member).unwrap().injection(),
            Some((backseat_ast::Origin::Block(block), call))
        );
    }
    assert_eq!(
        text_of(&sources, &ast, *class),
        "class Early { a: I32; function b() ~> I32 { 1 } }"
    );

    // Attached, the dump notes the injection on the class line only.
    ast.begin(first_module(&ast)).unwrap();
    ast.insert_decl((*class).into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    ast.commit().unwrap();
    let dump = ast.dump(&LineIndex::new(text).unwrap());
    let injected_lines: Vec<&str> = dump
        .lines()
        .filter(|line| line.contains("injected by"))
        .collect();
    assert_eq!(
        injected_lines,
        ["  class: class0 \"Early\" @ 25..74 injected by comptime@1:1 at 1:1"]
    );
}

#[test]
fn the_dump_notes_injected_members_of_a_written_class() {
    // The form of the example of decision 0020, §13: a member injected into
    // a written class shows its origin. Attaching injected members is #336's;
    // here, a class adopts them when it is allocated.
    let text = "comptime {\n    inject(`{ function seen() ~> I32 { 1 } }`);\n}\n";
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
    let call = Span::new(file, TextRange::new(TextSize::new(15), TextSize::new(60)));
    let lowered = lower_members(
        &members,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    let source = Provenance::Source(Span::new(file, TextRange::default()));
    let class = ast
        .add_class(
            file_module(&ast),
            Class::declared(Some(Ident::new("Point", source.clone())), lowered),
            source,
        )
        .unwrap();
    assert_eq!(ast.classes(file_module(&ast)).count(), 1);
    let dump = ast.dump(&LineIndex::new(text).unwrap());
    assert!(
        dump.contains(&format!(
            "  class: {class} \"Point\" @ 0..0\n    function: fn0 @ 25..53 injected by comptime@1:1 at 2:5\n      name: \"seen\" @ 34..38\n"
        )),
        "{dump}"
    );
    assert_eq!(dump.matches("injected by").count(), 1, "{dump}");
}

#[test]
fn members_injected_by_a_hook_name_the_hook_unit() {
    // Decision 0026, §9, §10: the origin of a hook-injected member is the hook run, named
    // `Point::hook@L:C` after its class and the position of its registration.
    let text = "init {\n    on_class_complete(h);\n}\nclass Point { }\n\
                comptime {\n    inject(`{ function seen() ~> I32 { 1 } }`);\n}\n";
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
    let (_, node) = ast.inits(file_module(&ast)).next().unwrap();
    let body = ast.block(node.body()).unwrap();
    let Some(backseat_ast::Stmt::Expr { expr: registration }) = ast.stmt(body.statements()[0])
    else {
        panic!("a registration statement expected");
    };
    let registration = *registration;
    let (point, _) = ast.classes(file_module(&ast)).next().unwrap();
    let call = Span::new(file, TextRange::new(TextSize::new(66), TextSize::new(110)));
    let origin = backseat_ast::Origin::Hook {
        registration,
        class: point,
    };
    let lowered = lower_members(&members, &mut ast, origin, call, &[]).unwrap();
    let lines = LineIndex::new(text).unwrap();
    assert_eq!(
        ast.hook_unit_name(registration, point, Some(&lines)),
        "Point::hook@2:5"
    );
    assert_eq!(
        ast.hook_unit_name(registration, point, None),
        "Point::hook@?:?"
    );
    assert_eq!(
        ast.injection_origin(lowered[0], &lines).as_deref(),
        Some("Point::hook@2:5 at 6:5")
    );
    assert_eq!(ast.provenance(lowered[0]).unwrap().injecting_block(), None);
    // The dump notes the hook unit on a class that adopts the member.
    let source = Provenance::Source(Span::new(file, TextRange::default()));
    ast.add_class(
        file_module(&ast),
        Class::declared(Some(Ident::new("Holder", source.clone())), lowered),
        source,
    )
    .unwrap();
    let dump = ast.dump(&lines);
    assert!(
        dump.contains("injected by Point::hook@2:5 at 6:5"),
        "{dump}"
    );
}

#[test]
fn members_injected_by_an_attribute_name_the_attribute_unit() {
    // Decision 0036, §11, §12: the origin of an attribute-injected member is the attribute run,
    // named `Point::attribute@L:C` after its class and the position of the attribute's path.
    let text = "[[add_size]]\nclass Point { }\n\
                comptime {\n    inject(`{ function seen() ~> I32 { 1 } }`);\n}\n";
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
    let (point, class) = ast.classes(file_module(&ast)).next().unwrap();
    let attribute = class.attributes()[0];
    let call = Span::new(file, TextRange::new(TextSize::new(44), TextSize::new(88)));
    let origin = backseat_ast::Origin::Attribute {
        attribute,
        class: point,
    };
    let lowered = lower_members(&members, &mut ast, origin, call, &[]).unwrap();
    let lines = LineIndex::new(text).unwrap();
    assert_eq!(
        ast.attribute_unit_name(attribute, point, Some(&lines)),
        "Point::attribute@1:3"
    );
    assert_eq!(
        ast.attribute_unit_name(attribute, point, None),
        "Point::attribute@?:?"
    );
    assert_eq!(
        ast.injection_origin(lowered[0], &lines).as_deref(),
        Some("Point::attribute@1:3 at 4:5")
    );
    assert_eq!(
        ast.injection_note_in(lowered[0], |_| Some(&lines), |_| None)
            .as_deref(),
        Some("injected by Point::attribute@1:3 at 4:5")
    );
    assert_eq!(ast.provenance(lowered[0]).unwrap().injecting_block(), None);
}

// Building methods and edits.

#[test]
fn class_building_methods_check_their_children() {
    let (_, _, mut ast) = lower_text("class A { x: I32; }\nfunction f() ~> I32 { 1 }\n");
    let source = ast.provenance(file_module(&ast)).unwrap().clone();
    let (class, node) = only_class(&ast);
    let x = node.members()[0];
    let (f, _) = ast.functions(file_module(&ast)).next().unwrap();

    // A member that already has a parent cannot be adopted again.
    assert_eq!(
        ast.alloc_class(Class::anonymous(vec![x]), source.clone()),
        Err(AstError::Attached { node: x.into() })
    );
    assert_eq!(
        ast.alloc_class(Class::anonymous(vec![f.into()]), source.clone()),
        Err(AstError::Attached { node: f.into() })
    );
    let ty = field_type(&ast, x);
    assert_eq!(
        ast.alloc_field(Field::new(None, ty), source.clone()),
        Err(AstError::Attached { node: ty.into() })
    );
    // A detached field and a class adopting it.
    let ty = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.clone())
        .unwrap();
    let field = ast
        .alloc_field(Field::new(None, ty), source.clone())
        .unwrap();
    assert_eq!(ast.parent(ty), Some(NodeId::Field(field)));
    assert_eq!(ast.parent(field), None);
    let anonymous = ast.alloc_class(
        Class::anonymous(vec![field.into(), field.into()]),
        source.clone(),
    );
    assert_eq!(anonymous, Err(AstError::Attached { node: field.into() }));
    let anonymous = ast
        .alloc_class(Class::anonymous(vec![field.into()]), source.clone())
        .unwrap();
    assert_eq!(ast.parent(field), Some(NodeId::Class(anonymous)));
    let expr = ast
        .alloc_expr(Expr::Class(anonymous), source.clone())
        .unwrap();
    assert_eq!(ast.parent(anonymous), Some(NodeId::Expr(expr)));
    let ty = ast
        .alloc_type_expr(TypeExpr::Expr(expr), source.clone())
        .unwrap();
    assert_eq!(ast.parent(expr), Some(NodeId::TypeExpr(ty)));
    let path = ast
        .alloc_expr(
            Expr::Path {
                left: ty,
                name: None,
            },
            source.clone(),
        )
        .unwrap();
    assert_eq!(ast.parent(ty), Some(NodeId::Expr(path)));

    // Inside a transaction, the building method is refused, and an
    // allocation cannot adopt an older node.
    let older_type = ast
        .alloc_type_expr(TypeExpr::Error, source.clone())
        .unwrap();
    let older_field_type = ast
        .alloc_type_expr(TypeExpr::Error, source.clone())
        .unwrap();
    let older_field = ast
        .alloc_field(Field::new(None, older_field_type), source.clone())
        .unwrap();
    ast.begin(first_module(&ast)).unwrap();
    assert_eq!(
        ast.add_class(
            file_module(&ast),
            Class::declared(None, Vec::new()),
            source.clone()
        ),
        Err(AstError::TransactionActive)
    );
    assert_eq!(
        ast.alloc_field(Field::new(None, older_type), source.clone()),
        Err(AstError::AdoptsOlderNode {
            node: older_type.into()
        })
    );
    assert_eq!(
        ast.alloc_class(Class::anonymous(vec![older_field.into()]), source),
        Err(AstError::AdoptsOlderNode {
            node: older_field.into()
        })
    );

    // Classes are declarations that the edits move, remove and roll back.
    ast.move_decl(class.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    assert_eq!(
        ast.decls(file_module(&ast)).collect::<Vec<_>>(),
        [DeclId::Function(f), DeclId::Class(class)]
    );
    ast.remove_decl(class.into()).unwrap();
    assert_eq!(ast.parent(class), None);
    assert_eq!(ast.classes(file_module(&ast)).count(), 0);
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, &[]);
    assert_eq!(
        ast.decls(file_module(&ast)).collect::<Vec<_>>(),
        [DeclId::Class(class), DeclId::Function(f)]
    );
}

#[test]
fn the_expressions_of_type_positions_and_splices_are_mandatory_slots() {
    let text = "class A { x: Box(I32); }\nfunction f() ~> I32 { `{ $(1) }` }\n";
    let (_, _, mut ast) = lower_text(text);
    let (_, class) = only_class(&ast);
    let ty = field_type(&ast, class.members()[0]);
    let call = type_expression(&ast, ty);
    let literal = tail_of_function(&ast, "f");
    let Some(Expr::TokenSequence(tokens)) = ast.expr(literal) else {
        panic!("a literal expected");
    };
    let spliced = tokens.splices()[0].expr();
    let source = ast.provenance(file_module(&ast)).unwrap().clone();
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let return_type = function.return_type();
    let body = function.body();

    ast.begin(first_module(&ast)).unwrap();
    let before = ast.clone();
    let first = ast
        .alloc_expr(Expr::Name("I32".into()), source.clone())
        .unwrap();
    let second = ast.alloc_expr(Expr::Unit, source).unwrap();

    // A move can neither target nor leave the slots.
    let type_slot = ExprSlot::TypeExpr(ty);
    let splice_slot = ExprSlot::Splice { literal, index: 0 };
    for slot in [type_slot, splice_slot] {
        assert!(slot.is_mandatory());
        assert_eq!(
            ast.move_expr(first, slot),
            Err(AstError::SlotOccupied { slot })
        );
    }
    assert_eq!(
        ast.move_expr(call, ExprSlot::Tail(body)),
        Err(AstError::SlotRequired { slot: type_slot })
    );
    assert_eq!(
        ast.move_expr(spliced, ExprSlot::Argument { call, index: 0 }),
        Err(AstError::SlotRequired { slot: splice_slot })
    );
    // Slots that do not exist.
    for slot in [
        ExprSlot::TypeExpr(return_type),
        ExprSlot::Splice { literal, index: 1 },
        ExprSlot::Splice {
            literal: call,
            index: 0,
        },
    ] {
        assert_eq!(ast.move_expr(first, slot), Err(AstError::NoSlot { slot }));
    }
    // The slots name their node.
    assert_eq!(type_slot.node(), NodeId::TypeExpr(ty));
    assert_eq!(splice_slot.node(), NodeId::Expr(literal));
    assert_eq!(type_slot.to_string(), format!("the expression of {ty}"));
    assert_eq!(splice_slot.to_string(), format!("splice 0 of {literal}"));

    // Replacement puts a new expression in each slot and detaches the old.
    ast.replace_expr(call, first).unwrap();
    assert_eq!(ast.type_expr(ty), Some(&TypeExpr::Expr(first)));
    assert_eq!(ast.parent(first), Some(NodeId::TypeExpr(ty)));
    assert_eq!(ast.parent(call), None);
    ast.replace_expr(spliced, second).unwrap();
    let Some(Expr::TokenSequence(tokens)) = ast.expr(literal) else {
        panic!("a literal expected");
    };
    assert_eq!(tokens.splices()[0].expr(), second);
    assert_eq!(ast.parent(second), Some(NodeId::Expr(literal)));
    // The old expressions can be put back, and the rollback restores the
    // store.
    ast.replace_expr(first, call).unwrap();
    assert_eq!(ast.type_expr(ty), Some(&TypeExpr::Expr(call)));
    ast.roll_back().unwrap();
    let mut expected = before;
    expected.roll_back().unwrap();
    assert_eq!(ast.type_expr(ty), Some(&TypeExpr::Expr(call)));
    assert_eq!(ast.parent(spliced), Some(NodeId::Expr(literal)));
    assert_eq!(
        ast.dump(&LineIndex::new(text).unwrap()),
        expected.dump(&LineIndex::new(text).unwrap())
    );
}

// Deep nesting.

#[test]
fn deeply_nested_anonymous_classes_and_splices_lower() {
    // Nested up to the parser's limit and beyond it; the parser reports the
    // excess, and lowering finishes in a test thread's stack either way.
    for depth in [40, 300] {
        let in_bodies = format!(
            "function f() ~> I32 {{ comptime {}1{} }}\n",
            "class { function g() ~> I32 { ".repeat(depth),
            " } }".repeat(depth)
        );
        let in_fields = format!(
            "class A {{ x: {}I32;{} }}\n",
            "class { x: ".repeat(depth),
            " };".repeat(depth)
        );
        let in_splices = format!(
            "function f() ~> I32 {{ {}1{} }}\n",
            "`{ $( ".repeat(depth),
            " ) }`".repeat(depth)
        );
        for text in [in_bodies, in_fields, in_splices] {
            let (_, parse, ast) = lower_text(&text);
            assert_eq!(parse.diagnostics().is_empty(), depth == 40, "{depth}");
            assert_ne!(ast.dump(&LineIndex::new(&text).unwrap()), "");
        }
    }
}

// Display of the new IDs in errors.

#[test]
fn errors_name_classes_and_fields() {
    let mut ast = single_file(Provenance::Source(Span::new(
        SourceMap::new().add("a.bs", "").unwrap(),
        TextRange::default(),
    )));
    let source = ast.provenance(file_module(&ast)).unwrap().clone();
    let ty = ast
        .alloc_type_expr(TypeExpr::Error, source.clone())
        .unwrap();
    let field = ast
        .alloc_field(Field::new(None, ty), source.clone())
        .unwrap();
    let class = ast
        .alloc_class(Class::anonymous(vec![field.into()]), source)
        .unwrap();
    assert_eq!(
        AstError::Attached { node: class.into() }.to_string(),
        "class0 already has a parent"
    );
    assert_eq!(
        AstError::Detached { node: field.into() }.to_string(),
        "field0 is detached"
    );
    assert_eq!(
        AstError::TooManyNodes {
            kind: backseat_ast::NodeKind::Class
        }
        .to_string(),
        format!("an AST cannot have more than {} classes", u32::MAX)
    );
}

/// The one module of the AST of a single file.
fn file_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}

/// An AST with one module, with the empty path, whose root has
/// `provenance`: the store of a single file without declarations.
fn single_file(provenance: Provenance) -> Ast {
    let mut ast = Ast::new();
    ast.add_module(backseat_base::ModulePath::empty(), provenance)
        .unwrap();
    ast
}

/// The first module of `ast` in module-path order, whose transaction a
/// test begins.
fn first_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}
