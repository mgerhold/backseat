//! Tests of the transactions of the AST store (decision 0014, §2): begin,
//! commit and rollback; the transaction requirement of every edit; the
//! declarations returned by a rollback; and generated sequences of edits
//! whose rollback restores the store exactly. All kinds of declarations,
//! functions, extern declarations, classes and compile-time blocks,
//! parameters, unsafe blocks, expression statements, class members, type
//! positions, paths, anonymous classes and splices take part.
#![cfg(test)]

mod common;

use backseat_ast::{
    ArgumentList, Ast, AstError, Binding, Block, BlockId, Class, ComptimeBlock, ComptimeBlockId,
    DeclId, DeclPosition, Expr, ExprId, ExprSlot, ExternFunction, ExternFunctionId, Field,
    Function, FunctionId, Ident, IntValue, MemberId, NodeId, Param, ParamList, RolledBack, Stmt,
    StmtId, TypeExpr, TypeExprId, lower,
};
use backseat_base::{LineIndex, SourceMap};
use common::{alloc_function, call, file_module, int, provenance, roots, single_file, tail};

/// A file with calls with arguments, a compile-time block with expression
/// statements, the unit literal and a token-sequence literal, a
/// `comptime let`, a compile-time expression, a body without a tail, an
/// extern declaration, parameters, an unsafe block, and a class with a
/// field whose type is a call, a compile-time block, a static function with
/// a path in its parameter type and in its body, a splice and a field with
/// an anonymous class.
const PROGRAM: &str = "function a() ~> I32 { f(1, g(2, 3)) }\n\
comptime { h(unit); `{ y }`; k() }\n\
function b() ~> I32 { comptime let x = g(4); comptime h(x, 5) }\n\
function c() ~> I32 { }\n\
function d() ~> I32 { k() }\n\
unsafe extern function e(p: I32) ~> I32;\n\
function u(p: I32, q: Unit) ~> I32 { unsafe { e(p); m(q) } }\n\
class P { x: Box(I32); comptime { s(1); } function v(r: Q::Make()) ~> I32 { P::v(`{ $(w(2)) }`) } \
inner: class { z: I32; }; }\n";

/// Parses and lowers [`PROGRAM`], without a transaction.
fn program() -> Ast {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", PROGRAM).unwrap();
    let parse = backseat_syntax::parse(file, PROGRAM).unwrap();
    lower(&parse).unwrap()
}

/// The dump of `ast`, a store whose nodes come from [`PROGRAM`].
fn dump(ast: &Ast) -> String {
    ast.dump(&LineIndex::new(PROGRAM).unwrap())
}

/// The declarations of the file root, in order.
fn decls(ast: &Ast) -> Vec<DeclId> {
    ast.decls(file_module(ast)).collect()
}

/// The compile-time blocks of the file root, in order.
fn blocks(ast: &Ast) -> Vec<ComptimeBlockId> {
    ast.comptime_blocks(file_module(ast))
        .map(|(id, _)| id)
        .collect()
}

/// Allocates a detached extern declaration
/// `unsafe extern function name(p: I32) ~> I32;`.
fn alloc_extern(ast: &mut Ast, name: &str, value: u32) -> ExternFunctionId {
    let ty = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(value))
        .unwrap();
    let param = ast
        .alloc_param(
            Param::new(Some(Ident::new("p", provenance(value))), ty),
            provenance(value),
        )
        .unwrap();
    let params = ast
        .alloc_param_list(ParamList::with_params(vec![param]), provenance(value))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(value))
        .unwrap();
    let name = Ident::new(name, provenance(value));
    let unsafe_span = provenance(value).span();
    ast.alloc_extern_function(
        ExternFunction::new(Some(name), params, return_type, unsafe_span),
        provenance(value),
    )
    .unwrap()
}

/// Allocates a detached compile-time block `comptime { name(value); }`.
fn alloc_block(ast: &mut Ast, name: &str, value: u32) -> ComptimeBlockId {
    let argument = int(ast, value);
    let call = call(ast, name, vec![argument]);
    let statement = ast
        .alloc_stmt(Stmt::Expr { expr: call }, provenance(value))
        .unwrap();
    let body = ast
        .alloc_block(
            Block::with_statements(vec![statement], None),
            provenance(value),
        )
        .unwrap();
    ast.alloc_comptime_block(ComptimeBlock::new(body), provenance(value))
        .unwrap()
}

// Begin, commit and the transaction requirement.

#[test]
fn lowering_builds_an_ast_without_a_transaction() {
    let ast = program();
    assert!(!ast.in_transaction());
    assert!(!single_file(provenance(0)).in_transaction());
}

#[test]
fn begin_starts_and_commit_ends_a_transaction() {
    let mut ast = program();
    ast.begin(file_module(&ast)).unwrap();
    assert!(ast.in_transaction());
    ast.commit().unwrap();
    assert!(!ast.in_transaction());
    ast.begin(file_module(&ast)).unwrap();
    assert!(ast.in_transaction());
}

