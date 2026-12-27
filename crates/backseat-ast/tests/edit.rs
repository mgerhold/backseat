//! Tests of the edits of the AST store (decision 0014, §1): roadmap
//! criterion 4 (rename and move keep the ID; a replacement has its own ID
//! and the detached original keeps its content), insert and remove of
//! declarations, moves and replacements of expressions, the parent column
//! and every error of the edit API. Edits require a transaction, so every
//! test edits inside one; transactions themselves are tested in
//! `transaction.rs`.
#![cfg(test)]

mod common;

use std::collections::HashMap;

use backseat_ast::{
    ArgumentList, Ast, AstError, Block, BlockId, ComptimeBlock, ComptimeBlockId, DeclId,
    DeclPosition, Expr, ExprId, ExprSlot, ExternFunction, ExternFunctionId, FunctionId, Ident,
    IntValue, NodeId, Param, ParamList, Stmt, StmtId, TokenSequence, TypeExpr, lower,
};
use backseat_base::{LineIndex, SourceMap};
use common::{alloc_function, call, file_module, int, provenance, roots, single_file, tail};

/// A file with three functions: a call with two arguments, a
/// `comptime let` with a compile-time tail, and a body without a tail.
const PROGRAM: &str = "function a() ~> I32 { f(1, 2) }\n\
function b() ~> I32 { comptime let x = g(); comptime x }\n\
function c() ~> I32 { }\n";

/// Parses and lowers [`PROGRAM`] and begins a transaction.
fn program() -> Ast {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", PROGRAM).unwrap();
    let parse = backseat_syntax::parse(file, PROGRAM).unwrap();
    let mut ast = lower(&parse).unwrap();
    ast.begin(file_module(&ast)).unwrap();
    ast
}

/// The function of the file root named `name`.
fn function(ast: &Ast, name: &str) -> FunctionId {
    ast.functions(file_module(ast))
        .find(|(_, function)| function.name().map(Ident::text) == Some(name))
        .map(|(id, _)| id)
        .unwrap()
}

/// The body of a function.
fn body(ast: &Ast, function: FunctionId) -> BlockId {
    ast.function(function).unwrap().body()
}

/// The callee and arguments of a call.
fn call_parts(ast: &Ast, call: ExprId) -> (ExprId, Vec<ExprId>) {
    let Some(Expr::Call { callee, args }) = ast.expr(call) else {
        panic!("{call} is not a call");
    };
    (*callee, args.as_slice().to_vec())
}

/// The first statement of a function's body.
fn first_statement(ast: &Ast, function: FunctionId) -> StmtId {
    ast.block(body(ast, function)).unwrap().statements()[0]
}

// Criterion 4: identity across rename, move and replacement.

#[test]
fn a_renamed_function_keeps_its_id_subtree_and_position() {
    let mut ast = program();
    let a = function(&ast, "a");
    let side_table = HashMap::from([(a, "data of a")]);
    let before = ast.function(a).unwrap().clone();
    let provenance_before = ast.provenance(a).cloned();

    let name = Ident::new("renamed", provenance(0));
    ast.rename_function(a, Some(name.clone())).unwrap();

    let after = ast.function(a).unwrap();
    assert_eq!(after.name(), Some(&name));
    assert_eq!(after.params(), before.params());
    assert_eq!(after.return_type(), before.return_type());
    assert_eq!(after.body(), before.body());
    assert_eq!(ast.provenance(a).cloned(), provenance_before);
    assert_eq!(side_table.get(&a), Some(&"data of a"));
    assert_eq!(roots(&ast)[0], a);
    assert_eq!(ast.parent(a), Some(NodeId::Module(file_module(&ast))));
}