#[test]
fn a_second_begin_is_rejected_and_changes_nothing() {
    let mut ast = program();
    ast.begin(file_module(&ast)).unwrap();
    let a = roots(&ast)[0];
    ast.rename_function(a, None).unwrap();
    let before = ast.clone();

    assert_eq!(
        ast.begin(file_module(&ast)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before);

    // The first transaction is still active and rolls back as a whole.
    ast.roll_back().unwrap();
    assert_eq!(ast, program());
}

#[test]
fn commit_and_rollback_without_a_transaction_are_rejected() {
    let mut ast = program();
    assert_eq!(ast.commit(), Err(AstError::NoTransaction));
    assert_eq!(ast.roll_back(), Err(AstError::NoTransaction));
    ast.begin(file_module(&ast)).unwrap();
    ast.commit().unwrap();
    assert_eq!(ast.commit(), Err(AstError::NoTransaction));
    assert_eq!(ast, program());
}

#[test]
fn every_edit_is_rejected_without_a_transaction() {
    let mut ast = program();
    let [a, b, ..] = roots(&ast)[..] else {
        panic!()
    };
    let block = blocks(&ast)[0];
    let detached = alloc_function(&mut ast, "new", 7);
    let detached_block = alloc_block(&mut ast, "new", 9);
    let literal = int(&mut ast, 8);
    let a_tail = tail(&ast, a);
    let b_body = ast.function(b).unwrap().body();
    let before = ast.clone();

    let results = [
        ast.insert_decl(detached.into(), DeclPosition::End(file_module(&ast))),
        ast.insert_decl(detached_block.into(), DeclPosition::End(file_module(&ast))),
        ast.remove_decl(a.into()),
        ast.remove_decl(block.into()),
        ast.replace_decl(a.into(), detached.into()),
        ast.replace_decl(block.into(), detached_block.into()),
        ast.rename_function(a, None),
        ast.move_decl(a.into(), DeclPosition::End(file_module(&ast))),
        ast.move_decl(block.into(), DeclPosition::End(file_module(&ast))),
        ast.replace_expr(a_tail, literal),
        ast.move_expr(literal, ExprSlot::Tail(b_body)),
    ];
    for result in results {
        assert_eq!(result, Err(AstError::NoTransaction));
    }
    assert_eq!(ast, before);

    // The same edits succeed inside a transaction.
    ast.begin(file_module(&ast)).unwrap();
    ast.rename_function(a, None).unwrap();
    ast.insert_decl(detached.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
}

#[test]
fn the_transaction_requirement_is_checked_before_other_preconditions() {
    let mut ast = program();
    let a = roots(&ast)[0];
    // The edit would also be rejected as attached.
    assert_eq!(
        ast.insert_decl(a.into(), DeclPosition::End(file_module(&ast))),
        Err(AstError::NoTransaction)
    );
}

#[test]
fn allocation_works_inside_a_transaction_but_the_building_methods_are_refused() {
    let mut ast = program();
    ast.begin(file_module(&ast)).unwrap();
    let function = alloc_function(&mut ast, "new", 1);
    assert_eq!(ast.parent(function), None);

    let params = ast
        .alloc_param_list(ParamList::new(), provenance(0))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(0))
        .unwrap();
    let body = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    let before = ast.clone();
    let built = Function::new(None, params, return_type, body);
    assert_eq!(
        ast.add_function(file_module(&ast), built.clone(), provenance(0)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before);

    let block = alloc_block(&mut ast, "new", 2);
    assert_eq!(ast.parent(block), None);
    let body = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    let before = ast.clone();
    assert_eq!(
        ast.add_comptime_block(file_module(&ast), ComptimeBlock::new(body), provenance(0)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before);

    // Outside the transaction the building methods work again.
    ast.commit().unwrap();
    let added = ast
        .add_function(file_module(&ast), built, provenance(0))
        .unwrap();
    assert_eq!(roots(&ast).last(), Some(&added));
    let added = ast
        .add_comptime_block(file_module(&ast), ComptimeBlock::new(body), provenance(0))
        .unwrap();
    assert_eq!(decls(&ast).last(), Some(&DeclId::from(added)));
}

#[test]
fn transaction_errors_describe_themselves() {
    assert_eq!(
        AstError::NoTransaction.to_string(),
        "no AST transaction is active"
    );
    assert_eq!(
        AstError::TransactionActive.to_string(),
        "an AST transaction is already active"
    );
    let node = NodeId::Expr(int(&mut single_file(provenance(0)), 0));
    assert_eq!(
        AstError::AdoptsOlderNode { node }.to_string(),
        "expr0 existed before the active AST transaction and cannot be adopted inside it"
    );
}

// Rollback and commit after each kind of edit.

/// An edit of [`EDITS`].
type Edit = fn(&mut Ast, Fixture) -> Result<(), AstError>;

/// One edit of each kind on [`program`] with a fresh detached function
/// `new`, compile-time block and literal; each returns the result of the
/// edit.
const EDITS: [(&str, Edit); 15] = [
    ("insert", |ast, f| {
        ast.insert_decl(f.new.into(), DeclPosition::Before(f.b.into()))
    }),
    ("remove", |ast, f| ast.remove_decl(f.b.into())),
    ("replace a declaration", |ast, f| {
        ast.replace_decl(f.b.into(), f.new.into())
    }),
    ("rename", |ast, f| {
        ast.rename_function(f.a, Some(Ident::new("renamed", provenance(9))))
    }),
    ("move a declaration", |ast, f| {
        ast.move_decl(f.a.into(), DeclPosition::End(file_module(ast)))
    }),
    ("replace an expression", |ast, f| {
        ast.replace_expr(f.argument, f.literal)
    }),
    ("move a detached expression", |ast, f| {
        ast.move_expr(f.literal, ExprSlot::Tail(f.c_body))
    }),
    ("move an argument into another call", |ast, f| {
        ast.move_expr(
            f.argument,
            ExprSlot::Argument {
                call: f.d_call,
                index: 0,
            },
        )
    }),
    ("move a tail into an argument", |ast, f| {
        ast.move_expr(
            f.d_call,
            ExprSlot::Argument {
                call: f.a_call,
                index: 2,
            },
        )
    }),
    ("insert a block", |ast, f| {
        ast.insert_decl(f.new_block.into(), DeclPosition::After(f.a.into()))
    }),
    ("remove a block", |ast, f| ast.remove_decl(f.block.into())),
    ("replace a block with a function", |ast, f| {
        ast.replace_decl(f.block.into(), f.new.into())
    }),
    ("replace a function with a block", |ast, f| {
        ast.replace_decl(f.b.into(), f.new_block.into())
    }),
    ("move a block", |ast, f| {
        ast.move_decl(f.block.into(), DeclPosition::Before(f.a.into()))
    }),
    (
        "replace the expression of an expression statement",
        |ast, f| ast.replace_expr(f.statement_expr, f.literal),
    ),
];

/// The nodes that [`EDITS`] use.
#[derive(Clone, Copy)]
struct Fixture {
    /// The function `a`.
    a: FunctionId,
    /// The function `b`.
    b: FunctionId,
    /// The body of `c`, which has no tail.
    c_body: BlockId,
    /// The call `f(1, g(2, 3))` of `a`.
    a_call: ExprId,
    /// The argument `g(2, 3)` of `a_call`.
    argument: ExprId,
    /// The call `k()` of `d`.
    d_call: ExprId,
    /// A detached function.
    new: FunctionId,
    /// A detached literal.
    literal: ExprId,
    /// The compile-time block.
    block: ComptimeBlockId,
    /// The expression `h(unit)` of the first statement of `block`.
    statement_expr: ExprId,
    /// A detached compile-time block.
    new_block: ComptimeBlockId,
}

/// [`program`] with the nodes of a [`Fixture`].
fn fixture() -> (Ast, Fixture) {
    let mut ast = program();
    let [a, b, c, d, ..] = roots(&ast)[..] else {
        panic!()
    };
    let a_call = tail(&ast, a);
    let Some(Expr::Call { args, .. }) = ast.expr(a_call) else {
        panic!()
    };
    let argument = args.as_slice()[1];
    let c_body = ast.function(c).unwrap().body();
    let d_call = tail(&ast, d);
    let block = blocks(&ast)[0];
    let block_body = ast.comptime_block(block).unwrap().body();
    let statement = ast.block(block_body).unwrap().statements()[0];
    let statement_expr = ast.stmt(statement).unwrap().expr();
    let new = alloc_function(&mut ast, "new", 1);
    let literal = int(&mut ast, 2);
    let new_block = alloc_block(&mut ast, "new", 3);
    let fixture = Fixture {
        a,
        b,
        c_body,
        a_call,
        argument,
        d_call,
        new,
        literal,
        block,
        statement_expr,
        new_block,
    };
    (ast, fixture)
}

#[test]
fn rollback_after_each_kind_of_edit_restores_the_previous_state() {
    for (name, edit) in EDITS {
        let (mut ast, fixture) = fixture();
        let before = ast.clone();
        ast.begin(file_module(&ast)).unwrap();
        edit(&mut ast, fixture).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_ne!(dump(&ast), dump(&before), "{name} changed nothing");

        ast.roll_back().unwrap();
        // No node was allocated in the transaction, so the stores are equal.
        assert_eq!(ast, before, "{name}");
    }
}

#[test]
fn commit_after_each_kind_of_edit_keeps_it() {
    for (name, edit) in EDITS {
        let (mut ast, fixture) = fixture();
        let mut expected = ast.clone();
        expected.begin(file_module(&expected)).unwrap();
        edit(&mut expected, fixture).unwrap();
        expected.commit().unwrap();

        ast.begin(file_module(&ast)).unwrap();
        edit(&mut ast, fixture).unwrap();
        ast.commit().unwrap();
        assert_eq!(ast, expected, "{name}");
        assert!(!ast.in_transaction());
    }
}

#[test]
fn a_rollback_keeps_the_edits_of_earlier_committed_transactions() {
    let (mut ast, fixture) = fixture();
    ast.begin(file_module(&ast)).unwrap();
    ast.insert_decl(fixture.new.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    ast.commit().unwrap();
    let committed = ast.clone();

    ast.begin(file_module(&ast)).unwrap();
    ast.remove_decl(fixture.new.into()).unwrap();
    ast.move_decl(fixture.a.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(ast, committed);
    assert_eq!(
        rolled_back,
        RolledBack {
            detached: vec![],
            detached_members: vec![],
        }
    );
    assert_eq!(roots(&ast).last(), Some(&fixture.new));
}

// The declarations that a rollback detaches.

#[test]
fn rollback_returns_the_declarations_the_transaction_attached() {
    let (mut ast, fixture) = fixture();
    let before = ast.clone();
    ast.begin(file_module(&ast)).unwrap();
    // A declaration allocated inside the transaction, inserted first.
    let inner = alloc_function(&mut ast, "inner", 3);
    ast.insert_decl(inner.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    // One allocated before, replacing `b`.
    ast.replace_decl(fixture.b.into(), fixture.new.into())
        .unwrap();
    // One inserted and removed again: not attached at the rollback.
    let gone = alloc_function(&mut ast, "gone", 4);
    ast.insert_decl(gone.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    ast.remove_decl(gone.into()).unwrap();
    // A declaration of the file root moved by the transaction stays.
    ast.move_decl(fixture.a.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let inner_function = ast.function(inner).cloned();

    let rolled_back = ast.roll_back().unwrap();

    // In their order in the root before the rollback: `new` took the place
    // of `b`, before `inner`.
    assert_eq!(
        rolled_back.detached,
        [DeclId::from(fixture.new), DeclId::from(inner)]
    );
    assert_eq!(decls(&ast), decls(&before));
    assert_eq!(dump(&ast), dump(&before));
    // They stay in the store, detached, and can be inspected.
    for decl in [fixture.new, inner, gone] {
        assert_eq!(ast.parent(decl), None);
        assert!(ast.function(decl).is_some());
    }
    assert_eq!(ast.function(inner).cloned(), inner_function);
    assert_eq!(ast.provenance(inner), Some(&provenance(3)));
    let body = ast.function(inner).unwrap().body();
    assert_eq!(ast.parent(body), Some(inner.into()));
    let literal = ast.block(body).unwrap().tail().unwrap();
    assert_eq!(
        ast.expr(literal),
        Some(&Expr::IntLiteral(IntValue::from(3_u64)))
    );
    // They can be attached by a later transaction.
    ast.begin(file_module(&ast)).unwrap();
    ast.insert_decl(inner.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    ast.commit().unwrap();
    assert_eq!(roots(&ast).last(), Some(&inner));
}

#[test]
fn members_inserted_into_a_class_are_detached_by_a_rollback() {
    let mut ast = program();
    let before = ast.clone();
    let (class, _) = ast.classes(file_module(&ast)).next().unwrap();
    let members = ast.class(class).unwrap().members().to_vec();
    let field = |ast: &mut Ast, name: &str, value| {
        let ty = ast
            .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(value))
            .unwrap();
        MemberId::from(
            ast.alloc_field(
                Field::new(Some(Ident::new(name, provenance(value))), ty),
                provenance(value),
            )
            .unwrap(),
        )
    };
    // Without a transaction, nothing is inserted.
    let outside = field(&mut ast, "outside", 1);
    assert_eq!(
        ast.insert_member(class, outside, None),
        Err(AstError::NoTransaction)
    );

    ast.begin(file_module(&ast)).unwrap();
    let first = field(&mut ast, "first", 2);
    let second = field(&mut ast, "second", 3);
    ast.insert_member(class, first, Some(members[0])).unwrap();
    ast.insert_member(class, second, Some(first)).unwrap();
    let mut expected = members.clone();
    expected.splice(1..1, [first, second]);
    assert_eq!(ast.class(class).unwrap().members(), expected);
    assert_eq!(ast.parent(first), Some(class.into()));
    // An attached member and an anchor of another class are refused.
    assert_eq!(
        ast.insert_member(class, first, None),
        Err(AstError::Attached { node: first.into() })
    );
    let stray = field(&mut ast, "stray", 4);
    assert_eq!(
        ast.insert_member(class, stray, Some(outside)),
        Err(AstError::Detached {
            node: outside.into()
        })
    );
    // At the start of the members.
    ast.insert_member(class, stray, None).unwrap();
    assert_eq!(ast.class(class).unwrap().members().first(), Some(&stray));

    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, []);
    assert_eq!(rolled_back.detached_members, [first, second, stray]);
    assert_eq!(ast.class(class).unwrap().members(), members);
    assert_eq!(dump(&ast), dump(&before));
    for member in [first, second, stray] {
        assert_eq!(ast.parent(member), None);
    }

    // A commit keeps them.
    ast.begin(file_module(&ast)).unwrap();
    ast.insert_member(class, first, None).unwrap();
    ast.commit().unwrap();
    assert_eq!(ast.class(class).unwrap().members().first(), Some(&first));
}

#[test]
fn ids_are_not_reused_after_a_rollback() {
    let mut ast = program();
    ast.begin(file_module(&ast)).unwrap();
    let first = int(&mut ast, 1);
    ast.roll_back().unwrap();
    let second = int(&mut ast, 2);
    assert_ne!(first, second);
    assert_eq!(
        ast.expr(first),
        Some(&Expr::IntLiteral(IntValue::from(1_u64)))
    );
}

// Allocations inside a transaction adopt only nodes of the transaction.

#[test]
fn an_expression_or_block_inside_a_transaction_cannot_adopt_an_older_node() {
    let mut ast = program();
    // Detached expressions allocated before the transaction.
    let older_expr = int(&mut ast, 1);
    let older_name = ast
        .alloc_expr(Expr::Name("f".into()), provenance(0))
        .unwrap();
    ast.begin(file_module(&ast)).unwrap();
    let new_expr = int(&mut ast, 2);
    let before = ast.clone();

    let older = |node: NodeId| Some(AstError::AdoptsOlderNode { node });
    assert_eq!(
        ast.alloc_expr(
            Expr::Comptime {
                operand: older_expr
            },
            provenance(0)
        )
        .err(),
        older(older_expr.into())
    );
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee: new_expr,
                args: ArgumentList::new(vec![older_expr], provenance(0)),
            },
            provenance(0)
        )
        .err(),
        older(older_expr.into())
    );
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee: older_name,
                args: ArgumentList::new(Vec::new(), provenance(0)),
            },
            provenance(0)
        )
        .err(),
        older(older_name.into())
    );
    assert_eq!(
        ast.alloc_block(Block::new(Some(older_expr)), provenance(0))
            .err(),
        older(older_expr.into())
    );
    // Rejected allocations change nothing; the older nodes stay detached.
    assert_eq!(ast, before);
    assert_eq!(ast.parent(older_expr), None);
    assert_eq!(ast.parent(older_name), None);

    // An older detached node can still be attached by a journaled edit.
    let c_body = ast.function(roots(&ast)[2]).unwrap().body();
    ast.move_expr(older_expr, ExprSlot::Tail(c_body)).unwrap();
    ast.roll_back().unwrap();
    assert_eq!(ast.parent(older_expr), None);
}

#[test]
fn a_statement_or_function_inside_a_transaction_cannot_adopt_an_older_node() {
    let mut ast = program();
    // Detached nodes allocated before the transaction.
    let older_expr = int(&mut ast, 1);
    let older_binding = ast
        .alloc_binding(Binding::new(None), provenance(0))
        .unwrap();
    let older_params = ast
        .alloc_param_list(ParamList::new(), provenance(0))
        .unwrap();
    let older_block = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    ast.begin(file_module(&ast)).unwrap();
    let new_expr = int(&mut ast, 2);
    let new_binding = ast
        .alloc_binding(Binding::new(None), provenance(0))
        .unwrap();
    let new_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(0))
        .unwrap();
    let new_block = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    let before = ast.clone();

    let older = |node: NodeId| Some(AstError::AdoptsOlderNode { node });
    assert_eq!(
        ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding: older_binding,
                initializer: new_expr
            },
            provenance(0)
        )
        .err(),
        older(older_binding.into())
    );
    assert_eq!(
        ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding: new_binding,
                initializer: older_expr
            },
            provenance(0)
        )
        .err(),
        older(older_expr.into())
    );
    assert_eq!(
        ast.alloc_function(
            Function::new(None, older_params, new_type, new_block),
            provenance(0)
        )
        .err(),
        older(older_params.into())
    );
    assert_eq!(
        ast.alloc_function(
            Function::new(None, older_params, new_type, older_block),
            provenance(0)
        )
        .err(),
        older(older_params.into())
    );
    // Rejected allocations change nothing; the older nodes stay detached.
    assert_eq!(ast, before);
    for node in [
        NodeId::from(older_expr),
        older_binding.into(),
        older_params.into(),
        older_block.into(),
    ] {
        assert_eq!(ast.parent(node), None);
    }
}