#[test]
fn a_moved_declaration_keeps_its_id_and_subtree() {
    let mut ast = program();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let dump_of_b = |ast: &Ast| {
        let tail = ast.block(body(ast, b)).unwrap().tail();
        (ast.function(b).cloned(), tail, ast.parent(body(ast, b)))
    };
    let before = dump_of_b(&ast);

    ast.move_decl(b.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    assert_eq!(roots(&ast), [a, c, b]);
    ast.move_decl(b.into(), DeclPosition::Before(a.into()))
        .unwrap();
    assert_eq!(roots(&ast), [b, a, c]);
    ast.move_decl(b.into(), DeclPosition::After(a.into()))
        .unwrap();
    assert_eq!(roots(&ast), [a, b, c]);
    ast.move_decl(a.into(), DeclPosition::After(c.into()))
        .unwrap();
    assert_eq!(roots(&ast), [b, c, a]);

    // A position relative to the declaration itself leaves it in place.
    ast.move_decl(c.into(), DeclPosition::Before(c.into()))
        .unwrap();
    ast.move_decl(c.into(), DeclPosition::After(c.into()))
        .unwrap();
    assert_eq!(roots(&ast), [b, c, a]);

    assert_eq!(dump_of_b(&ast), before);
    assert_eq!(ast.parent(b), Some(NodeId::Module(file_module(&ast))));
}

#[test]
fn a_moved_expression_keeps_its_id_and_subtree() {
    let mut ast = program();
    let a = function(&ast, "a");
    let c = function(&ast, "c");
    let call = tail(&ast, a);
    let (callee, args) = call_parts(&ast, call);

    // Move the call `f(1, 2)` from the tail of `a` into the absent tail
    // of `c`.
    ast.move_expr(call, ExprSlot::Tail(body(&ast, c))).unwrap();

    assert_eq!(ast.block(body(&ast, a)).unwrap().tail(), None);
    assert_eq!(ast.block(body(&ast, c)).unwrap().tail(), Some(call));
    assert_eq!(call_parts(&ast, call), (callee, args.clone()));
    assert_eq!(ast.parent(call), Some(body(&ast, c).into()));
    assert_eq!(ast.parent(callee), Some(call.into()));
    assert_eq!(ast.parent(args[0]), Some(call.into()));
}

#[test]
fn a_replacement_has_its_own_id_and_the_detached_original_keeps_its_content() {
    let mut ast = program();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let original = ast.function(a).unwrap().clone();
    let original_call = call_parts(&ast, tail(&ast, a));
    let original_provenance = ast.provenance(a).cloned();

    let replacement = alloc_function(&mut ast, "a", 7);
    ast.replace_decl(a.into(), replacement.into()).unwrap();

    assert_ne!(replacement, a);
    assert_eq!(roots(&ast), [replacement, b, c]);
    assert_eq!(
        ast.parent(replacement),
        Some(NodeId::Module(file_module(&ast)))
    );

    // The original is detached but still in the store with its content.
    assert_eq!(ast.parent(a), None);
    assert_eq!(ast.function(a), Some(&original));
    assert_eq!(ast.provenance(a).cloned(), original_provenance);
    assert_eq!(ast.parent(original.body()), Some(a.into()));
    assert_eq!(call_parts(&ast, tail(&ast, a)), original_call);
    assert_eq!(
        ast.expr(original_call.1[0]),
        Some(&Expr::IntLiteral(IntValue::from(1)))
    );
    // The dump shows the file root only.
    let dump = ast.dump(&LineIndex::new(PROGRAM).unwrap());
    assert!(!dump.contains(&format!("function: {a} ")));
    assert!(dump.contains(&format!("function: {replacement} ")));
}

#[test]
fn a_replaced_expression_is_detached_with_its_subtree() {
    let mut ast = program();
    let a = function(&ast, "a");
    let old = tail(&ast, a);
    let (callee, args) = call_parts(&ast, old);

    let new = int(&mut ast, 5);
    ast.replace_expr(old, new).unwrap();

    assert_ne!(new, old);
    assert_eq!(tail(&ast, a), new);
    assert_eq!(ast.parent(new), Some(body(&ast, a).into()));
    assert_eq!(ast.parent(old), None);
    assert_eq!(call_parts(&ast, old), (callee, args.clone()));
    assert_eq!(ast.parent(args[1]), Some(old.into()));

    // The detached original can be moved elsewhere, keeping its ID.
    let c = function(&ast, "c");
    ast.move_expr(old, ExprSlot::Tail(body(&ast, c))).unwrap();
    assert_eq!(tail(&ast, c), old);
}

#[test]
fn every_kind_of_slot_can_be_replaced() {
    let mut ast = program();
    let b = function(&ast, "b");
    let statement = first_statement(&ast, b);
    let Some(Stmt::ComptimeLet {
        binding,
        initializer,
    }) = ast.stmt(statement).cloned()
    else {
        panic!()
    };

    // The initializer `g()` of the statement.
    let (g_callee, _) = call_parts(&ast, initializer);
    let new = int(&mut ast, 1);
    ast.replace_expr(initializer, new).unwrap();
    assert_eq!(
        ast.stmt(statement),
        Some(&Stmt::ComptimeLet {
            binding,
            initializer: new
        })
    );
    assert_eq!(ast.parent(new), Some(statement.into()));

    // The callee `g` of the detached call.
    let h_name = ast
        .alloc_expr(Expr::Name("h".into()), provenance(0))
        .unwrap();
    ast.replace_expr(g_callee, h_name).unwrap();
    assert_eq!(call_parts(&ast, initializer).0, h_name);
    assert_eq!(ast.parent(g_callee), None);

    // The operand `x` of `comptime x`.
    let comptime = tail(&ast, b);
    let Some(Expr::Comptime { operand }) = ast.expr(comptime).cloned() else {
        panic!()
    };
    let y_name = ast
        .alloc_expr(Expr::Name("y".into()), provenance(0))
        .unwrap();
    ast.replace_expr(operand, y_name).unwrap();
    assert_eq!(
        ast.expr(comptime),
        Some(&Expr::Comptime { operand: y_name })
    );
    assert_eq!(ast.parent(y_name), Some(comptime.into()));

    // The second argument of `f(1, 2)`.
    let a = function(&ast, "a");
    let f_call = tail(&ast, a);
    let (_, args) = call_parts(&ast, f_call);
    let three = int(&mut ast, 3);
    ast.replace_expr(args[1], three).unwrap();
    assert_eq!(call_parts(&ast, f_call).1, [args[0], three]);
}

// Compile-time blocks and expression statements.

/// [`PROGRAM`] with a compile-time block `comptime { h(); unit }` after
/// `a`, and the block.
fn program_with_block() -> (Ast, ComptimeBlockId) {
    let mut ast = program();
    let callee = ast
        .alloc_expr(Expr::Name("h".into()), provenance(0))
        .unwrap();
    let h_call = ast
        .alloc_expr(
            Expr::Call {
                callee,
                args: ArgumentList::new(Vec::new(), provenance(0)),
            },
            provenance(0),
        )
        .unwrap();
    let statement = ast
        .alloc_stmt(Stmt::Expr { expr: h_call }, provenance(0))
        .unwrap();
    let unit = ast.alloc_expr(Expr::Unit, provenance(0)).unwrap();
    let body = ast
        .alloc_block(
            Block::with_statements(vec![statement], Some(unit)),
            provenance(0),
        )
        .unwrap();
    let block = ast
        .alloc_comptime_block(ComptimeBlock::new(body), provenance(0))
        .unwrap();
    assert_eq!(ast.parent(block), None);
    assert_eq!(ast.parent(body), Some(block.into()));
    let a = function(&ast, "a");
    ast.insert_decl(block.into(), DeclPosition::After(a.into()))
        .unwrap();
    (ast, block)
}

#[test]
fn compile_time_blocks_are_declarations_of_the_file_root() {
    let (mut ast, block) = program_with_block();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let decls = |ast: &Ast| ast.decls(file_module(ast)).collect::<Vec<_>>();
    let expected: [DeclId; 4] = [a.into(), block.into(), b.into(), c.into()];
    assert_eq!(decls(&ast), expected);
    assert_eq!(ast.parent(block), Some(NodeId::Module(file_module(&ast))));
    // `functions` skips blocks and `comptime_blocks` skips functions.
    assert_eq!(roots(&ast), [a, b, c]);
    let blocks: Vec<_> = ast
        .comptime_blocks(file_module(&ast))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(blocks, [block]);
    let content = ast.comptime_block(block).cloned().unwrap();

    // Move keeps the ID and the subtree.
    ast.move_decl(block.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    let expected: [DeclId; 4] = [a.into(), b.into(), c.into(), block.into()];
    assert_eq!(decls(&ast), expected);
    assert_eq!(ast.comptime_block(block), Some(&content));

    // Remove detaches it with its subtree; insert attaches it again.
    ast.remove_decl(block.into()).unwrap();
    assert_eq!(ast.parent(block), None);
    assert_eq!(ast.comptime_blocks(file_module(&ast)).count(), 0);
    assert_eq!(ast.parent(content.body()), Some(block.into()));
    ast.insert_decl(block.into(), DeclPosition::Before(a.into()))
        .unwrap();
    assert_eq!(decls(&ast)[0], DeclId::from(block));

    // A block and a function can replace each other.
    ast.replace_decl(block.into(), b.into()).unwrap_err();
    let new = alloc_function(&mut ast, "new", 1);
    ast.replace_decl(block.into(), new.into()).unwrap();
    assert_eq!(ast.parent(block), None);
    assert_eq!(decls(&ast)[0], DeclId::from(new));
    ast.replace_decl(c.into(), block.into()).unwrap();
    assert_eq!(decls(&ast).last(), Some(&DeclId::from(block)));
    assert_eq!(ast.parent(c), None);
    assert_eq!(ast.comptime_block(block), Some(&content));
}

#[test]
fn compile_time_block_edits_reject_violated_preconditions() {
    let (mut ast, block) = program_with_block();
    // An ID past the end of this store's block arena.
    let unknown = {
        let mut larger = ast.clone();
        let body = larger.alloc_block(Block::new(None), provenance(0)).unwrap();
        larger
            .alloc_comptime_block(ComptimeBlock::new(body), provenance(0))
            .unwrap()
    };
    let before = ast.clone();
    assert_eq!(
        ast.insert_decl(block.into(), DeclPosition::End(file_module(&ast))),
        Err(AstError::Attached { node: block.into() })
    );
    assert_eq!(
        ast.remove_decl(unknown.into()),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert_eq!(
        ast.move_decl(unknown.into(), DeclPosition::End(file_module(&ast))),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert_eq!(ast.comptime_block(unknown), None);
    assert_eq!(ast.provenance(unknown), None);
    assert_eq!(ast.parent(unknown), None);
    assert_eq!(ast, before);

    // The body of a block cannot get a second parent.
    let body = ast.comptime_block(block).unwrap().body();
    assert_eq!(
        ast.alloc_comptime_block(ComptimeBlock::new(body), provenance(0)),
        Err(AstError::Attached { node: body.into() })
    );
    let mut committed = ast.clone();
    committed.commit().unwrap();
    assert_eq!(
        committed.add_comptime_block(
            file_module(&committed),
            ComptimeBlock::new(body),
            provenance(0)
        ),
        Err(AstError::Attached { node: body.into() })
    );
}

#[test]
fn the_expression_of_an_expression_statement_is_a_mandatory_slot() {
    let (mut ast, block) = program_with_block();
    let body = ast.comptime_block(block).unwrap().body();
    let statement = ast.block(body).unwrap().statements()[0];
    let old = ast.stmt(statement).unwrap().expr();
    assert_eq!(ast.parent(old), Some(statement.into()));

    // A move would leave it empty, and it is never open.
    let unit = ast.block(body).unwrap().tail().unwrap();
    assert_eq!(
        ast.move_expr(old, ExprSlot::Tail(body)),
        Err(AstError::SlotRequired {
            slot: ExprSlot::Stmt(statement)
        })
    );
    assert_eq!(
        ast.move_expr(unit, ExprSlot::Stmt(statement)),
        Err(AstError::SlotOccupied {
            slot: ExprSlot::Stmt(statement)
        })
    );

    // A replacement takes its place.
    let new = int(&mut ast, 7);
    ast.replace_expr(old, new).unwrap();
    assert_eq!(ast.stmt(statement), Some(&Stmt::Expr { expr: new }));
    assert_eq!(ast.parent(new), Some(statement.into()));
    assert_eq!(ast.parent(old), None);

    // The unit literal of the tail can move like any expression.
    ast.move_expr(unit, ExprSlot::Tail(body)).unwrap();
    assert_eq!(ast.block(body).unwrap().tail(), Some(unit));
}

#[test]
fn unit_and_token_sequence_literals_have_no_slots() {
    let mut ast = program();
    let unit = ast.alloc_expr(Expr::Unit, provenance(0)).unwrap();
    let tokens = ast
        .alloc_expr(
            Expr::TokenSequence(TokenSequence::new(Vec::new())),
            provenance(0),
        )
        .unwrap();
    let literal = int(&mut ast, 1);
    for expr in [unit, tokens] {
        assert_eq!(ast.parent(expr), None);
        for slot in [
            ExprSlot::Callee(expr),
            ExprSlot::Operand(expr),
            ExprSlot::Argument {
                call: expr,
                index: 0,
            },
        ] {
            assert_eq!(ast.move_expr(literal, slot), Err(AstError::NoSlot { slot }));
        }
    }
    // A detached literal in a statement or a call stays a leaf there.
    let statement = ast
        .alloc_stmt(Stmt::Expr { expr: tokens }, provenance(0))
        .unwrap();
    assert_eq!(ast.parent(tokens), Some(statement.into()));
    let call = call(&mut ast, "f", vec![unit]);
    assert_eq!(ast.parent(unit), Some(call.into()));
    let replacement = int(&mut ast, 2);
    ast.replace_expr(unit, replacement).unwrap();
    assert_eq!(ast.parent(unit), None);
}

// Extern declarations, parameters and unsafe blocks (decision 0017).

/// Allocates a detached extern declaration `unsafe extern function name(c: I32) ~> I32;`.
fn alloc_extern(ast: &mut Ast, name: &str) -> ExternFunctionId {
    let ty = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(1))
        .unwrap();
    let param = ast
        .alloc_param(
            Param::new(Some(Ident::new("c", provenance(1))), ty),
            provenance(1),
        )
        .unwrap();
    let params = ast
        .alloc_param_list(ParamList::with_params(vec![param]), provenance(1))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(2))
        .unwrap();
    let function = ExternFunction::new(
        Some(Ident::new(name, provenance(3))),
        params,
        return_type,
        provenance(0).span(),
    );
    ast.alloc_extern_function(function, provenance(0)).unwrap()
}

#[test]
fn extern_declarations_are_declarations_of_the_file_root() {
    let mut ast = program();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let putchar = alloc_extern(&mut ast, "putchar");
    let content = ast.extern_function(putchar).cloned().unwrap();
    // Allocated detached, with its parameters adopted.
    assert_eq!(ast.parent(putchar), None);
    assert_eq!(ast.parent(content.params()), Some(putchar.into()));
    assert_eq!(ast.parent(content.return_type()), Some(putchar.into()));
    let [param] = ast.param_list(content.params()).unwrap().params()[..] else {
        panic!()
    };
    assert_eq!(ast.parent(param), Some(content.params().into()));
    let ty = ast.param(param).unwrap().ty();
    assert_eq!(ast.parent(ty), Some(param.into()));
    assert_eq!(ast.extern_functions(file_module(&ast)).count(), 0);

    // Insert, move, remove and replace like any declaration.
    let decls = |ast: &Ast| ast.decls(file_module(ast)).collect::<Vec<_>>();
    ast.insert_decl(putchar.into(), DeclPosition::Before(b.into()))
        .unwrap();
    let expected: [DeclId; 4] = [a.into(), putchar.into(), b.into(), c.into()];
    assert_eq!(decls(&ast), expected);
    assert_eq!(ast.parent(putchar), Some(NodeId::Module(file_module(&ast))));
    // `functions` skips extern declarations, and `extern_functions` skips functions.
    assert_eq!(roots(&ast), [a, b, c]);
    let externs: Vec<_> = ast
        .extern_functions(file_module(&ast))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(externs, [putchar]);
    let blocks: Vec<_> = ast
        .comptime_blocks(file_module(&ast))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(blocks, []);

    ast.move_decl(putchar.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();
    assert_eq!(decls(&ast).last(), Some(&DeclId::from(putchar)));
    ast.remove_decl(putchar.into()).unwrap();
    assert_eq!(ast.parent(putchar), None);
    assert_eq!(ast.extern_function(putchar), Some(&content));
    ast.replace_decl(a.into(), putchar.into()).unwrap();
    assert_eq!(decls(&ast)[0], DeclId::from(putchar));
    assert_eq!(ast.parent(a), None);

    // Renaming keeps the ID, the subtree and the position.
    let name = Ident::new("puts", provenance(4));
    ast.rename_extern_function(putchar, Some(name.clone()))
        .unwrap();
    let renamed = ast.extern_function(putchar).unwrap();
    assert_eq!(renamed.name(), Some(&name));
    assert_eq!(renamed.params(), content.params());
    assert_eq!(renamed.unsafe_span(), content.unsafe_span());
    assert_eq!(decls(&ast)[0], DeclId::from(putchar));
    ast.rename_extern_function(putchar, None).unwrap();
    assert_eq!(ast.extern_function(putchar).unwrap().name(), None);
}

#[test]
fn extern_declaration_and_parameter_edits_reject_violated_preconditions() {
    let mut ast = program();
    let module = file_module(&ast);
    let putchar = alloc_extern(&mut ast, "putchar");
    let content = ast.extern_function(putchar).cloned().unwrap();
    let [param] = ast.param_list(content.params()).unwrap().params()[..] else {
        panic!()
    };
    let ty = ast.param(param).unwrap().ty();
    // IDs past the end of this store's arenas.
    let (unknown_extern, unknown_param) = {
        let mut larger = ast.clone();
        let unknown_extern = alloc_extern(&mut larger, "unknown");
        let content = larger.extern_function(unknown_extern).unwrap();
        let unknown_param = larger.param_list(content.params()).unwrap().params()[0];
        (unknown_extern, unknown_param)
    };
    let before = ast.clone();
    assert_eq!(
        ast.rename_extern_function(unknown_extern, None),
        Err(AstError::UnknownNode {
            node: unknown_extern.into()
        })
    );
    assert_eq!(
        ast.insert_decl(unknown_extern.into(), DeclPosition::End(module)),
        Err(AstError::UnknownNode {
            node: unknown_extern.into()
        })
    );
    assert_eq!(ast.extern_function(unknown_extern), None);
    assert_eq!(ast.param(unknown_param), None);
    assert_eq!(ast.provenance(unknown_param), None);
    assert_eq!(ast.parent(unknown_param), None);
    // Children that do not exist, already have a parent or occur twice.
    assert_eq!(
        ast.alloc_param_list(ParamList::with_params(vec![unknown_param]), provenance(0)),
        Err(AstError::UnknownNode {
            node: unknown_param.into()
        })
    );
    assert_eq!(
        ast.alloc_param_list(ParamList::with_params(vec![param]), provenance(0)),
        Err(AstError::Attached { node: param.into() })
    );
    assert_eq!(
        ast.alloc_param(Param::new(None, ty), provenance(0)),
        Err(AstError::Attached { node: ty.into() })
    );
    let new_ty = ast.alloc_type_expr(TypeExpr::Error, provenance(0)).unwrap();
    let new_param = ast
        .alloc_param(Param::new(None, new_ty), provenance(0))
        .unwrap();
    let before_twice = ast.clone();
    assert_eq!(
        ast.alloc_param_list(
            ParamList::with_params(vec![new_param, new_param]),
            provenance(0)
        ),
        Err(AstError::Attached {
            node: new_param.into()
        })
    );
    assert_eq!(ast, before_twice);
    let new_params = ast
        .alloc_param_list(ParamList::new(), provenance(0))
        .unwrap();
    assert_eq!(
        ast.alloc_extern_function(
            ExternFunction::new(None, new_params, content.return_type(), None),
            provenance(0)
        ),
        Err(AstError::Attached {
            node: content.return_type().into()
        })
    );
    assert_eq!(
        ast.alloc_extern_function(
            ExternFunction::new(None, content.params(), new_ty, None),
            provenance(0)
        ),
        Err(AstError::Attached {
            node: content.params().into()
        })
    );
    // The building method is refused inside a transaction.
    let return_type = ast.alloc_type_expr(TypeExpr::Error, provenance(0)).unwrap();
    let built = ExternFunction::new(None, new_params, return_type, None);
    let before_add = ast.clone();
    assert_eq!(
        ast.add_extern_function(module, built.clone(), provenance(0)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before_add);
    // Outside the transaction, it appends the declaration to the module.
    ast.commit().unwrap();
    let added = ast.add_extern_function(module, built, provenance(0));
    let added = added.unwrap();
    assert_eq!(ast.decls(module).last(), Some(DeclId::from(added)));
    assert_eq!(ast.parent(added), Some(NodeId::Module(module)));
    assert_eq!(
        ast.rename_extern_function(added, None),
        Err(AstError::NoTransaction)
    );
    assert_ne!(ast, before);
}

#[test]
fn the_body_of_an_unsafe_block_is_a_block_with_slots_of_its_own() {
    let body_of = body;
    let mut ast = program();
    let literal = int(&mut ast, 1);
    let body = ast
        .alloc_block(Block::new(Some(literal)), provenance(0))
        .unwrap();
    let unsafe_block = ast
        .alloc_expr(Expr::Unsafe { body }, provenance(0))
        .unwrap();
    assert_eq!(ast.parent(body), Some(unsafe_block.into()));
    assert_eq!(ast.parent(literal), Some(body.into()));
    // The body cannot get a second parent.
    assert_eq!(
        ast.alloc_expr(Expr::Unsafe { body }, provenance(0)),
        Err(AstError::Attached { node: body.into() })
    );

    // The unsafe block takes the tail of `c`.
    let c = function(&ast, "c");
    ast.move_expr(unsafe_block, ExprSlot::Tail(body_of(&ast, c)))
        .unwrap();
    assert_eq!(ast.parent(unsafe_block), Some(body_of(&ast, c).into()));

    // It has no expression slots itself; its body has a tail.
    let other = int(&mut ast, 2);
    for slot in [
        ExprSlot::Callee(unsafe_block),
        ExprSlot::Operand(unsafe_block),
        ExprSlot::Argument {
            call: unsafe_block,
            index: 0,
        },
    ] {
        assert_eq!(ast.move_expr(other, slot), Err(AstError::NoSlot { slot }));
    }
    assert_eq!(
        ast.move_expr(other, ExprSlot::Tail(body)),
        Err(AstError::SlotOccupied {
            slot: ExprSlot::Tail(body)
        })
    );
    ast.replace_expr(literal, other).unwrap();
    assert_eq!(ast.block(body).unwrap().tail(), Some(other));
    assert_eq!(ast.parent(other), Some(body.into()));
    assert_eq!(ast.parent(literal), None);
    // Replaced, the block is detached with its body; it cannot be placed into its own body.
    ast.replace_expr(unsafe_block, literal).unwrap();
    assert_eq!(ast.parent(unsafe_block), None);
    assert_eq!(ast.parent(body), Some(unsafe_block.into()));
    assert_eq!(
        ast.replace_expr(other, unsafe_block),
        Err(AstError::ContainsItself {
            node: unsafe_block.into()
        })
    );
}

// Insert and remove of declarations.

#[test]
fn allocated_functions_are_detached_until_inserted() {
    let mut ast = program();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let first = alloc_function(&mut ast, "first", 1);
    let middle = alloc_function(&mut ast, "middle", 2);
    let before_c = alloc_function(&mut ast, "before_c", 3);
    let last = alloc_function(&mut ast, "last", 4);

    assert_eq!(roots(&ast), [a, b, c]);
    assert_eq!(ast.parent(first), None);
    assert_eq!(ast.parent(body(&ast, first)), Some(first.into()));

    ast.insert_decl(first.into(), DeclPosition::Before(a.into()))
        .unwrap();
    ast.insert_decl(middle.into(), DeclPosition::After(a.into()))
        .unwrap();
    ast.insert_decl(before_c.into(), DeclPosition::Before(c.into()))
        .unwrap();
    ast.insert_decl(last.into(), DeclPosition::End(file_module(&ast)))
        .unwrap();

    assert_eq!(roots(&ast), [first, a, middle, b, before_c, c, last]);
    assert_eq!(ast.parent(middle), Some(NodeId::Module(file_module(&ast))));
}

#[test]
fn a_removed_declaration_is_detached_and_can_be_inserted_again() {
    let mut ast = program();
    let [a, b, c] = roots(&ast)[..] else { panic!() };
    let before = ast.clone();
    let content = ast.function(b).cloned();

    ast.remove_decl(b.into()).unwrap();
    assert_eq!(roots(&ast), [a, c]);
    assert_eq!(ast.parent(b), None);
    assert_eq!(ast.function(b).cloned(), content);
    assert_eq!(ast.parent(body(&ast, b)), Some(b.into()));

    // Inserting it again keeps its identity and restores the tree.
    ast.insert_decl(b.into(), DeclPosition::After(a.into()))
        .unwrap();
    // The journals differ, so the stores are compared after committing.
    let mut before = before;
    before.commit().unwrap();
    ast.commit().unwrap();
    assert_eq!(ast, before);
}

#[test]
fn lowered_and_added_functions_are_attached_to_the_root() {
    let ast = program();
    for (id, function) in ast.functions(file_module(&ast)) {
        assert_eq!(ast.parent(id), Some(NodeId::Module(file_module(&ast))));
        assert_eq!(ast.parent(function.params()), Some(id.into()));
        assert_eq!(ast.parent(function.return_type()), Some(id.into()));
        assert_eq!(ast.parent(function.body()), Some(id.into()));
    }
    assert_eq!(ast.parent(file_module(&ast)), None);

    let b = function(&ast, "b");
    let statement = first_statement(&ast, b);
    assert_eq!(ast.parent(statement), Some(body(&ast, b).into()));
    let Some(Stmt::ComptimeLet {
        binding,
        initializer,
    }) = ast.stmt(statement)
    else {
        panic!()
    };
    assert_eq!(ast.parent(*binding), Some(statement.into()));
    assert_eq!(ast.parent(*initializer), Some(statement.into()));
}

// Moves of expressions between optional slots.

#[test]
fn arguments_move_between_and_within_calls() {
    let mut ast = program();
    let a = function(&ast, "a");
    let f_call = tail(&ast, a);
    let (_, args) = call_parts(&ast, f_call);
    let [one, two] = args[..] else { panic!() };

    // Within the call: the index is counted after taking `one` out.
    ast.move_expr(
        one,
        ExprSlot::Argument {
            call: f_call,
            index: 1,
        },
    )
    .unwrap();
    assert_eq!(call_parts(&ast, f_call).1, [two, one]);
    ast.move_expr(
        one,
        ExprSlot::Argument {
            call: f_call,
            index: 0,
        },
    )
    .unwrap();
    assert_eq!(call_parts(&ast, f_call).1, [one, two]);

    // Into another call, and a detached expression into a call.
    let b = function(&ast, "b");
    let statement = first_statement(&ast, b);
    let Some(Stmt::ComptimeLet {
        initializer: g_call,
        ..
    }) = ast.stmt(statement).cloned()
    else {
        panic!()
    };
    ast.move_expr(
        two,
        ExprSlot::Argument {
            call: g_call,
            index: 0,
        },
    )
    .unwrap();
    assert_eq!(call_parts(&ast, f_call).1, [one]);
    assert_eq!(call_parts(&ast, g_call).1, [two]);
    assert_eq!(ast.parent(two), Some(g_call.into()));

    let detached = int(&mut ast, 9);
    ast.move_expr(
        detached,
        ExprSlot::Argument {
            call: g_call,
            index: 1,
        },
    )
    .unwrap();
    assert_eq!(call_parts(&ast, g_call).1, [two, detached]);

    // An argument into a tail and back.
    let c = function(&ast, "c");
    ast.move_expr(one, ExprSlot::Tail(body(&ast, c))).unwrap();
    assert_eq!(call_parts(&ast, f_call).1, []);
    assert_eq!(tail(&ast, c), one);
    ast.move_expr(one, ExprSlot::Tail(body(&ast, c))).unwrap();
    assert_eq!(tail(&ast, c), one);
}

// Errors.

#[test]
fn declaration_edits_reject_violated_preconditions() {
    let mut ast = program();
    let [a, b, _] = roots(&ast)[..] else { panic!() };
    let detached = alloc_function(&mut ast, "detached", 0);
    let other = alloc_function(&mut ast, "other", 0);
    let unknown = DeclId::Function(unknown_function(&ast));
    let unknown_node = NodeId::from(unknown);
    let before = ast.clone();

    let attached = |node: FunctionId| AstError::Attached { node: node.into() };
    let detached_error = |node: FunctionId| AstError::Detached { node: node.into() };

    // Insert.
    assert_eq!(
        ast.insert_decl(a.into(), DeclPosition::End(file_module(&ast))),
        Err(attached(a))
    );
    assert_eq!(
        ast.insert_decl(detached.into(), DeclPosition::Before(other.into())),
        Err(detached_error(other))
    );
    assert_eq!(
        ast.insert_decl(detached.into(), DeclPosition::After(detached.into())),
        Err(detached_error(detached))
    );
    assert_eq!(
        ast.insert_decl(unknown, DeclPosition::End(file_module(&ast))),
        Err(AstError::UnknownNode { node: unknown_node })
    );
    assert_eq!(
        ast.insert_decl(detached.into(), DeclPosition::After(unknown)),
        Err(AstError::UnknownNode { node: unknown_node })
    );

    // Remove.
    assert_eq!(
        ast.remove_decl(detached.into()),
        Err(detached_error(detached))
    );
    assert_eq!(
        ast.remove_decl(unknown),
        Err(AstError::UnknownNode { node: unknown_node })
    );

    // Replace.
    assert_eq!(
        ast.replace_decl(detached.into(), other.into()),
        Err(detached_error(detached))
    );
    assert_eq!(ast.replace_decl(a.into(), b.into()), Err(attached(b)));
    assert_eq!(ast.replace_decl(a.into(), a.into()), Err(attached(a)));
    assert_eq!(
        ast.replace_decl(a.into(), unknown),
        Err(AstError::UnknownNode { node: unknown_node })
    );
    assert_eq!(
        ast.replace_decl(unknown, detached.into()),
        Err(AstError::UnknownNode { node: unknown_node })
    );

    // Move.
    assert_eq!(
        ast.move_decl(detached.into(), DeclPosition::End(file_module(&ast))),
        Err(detached_error(detached))
    );
    assert_eq!(
        ast.move_decl(a.into(), DeclPosition::Before(detached.into())),
        Err(detached_error(detached))
    );
    assert_eq!(
        ast.move_decl(unknown, DeclPosition::End(file_module(&ast))),
        Err(AstError::UnknownNode { node: unknown_node })
    );

    // Rename.
    assert_eq!(
        ast.rename_function(unknown_function(&ast), None),
        Err(AstError::UnknownNode { node: unknown_node })
    );

    // Rejected edits leave the store unchanged.
    assert_eq!(ast, before);
}

/// A function ID that does not exist in `ast`: one allocated in a copy.
fn unknown_function(ast: &Ast) -> FunctionId {
    let mut copy = ast.clone();
    alloc_function(&mut copy, "unknown", 0)
}

/// The nodes that the error tests of expression edits use, in
/// [`program`] with detached expressions added.
struct Expressions {
    /// The AST.
    ast: Ast,
    /// The body of `a`.
    a_body: BlockId,
    /// The call `f(1, 2)`.
    f: ExprId,
    /// The callee `f`.
    callee: ExprId,
    /// The arguments `1` and `2`.
    args: Vec<ExprId>,
    /// `comptime let x = g();`
    statement: StmtId,
    /// `g()`
    initializer: ExprId,
    /// `comptime x`
    comptime: ExprId,
    /// `x`
    operand: ExprId,
    /// A detached literal.
    literal: ExprId,
    /// The argument of `detached_call`.
    inner: ExprId,
    /// A detached call `h(inner)`.
    detached_call: ExprId,
    /// Another detached literal.
    other_literal: ExprId,
    /// An expression ID that does not exist.
    unknown: ExprId,
}

/// Builds the [`Expressions`] fixture.
fn expressions() -> Expressions {
    let mut ast = program();
    let a = function(&ast, "a");
    let b = function(&ast, "b");
    let f = tail(&ast, a);
    let (callee, args) = call_parts(&ast, f);
    let statement = first_statement(&ast, b);
    let Some(Stmt::ComptimeLet { initializer, .. }) = ast.stmt(statement).cloned() else {
        panic!()
    };
    let comptime = tail(&ast, b);
    let Some(Expr::Comptime { operand }) = ast.expr(comptime).cloned() else {
        panic!()
    };
    let literal = int(&mut ast, 1);
    let inner = int(&mut ast, 2);
    let detached_call = call(&mut ast, "h", vec![inner]);
    let other_literal = int(&mut ast, 3);
    let unknown = unknown_expr(&ast);
    let a_body = body(&ast, a);
    Expressions {
        ast,
        a_body,
        f,
        callee,
        args,
        statement,
        initializer,
        comptime,
        operand,
        literal,
        inner,
        detached_call,
        other_literal,
        unknown,
    }
}

#[test]
fn expression_replacement_rejects_violated_preconditions() {
    let Expressions {
        mut ast,
        f,
        args,
        literal,
        inner,
        detached_call,
        other_literal,
        unknown,
        ..
    } = expressions();
    let before = ast.clone();

    // Replace.
    assert_eq!(
        ast.replace_expr(literal, other_literal),
        Err(AstError::Detached {
            node: literal.into()
        })
    );
    assert_eq!(
        ast.replace_expr(args[0], args[1]),
        Err(AstError::Attached {
            node: args[1].into()
        })
    );
    assert_eq!(
        ast.replace_expr(args[0], args[0]),
        Err(AstError::Attached {
            node: args[0].into()
        })
    );
    assert_eq!(
        ast.replace_expr(inner, detached_call),
        Err(AstError::ContainsItself {
            node: detached_call.into()
        })
    );
    assert_eq!(
        ast.replace_expr(unknown, literal),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert_eq!(
        ast.replace_expr(f, unknown),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );

    // Rejected edits leave the store unchanged.
    assert_eq!(ast, before);
}

#[test]
fn expression_moves_reject_violated_preconditions() {
    let Expressions {
        mut ast,
        a_body,
        f,
        callee,
        args,
        statement,
        initializer,
        comptime,
        operand,
        literal,
        detached_call,
        unknown,
        ..
    } = expressions();
    let before = ast.clone();

    // Move: leaving a mandatory slot empty.
    for (expr, slot) in [
        (callee, ExprSlot::Callee(f)),
        (initializer, ExprSlot::Stmt(statement)),
        (operand, ExprSlot::Operand(comptime)),
    ] {
        assert_eq!(
            ast.move_expr(expr, ExprSlot::Tail(a_body)),
            Err(AstError::SlotRequired { slot })
        );
    }

    // Move: targets that are not open.
    for slot in [
        ExprSlot::Tail(a_body),
        ExprSlot::Stmt(statement),
        ExprSlot::Callee(f),
        ExprSlot::Operand(comptime),
    ] {
        assert_eq!(
            ast.move_expr(literal, slot),
            Err(AstError::SlotOccupied { slot })
        );
    }

    // Move: slots that do not exist.
    for slot in [
        ExprSlot::Callee(literal),
        ExprSlot::Operand(f),
        ExprSlot::Argument {
            call: comptime,
            index: 0,
        },
        ExprSlot::Argument { call: f, index: 3 },
    ] {
        assert_eq!(ast.move_expr(literal, slot), Err(AstError::NoSlot { slot }));
    }
    // Taking an argument out of its call leaves one index fewer.
    let slot = ExprSlot::Argument { call: f, index: 2 };
    assert_eq!(ast.move_expr(args[0], slot), Err(AstError::NoSlot { slot }));

    // Move: into the node's own subtree.
    assert_eq!(
        ast.move_expr(
            detached_call,
            ExprSlot::Argument {
                call: detached_call,
                index: 0
            }
        ),
        Err(AstError::ContainsItself {
            node: detached_call.into()
        })
    );
    assert_eq!(
        ast.move_expr(f, ExprSlot::Argument { call: f, index: 0 }),
        Err(AstError::ContainsItself { node: f.into() })
    );

    // Move: unknown nodes.
    assert_eq!(
        ast.move_expr(unknown, ExprSlot::Tail(a_body)),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    for slot in [
        ExprSlot::Tail(unknown_block(&ast)),
        ExprSlot::Stmt(unknown_statement(&ast)),
        ExprSlot::Callee(unknown),
        ExprSlot::Operand(unknown),
        ExprSlot::Argument {
            call: unknown,
            index: 0,
        },
    ] {
        assert_eq!(
            ast.move_expr(literal, slot),
            Err(AstError::UnknownNode { node: slot.node() })
        );
    }

    // Rejected edits leave the store unchanged.
    assert_eq!(ast, before);
}

/// An expression ID that does not exist in `ast`: one allocated in a copy.
fn unknown_expr(ast: &Ast) -> ExprId {
    let mut copy = ast.clone();
    int(&mut copy, 0)
}

/// A block ID that does not exist in `ast`.
fn unknown_block(ast: &Ast) -> BlockId {
    let mut copy = ast.clone();
    copy.alloc_block(Block::new(None), provenance(0)).unwrap()
}

/// A statement ID that does not exist in `ast`.
fn unknown_statement(ast: &Ast) -> StmtId {
    let mut copy = ast.clone();
    let binding = copy
        .alloc_binding(backseat_ast::Binding::new(None), provenance(0))
        .unwrap();
    let initializer = int(&mut copy, 0);
    copy.alloc_stmt(
        Stmt::ComptimeLet {
            binding,
            initializer,
        },
        provenance(0),
    )
    .unwrap()
}

#[test]
fn allocation_rejects_children_that_already_have_a_parent() {
    let mut ast = program();
    let a = function(&ast, "a");
    let f = tail(&ast, a);
    let (callee, args) = call_parts(&ast, f);
    let a_function = ast.function(a).unwrap().clone();
    let params = a_function.params();
    let before = ast.clone();

    let attached = |node: NodeId| AstError::Attached { node };
    assert_eq!(
        ast.alloc_block(Block::new(Some(f)), provenance(0)),
        Err(attached(f.into()))
    );
    assert_eq!(
        ast.alloc_expr(Expr::Comptime { operand: callee }, provenance(0)),
        Err(attached(callee.into()))
    );
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee: args[0],
                args: ArgumentList::new(Vec::new(), provenance(0))
            },
            provenance(0)
        ),
        Err(attached(args[0].into()))
    );
    assert_eq!(
        ast.alloc_function(a_function.clone(), provenance(0)),
        Err(attached(params.into()))
    );
    // The building method is refused inside a transaction, so it is
    // checked after committing a copy.
    let mut committed = ast.clone();
    committed.commit().unwrap();
    assert_eq!(
        committed.add_function(file_module(&committed), a_function, provenance(0)),
        Err(attached(params.into()))
    );
    let b = function(&ast, "b");
    let statement = first_statement(&ast, b);
    let Some(Stmt::ComptimeLet { binding, .. }) = ast.stmt(statement).cloned() else {
        panic!()
    };
    assert_eq!(ast, before);

    // A detached child used twice in one node would get two parents.
    let literal = int(&mut ast, 1);
    let name = ast
        .alloc_expr(Expr::Name("f".into()), provenance(0))
        .unwrap();
    let before = ast.clone();
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee: name,
                args: ArgumentList::new(vec![literal, literal], provenance(0))
            },
            provenance(0)
        ),
        Err(attached(literal.into()))
    );
    assert_eq!(
        ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding,
                initializer: literal
            },
            provenance(0)
        ),
        Err(attached(binding.into()))
    );
    assert_eq!(ast, before);
}