#[test]
fn a_parameter_or_extern_declaration_inside_a_transaction_cannot_adopt_an_older_node() {
    let mut ast = program();
    let older_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(0))
        .unwrap();
    let older_param = ast
        .alloc_param(Param::new(None, older_type), provenance(0))
        .unwrap();
    let older_params = ast
        .alloc_param_list(ParamList::new(), provenance(0))
        .unwrap();
    ast.begin(file_module(&ast)).unwrap();
    let before = ast.clone();
    let older = |node: NodeId| Some(AstError::AdoptsOlderNode { node });
    assert_eq!(
        ast.alloc_param_list(ParamList::with_params(vec![older_param]), provenance(0))
            .err(),
        older(older_param.into())
    );
    let new_type = ast.alloc_type_expr(TypeExpr::Error, provenance(0)).unwrap();
    let before_extern = ast.clone();
    assert_eq!(
        ast.alloc_extern_function(
            ExternFunction::new(None, older_params, new_type, None),
            provenance(0)
        )
        .err(),
        older(older_params.into())
    );
    assert_eq!(ast, before_extern);
    // Nodes of the same transaction can be adopted, and the rollback detaches the inserted
    // extern declaration.
    let function = alloc_extern(&mut ast, "new", 1);
    ast.insert_decl(function.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, [DeclId::from(function)]);
    assert_eq!(ast.parent(function), None);
    assert_eq!(ast.parent(older_param), None);
    assert_ne!(ast, before);
}