#[test]
fn errors_and_slots_describe_themselves() {
    let expr = int(&mut single_file(provenance(0)), 0);
    let ast = program();
    let a = function(&ast, "a");
    let block = body(&ast, a);
    let b = function(&ast, "b");
    let statement = first_statement(&ast, b);

    let slots = [
        ExprSlot::Tail(block),
        ExprSlot::Stmt(statement),
        ExprSlot::Callee(expr),
        ExprSlot::Argument {
            call: expr,
            index: 1,
        },
        ExprSlot::Operand(expr),
    ];
    let shown: Vec<String> = slots.iter().map(ToString::to_string).collect();
    assert_eq!(
        shown,
        [
            format!("the tail of {block}"),
            format!("the expression of {statement}"),
            "the callee of expr0".to_owned(),
            "argument 1 of expr0".to_owned(),
            "the operand of expr0".to_owned(),
        ]
    );
    let mandatory: Vec<bool> = slots.iter().map(|slot| slot.is_mandatory()).collect();
    assert_eq!(mandatory, [false, true, true, false, true]);
    assert_eq!(ExprSlot::Tail(block).node(), block.into());
    assert_eq!(ExprSlot::Stmt(statement).node(), statement.into());

    let node = NodeId::Expr(expr);
    let slot = ExprSlot::Callee(expr);
    let messages: Vec<String> = [
        AstError::Attached { node },
        AstError::Detached { node },
        AstError::SlotRequired { slot },
        AstError::SlotOccupied { slot },
        AstError::NoSlot { slot },
        AstError::ContainsItself { node },
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(
        messages,
        [
            "expr0 already has a parent",
            "expr0 is detached",
            "the callee of expr0 cannot be left empty",
            "the callee of expr0 is occupied",
            "the callee of expr0 does not exist",
            "expr0 cannot be placed into its own subtree",
        ]
    );
}