#[test]
fn an_attached_child_is_reported_before_an_older_one() {
    let mut ast = program();
    let a_call = tail(&ast, roots(&ast)[0]);
    ast.begin(file_module(&ast)).unwrap();
    assert_eq!(
        ast.alloc_block(Block::new(Some(a_call)), provenance(0)),
        Err(AstError::Attached {
            node: a_call.into()
        })
    );
}

#[test]
fn an_allocation_inside_a_transaction_adopts_nodes_of_the_transaction() {
    let mut ast = program();
    let before = ast.clone();
    ast.begin(file_module(&ast)).unwrap();
    let argument = int(&mut ast, 1);
    let new_call = call(&mut ast, "f", vec![argument]);
    let comptime = ast
        .alloc_expr(Expr::Comptime { operand: new_call }, provenance(0))
        .unwrap();
    let block = ast
        .alloc_block(Block::new(Some(comptime)), provenance(0))
        .unwrap();
    assert_eq!(ast.parent(argument), Some(new_call.into()));
    assert_eq!(ast.parent(new_call), Some(comptime.into()));
    assert_eq!(ast.parent(comptime), Some(block.into()));
    let function = alloc_function(&mut ast, "new", 3);
    ast.insert_decl(function.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, [DeclId::from(function)]);
    assert_eq!(dump(&ast), dump(&before));
    // The nodes of the transaction stay in the store with their links.
    assert_eq!(ast.parent(comptime), Some(block.into()));
}

#[test]
fn an_allocation_outside_a_transaction_adopts_any_detached_node() {
    let mut ast = program();
    let older = int(&mut ast, 1);
    ast.begin(file_module(&ast)).unwrap();
    ast.commit().unwrap();
    // `older` existed before the committed transaction; no transaction is
    // active now, so it can be adopted.
    let new_call = call(&mut ast, "f", vec![older]);
    assert_eq!(ast.parent(older), Some(new_call.into()));
    // A later transaction treats `new_call` as older.
    ast.begin(file_module(&ast)).unwrap();
    assert_eq!(
        ast.alloc_block(Block::new(Some(new_call)), provenance(0)),
        Err(AstError::AdoptsOlderNode {
            node: new_call.into()
        })
    );
}

#[test]
fn a_block_or_expression_statement_inside_a_transaction_cannot_adopt_an_older_node() {
    let mut ast = program();
    let older_body = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    let older_expr = int(&mut ast, 1);
    ast.begin(file_module(&ast)).unwrap();
    let before = ast.clone();
    assert_eq!(
        ast.alloc_comptime_block(ComptimeBlock::new(older_body), provenance(0)),
        Err(AstError::AdoptsOlderNode {
            node: older_body.into()
        })
    );
    assert_eq!(
        ast.alloc_stmt(Stmt::Expr { expr: older_expr }, provenance(0)),
        Err(AstError::AdoptsOlderNode {
            node: older_expr.into()
        })
    );
    assert_eq!(ast, before);

    // Nodes of the same transaction can be adopted, and the rollback
    // detaches the inserted block.
    let block = alloc_block(&mut ast, "new", 2);
    ast.insert_decl(block.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, [DeclId::from(block)]);
    assert_eq!(ast.parent(block), None);
}

// Generated sequences of edits.

/// A deterministic pseudo-random number generator (`SplitMix64`), so that
/// the generated tests are reproducible without a new dependency.
struct Rng(u64);

impl Rng {
    /// The next number.
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `bound`, which must not be 0.
    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).unwrap()).unwrap()
    }

    /// An element of a non-empty slice.
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// Every node of the store that a generated test works on, attached or
/// not, recorded when it is lowered or allocated; checked to be complete
/// by [`Known::assert_complete`].
#[derive(Clone, Default)]
struct Known {
    /// Every node, in the order the test learned of it.
    nodes: Vec<NodeId>,
    /// The number of nodes known when the last transaction began.
    at_begin: usize,
}

impl Known {
    /// The nodes of a freshly lowered `ast`, all reachable from the root.
    fn of(ast: &Ast) -> Self {
        let mut nodes = Vec::new();
        let mut stack: Vec<NodeId> = decls(ast).into_iter().map(NodeId::from).collect();
        while let Some(node) = stack.pop() {
            nodes.push(node);
            stack.extend(children(ast, node));
        }
        let known = Self { nodes, at_begin: 0 };
        known.assert_complete(ast);
        known
    }

    /// Records an allocated node.
    fn add(&mut self, node: impl Into<NodeId>) {
        self.nodes.push(node.into());
    }

    /// Every declaration: function, extern declaration, class or
    /// compile-time block, also those that are members of a class.
    fn decls(&self) -> Vec<DeclId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::Function(id) => Some(id.into()),
                NodeId::ExternFunction(id) => Some(id.into()),
                NodeId::Class(id) => Some(id.into()),
                NodeId::ComptimeBlock(id) => Some(id.into()),
                NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every statement.
    fn stmts(&self) -> Vec<StmtId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::Stmt(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::Function(_)
                | NodeId::ExternFunction(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every function.
    fn functions(&self) -> Vec<FunctionId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::Function(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::ExternFunction(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every expression.
    fn exprs(&self) -> Vec<ExprId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::Expr(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::Function(_)
                | NodeId::ExternFunction(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every block.
    fn blocks(&self) -> Vec<BlockId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::Block(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::Function(_)
                | NodeId::ExternFunction(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every type position.
    fn type_exprs(&self) -> Vec<TypeExprId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::TypeExpr(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::Function(_)
                | NodeId::ExternFunction(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every extern declaration.
    fn extern_functions(&self) -> Vec<ExternFunctionId> {
        self.nodes
            .iter()
            .filter_map(|&node| match node {
                NodeId::ExternFunction(id) => Some(id),
                NodeId::Module(_)
                | NodeId::Import(_)
                | NodeId::Init(_)
                | NodeId::Function(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::Class(_)
                | NodeId::Field(_)
                | NodeId::Attribute(_)
                | NodeId::ParamList(_)
                | NodeId::Param(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// The number of known nodes of the kind of `node`.
    fn count_like(&self, node: NodeId) -> usize {
        self.nodes
            .iter()
            .filter(|known| std::mem::discriminant(*known) == std::mem::discriminant(&node))
            .count()
    }

    /// Asserts that every node of `ast` is known: the next node of each
    /// kind, allocated in a copy, gets the index after the known ones.
    fn assert_complete(&self, ast: &Ast) {
        let mut copy = ast.clone();
        if copy.in_transaction() {
            copy.commit().unwrap();
        }
        let binding = copy
            .alloc_binding(Binding::new(None), provenance(0))
            .unwrap();
        let initializer = int(&mut copy, 0);
        let stmt = copy
            .alloc_stmt(
                Stmt::ComptimeLet {
                    binding,
                    initializer,
                },
                provenance(0),
            )
            .unwrap();
        let params = copy
            .alloc_param_list(ParamList::new(), provenance(0))
            .unwrap();
        let return_type = copy
            .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(0))
            .unwrap();
        let body = copy.alloc_block(Block::new(None), provenance(0)).unwrap();
        let function = copy
            .alloc_function(
                Function::new(None, params, return_type, body),
                provenance(0),
            )
            .unwrap();
        // The function adopted `body`, so the block gets a body of its own,
        // whose index `body` already checks.
        let block_body = copy.alloc_block(Block::new(None), provenance(0)).unwrap();
        let block = copy
            .alloc_comptime_block(ComptimeBlock::new(block_body), provenance(0))
            .unwrap();
        let param_type = copy
            .alloc_type_expr(TypeExpr::Error, provenance(0))
            .unwrap();
        let param = copy
            .alloc_param(Param::new(None, param_type), provenance(0))
            .unwrap();
        let extern_params = copy
            .alloc_param_list(ParamList::with_params(vec![param]), provenance(0))
            .unwrap();
        let extern_type = copy
            .alloc_type_expr(TypeExpr::Error, provenance(0))
            .unwrap();
        let extern_function = copy
            .alloc_extern_function(
                ExternFunction::new(None, extern_params, extern_type, None),
                provenance(0),
            )
            .unwrap();
        let field_type = copy
            .alloc_type_expr(TypeExpr::Error, provenance(0))
            .unwrap();
        let field = copy
            .alloc_field(Field::new(None, field_type), provenance(0))
            .unwrap();
        let class = copy
            .alloc_class(Class::anonymous(Vec::new()), provenance(0))
            .unwrap();
        let fresh: [(NodeId, u32); 12] = [
            (field.into(), field.index()),
            (class.into(), class.index()),
            (param.into(), param.index()),
            (extern_function.into(), extern_function.index()),
            (binding.into(), binding.index()),
            (initializer.into(), initializer.index()),
            (stmt.into(), stmt.index()),
            (params.into(), params.index()),
            (return_type.into(), return_type.index()),
            (body.into(), body.index()),
            (function.into(), function.index()),
            (block.into(), block.index()),
        ];
        for (node, index) in fresh {
            assert_eq!(
                usize::try_from(index).unwrap(),
                self.count_like(node),
                "unknown nodes of the kind of {node}"
            );
        }
    }
}

/// The children of a node.
fn children(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    match node {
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
        NodeId::ParamList(id) => ast
            .param_list(id)
            .unwrap()
            .params()
            .iter()
            .map(|&param| param.into())
            .collect(),
        NodeId::Param(id) => vec![ast.param(id).unwrap().ty().into()],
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
        NodeId::TypeExpr(id) => match ast.type_expr(id).unwrap() {
            TypeExpr::Expr(expr) => vec![(*expr).into()],
            TypeExpr::Name(_) | TypeExpr::Error => Vec::new(),
        },
        NodeId::ComptimeBlock(id) => vec![ast.comptime_block(id).unwrap().body().into()],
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
            Stmt::ComptimeLet {
                binding,
                initializer,
            } => vec![(*binding).into(), (*initializer).into()],
            Stmt::Expr { expr } => vec![(*expr).into()],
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
        NodeId::Module(_) | NodeId::Import(_) | NodeId::Binding(_) | NodeId::Attribute(_) => {
            Vec::new()
        }
    }
}

/// A structural snapshot of `nodes`: the file root and, for each node, its
/// data, provenance and parent.
fn snapshot(ast: &Ast, nodes: &[NodeId]) -> (Vec<DeclId>, Vec<String>) {
    let described = nodes
        .iter()
        .map(|&node| {
            let data = match node {
                NodeId::Function(id) => format!("{:?}", ast.function(id)),
                NodeId::ExternFunction(id) => format!("{:?}", ast.extern_function(id)),
                NodeId::ComptimeBlock(id) => format!("{:?}", ast.comptime_block(id)),
                NodeId::Class(id) => format!("{:?}", ast.class(id)),
                NodeId::Field(id) => format!("{:?}", ast.field(id)),
                NodeId::Attribute(id) => format!("{:?}", ast.attribute(id)),
                NodeId::ParamList(id) => format!("{:?}", ast.param_list(id)),
                NodeId::Param(id) => format!("{:?}", ast.param(id)),
                NodeId::TypeExpr(id) => format!("{:?}", ast.type_expr(id)),
                NodeId::Block(id) => format!("{:?}", ast.block(id)),
                NodeId::Expr(id) => format!("{:?}", ast.expr(id)),
                NodeId::Stmt(id) => format!("{:?}", ast.stmt(id)),
                NodeId::Binding(id) => format!("{:?}", ast.binding(id)),
                NodeId::Init(id) => format!("{:?}", ast.init(id)),
                NodeId::Module(_) | NodeId::Import(_) => String::new(),
            };
            format!(
                "{node}: {data} {:?} parent {:?}",
                ast.provenance(node),
                ast.parent(node)
            )
        })
        .collect();
    (decls(ast), described)
}

/// Records `decl`, a detached declaration that was just allocated, and all
/// its nodes in `known`.
fn add_known_decl(ast: &Ast, known: &mut Known, decl: DeclId) {
    let mut stack = vec![NodeId::from(decl)];
    while let Some(node) = stack.pop() {
        known.add(node);
        stack.extend(children(ast, node));
    }
}

/// The kinds of generated steps, for counting the successful edits.
const STEP_KINDS: [&str; 16] = [
    "allocate a function",
    "insert_decl",
    "remove_decl",
    "replace_decl",
    "rename_function",
    "move_decl",
    "replace_expr",
    "move_expr",
    "allocate a call",
    "allocate a call adopting a known expression",
    "allocate a compile-time block",
    "replace the expression of a statement",
    "allocate an extern declaration",
    "rename_extern_function",
    "replace the expression of a type position",
    "replace the expression of a splice",
];

/// Performs one random step on `ast` with arguments drawn from the known
/// nodes; the edit or allocation may be rejected. Returns the index of
/// the step's kind in [`STEP_KINDS`] and whether it succeeded.
fn random_step(ast: &mut Ast, known: &mut Known, rng: &mut Rng) -> (usize, bool) {
    let kind = rng.below(STEP_KINDS.len());
    let decls = known.decls();
    let functions = known.functions();
    let exprs = known.exprs();
    let position = |rng: &mut Rng| match rng.below(3) {
        0 => DeclPosition::Before(rng.pick(&decls)),
        1 => DeclPosition::After(rng.pick(&decls)),
        _ => DeclPosition::End(file_module(ast)),
    };
    let result = match kind {
        0 => {
            let value = u32::try_from(rng.below(100)).unwrap();
            let function = alloc_function(ast, "generated", value);
            add_known_decl(ast, known, function.into());
            Ok(())
        }
        1 => {
            let at = position(rng);
            ast.insert_decl(rng.pick(&decls), at)
        }
        2 => ast.remove_decl(rng.pick(&decls)),
        3 => ast.replace_decl(rng.pick(&decls), rng.pick(&decls)),
        4 => {
            let name = match rng.below(3) {
                0 => None,
                value => Some(Ident::new(format!("name{value}"), provenance(0))),
            };
            ast.rename_function(rng.pick(&functions), name)
        }
        5 => {
            let to = position(rng);
            ast.move_decl(rng.pick(&decls), to)
        }
        6 => ast.replace_expr(rng.pick(&exprs), rng.pick(&exprs)),
        7 => move_random_expr(ast, known, rng, &exprs),
        8 => {
            let argument = int(ast, 0);
            known.add(argument);
            allocate_call(ast, known, argument)
        }
        9 => allocate_random_call(ast, known, rng, &exprs),
        10 => {
            let value = u32::try_from(rng.below(100)).unwrap();
            let block = alloc_block(ast, "generated", value);
            add_known_decl(ast, known, block.into());
            Ok(())
        }
        11 => {
            let statement = rng.pick(&known.stmts());
            let expr = ast.stmt(statement).unwrap().expr();
            ast.replace_expr(expr, rng.pick(&exprs))
        }
        12 => {
            let value = u32::try_from(rng.below(100)).unwrap();
            let function = alloc_extern(ast, "generated", value);
            add_known_decl(ast, known, function.into());
            Ok(())
        }
        13 => {
            let name = match rng.below(3) {
                0 => None,
                value => Some(Ident::new(format!("name{value}"), provenance(0))),
            };
            ast.rename_extern_function(rng.pick(&known.extern_functions()), name)
        }
        14 => {
            let positions: Vec<ExprId> = known
                .type_exprs()
                .into_iter()
                .filter_map(|ty| match ast.type_expr(ty).unwrap() {
                    TypeExpr::Expr(expr) => Some(*expr),
                    TypeExpr::Name(_) | TypeExpr::Error => None,
                })
                .collect();
            ast.replace_expr(rng.pick(&positions), rng.pick(&exprs))
        }
        _ => {
            let splices: Vec<ExprId> = exprs
                .iter()
                .filter_map(|&expr| {
                    let Expr::TokenSequence(tokens) = ast.expr(expr).unwrap() else {
                        return None;
                    };
                    Some(tokens.splices().first()?.expr())
                })
                .collect();
            ast.replace_expr(rng.pick(&splices), rng.pick(&exprs))
        }
    };
    (kind, result.is_ok())
}

/// Moves a random known expression into a random slot of a random known
/// node (step 7).
fn move_random_expr(
    ast: &mut Ast,
    known: &Known,
    rng: &mut Rng,
    exprs: &[ExprId],
) -> Result<(), AstError> {
    let node = rng.pick(exprs);
    let index = u32::try_from(rng.below(4)).unwrap();
    let slot = match rng.below(7) {
        0 => ExprSlot::Tail(rng.pick(&known.blocks())),
        1 => ExprSlot::Argument { call: node, index },
        2 => ExprSlot::Callee(node),
        3 => ExprSlot::Operand(node),
        4 => ExprSlot::Splice {
            literal: node,
            index,
        },
        5 => ExprSlot::TypeExpr(rng.pick(&known.type_exprs())),
        _ => ExprSlot::Argument {
            call: node,
            index: 0,
        },
    };
    ast.move_expr(rng.pick(exprs), slot)
}

/// Allocates a call that adopts a random known expression (step 9).
fn allocate_random_call(
    ast: &mut Ast,
    known: &mut Known,
    rng: &mut Rng,
    exprs: &[ExprId],
) -> Result<(), AstError> {
    // Inside a transaction, this succeeds only for a detached
    // expression allocated in the same transaction. Most known
    // expressions are attached, so half of the picks are among the
    // detached ones, if any.
    let detached: Vec<ExprId> = exprs
        .iter()
        .copied()
        .filter(|&expr| ast.parent(expr).is_none())
        .collect();
    let argument = if detached.is_empty() || rng.below(2) == 0 {
        rng.pick(exprs)
    } else {
        rng.pick(&detached)
    };
    let result = allocate_call(ast, known, argument);
    if result.is_ok() && ast.in_transaction() {
        let older = &known.nodes[..known.at_begin];
        assert!(!older.contains(&argument.into()));
    }
    result
}

/// Allocates the call `generated(argument)` and records its nodes.
///
/// # Errors
///
/// The error of the allocation of the call, which then changed nothing;
/// its callee is allocated and known, but detached.
fn allocate_call(ast: &mut Ast, known: &mut Known, argument: ExprId) -> Result<(), AstError> {
    let callee = ast
        .alloc_expr(Expr::Name("generated".into()), provenance(0))
        .unwrap();
    known.add(callee);
    let before = ast.clone();
    let new_call = ast.alloc_expr(
        Expr::Call {
            callee,
            args: ArgumentList::new(vec![argument], provenance(0)),
        },
        provenance(0),
    );
    match new_call {
        Ok(new_call) => {
            known.add(new_call);
            Ok(())
        }
        Err(error) => {
            assert_eq!(*ast, before);
            Err(error)
        }
    }
}

#[test]
fn rollback_of_generated_edit_sequences_restores_the_store() {
    let mut successes = [0_usize; STEP_KINDS.len()];
    let mut rollbacks = 0;
    let mut detached = 0;
    for seed in 0..800 {
        let mut rng = Rng(seed);
        let mut ast = program();
        let mut known = Known::of(&ast);
        // Several transactions in a row, so that later ones start from an
        // edited store with detached nodes.
        for _ in 0..4 {
            // Every node that exists before `begin`, attached or not.
            known.assert_complete(&ast);
            let nodes = known.nodes.clone();
            known.at_begin = nodes.len();
            let before = snapshot(&ast, &nodes);
            let dumped = dump(&ast);
            ast.begin(file_module(&ast)).unwrap();
            for _ in 0..=rng.below(12) {
                let (kind, succeeded) = random_step(&mut ast, &mut known, &mut rng);
                successes[kind] += usize::from(succeeded);
            }
            let attached = decls(&ast);
            if rng.below(2) == 0 {
                let before_commit = snapshot(&ast, &known.nodes);
                ast.commit().unwrap();
                assert_eq!(snapshot(&ast, &known.nodes), before_commit);
            } else {
                let rolled_back = ast.roll_back().unwrap();
                rollbacks += 1;
                assert_eq!(snapshot(&ast, &nodes), before, "seed {seed}");
                assert_eq!(dump(&ast), dumped, "seed {seed}");
                let expected: Vec<DeclId> = attached
                    .into_iter()
                    .filter(|decl| !before.0.contains(decl))
                    .collect();
                assert_eq!(rolled_back.detached, expected, "seed {seed}");
                for decl in rolled_back.detached {
                    assert_eq!(ast.parent(decl), None);
                    detached += 1;
                }
            }
            assert!(!ast.in_transaction());
        }
    }
    // The generator exercises every kind of step, and rollbacks detach
    // declarations.
    for (kind, count) in STEP_KINDS.iter().zip(successes) {
        assert!(count > 20, "only {count} successful steps of {kind}");
    }
    assert!(rollbacks > 100);
    assert!(detached > 20);
}
