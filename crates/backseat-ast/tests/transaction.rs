//! Tests of the transactions of the AST store (decision 0014, §2): begin,
//! commit and rollback; the transaction requirement of every edit; the
//! declarations returned by a rollback; and generated sequences of edits
//! whose rollback restores the store exactly. Both kinds of declarations,
//! functions and compile-time blocks, and expression statements take part.
#![cfg(test)]

use backseat_ast::{
    ArgumentList, Ast, AstError, Block, BlockId, ComptimeBlock, ComptimeBlockId, DeclId,
    DeclPosition, Expr, ExprId, ExprSlot, Function, FunctionId, Ident, IntValue, NodeId, ParamList,
    Provenance, RolledBack, Stmt, StmtId, TypeExpr, lower,
};
use backseat_base::{LineIndex, SourceMap, Span, TextRange, TextSize};

/// A file with calls with arguments, a compile-time block with expression
/// statements, the unit literal and a token-sequence literal, a
/// `comptime let`, a compile-time expression and a body without a tail.
const PROGRAM: &str = "function a() ~> I32 { f(1, g(2, 3)) }\n\
comptime { h(unit); `{ y }`; k() }\n\
function b() ~> I32 { comptime let x = g(4); comptime h(x, 5) }\n\
function c() ~> I32 { }\n\
function d() ~> I32 { k() }\n";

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

/// Some provenance for nodes built by the tests; `offset` distinguishes
/// the provenance of different nodes.
fn provenance(offset: u32) -> Provenance {
    let mut sources = SourceMap::new();
    let file = sources.add("generated.bs", "").unwrap();
    Provenance::Source(Span::new(
        file,
        TextRange::new(TextSize::new(offset), TextSize::new(offset)),
    ))
}

/// The IDs of the function declarations of the file root, in order.
fn roots(ast: &Ast) -> Vec<FunctionId> {
    ast.functions().map(|(id, _)| id).collect()
}

/// The declarations of the file root, in order.
fn decls(ast: &Ast) -> Vec<DeclId> {
    ast.decls().collect()
}

/// The compile-time blocks of the file root, in order.
fn blocks(ast: &Ast) -> Vec<ComptimeBlockId> {
    ast.comptime_blocks().map(|(id, _)| id).collect()
}

/// The tail expression of a function's body.
fn tail(ast: &Ast, function: FunctionId) -> ExprId {
    let body = ast.function(function).unwrap().body();
    ast.block(body).unwrap().tail().unwrap()
}

/// Allocates a detached function `name() ~> I32 { value }`.
fn alloc_function(ast: &mut Ast, name: &str, value: u32) -> FunctionId {
    let params = ast
        .alloc_param_list(ParamList::new(), provenance(value))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(value))
        .unwrap();
    let literal = int(ast, value);
    let body = ast
        .alloc_block(Block::new(Some(literal)), provenance(value))
        .unwrap();
    ast.alloc_function(
        Function::new(
            Some(Ident::new(name, provenance(value))),
            params,
            return_type,
            body,
        ),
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

/// Allocates a detached integer literal.
fn int(ast: &mut Ast, value: u32) -> ExprId {
    ast.alloc_expr(
        Expr::IntLiteral(IntValue::from(u64::from(value))),
        provenance(value),
    )
    .unwrap()
}

/// Allocates a detached call `name(arguments)`.
fn call(ast: &mut Ast, name: &str, arguments: Vec<ExprId>) -> ExprId {
    let callee = ast
        .alloc_expr(Expr::Name(name.into()), provenance(0))
        .unwrap();
    ast.alloc_expr(
        Expr::Call {
            callee,
            args: ArgumentList::new(arguments, provenance(0)),
        },
        provenance(0),
    )
    .unwrap()
}

// Begin, commit and the transaction requirement.

#[test]
fn lowering_builds_an_ast_without_a_transaction() {
    let ast = program();
    assert!(!ast.in_transaction());
    assert!(!Ast::new(provenance(0)).in_transaction());
}

#[test]
fn begin_starts_and_commit_ends_a_transaction() {
    let mut ast = program();
    ast.begin().unwrap();
    assert!(ast.in_transaction());
    ast.commit().unwrap();
    assert!(!ast.in_transaction());
    ast.begin().unwrap();
    assert!(ast.in_transaction());
}

#[test]
fn a_second_begin_is_rejected_and_changes_nothing() {
    let mut ast = program();
    ast.begin().unwrap();
    let a = roots(&ast)[0];
    ast.rename_function(a, None).unwrap();
    let before = ast.clone();

    assert_eq!(ast.begin(), Err(AstError::TransactionActive));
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
    ast.begin().unwrap();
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
        ast.insert_decl(detached.into(), DeclPosition::End),
        ast.insert_decl(detached_block.into(), DeclPosition::End),
        ast.remove_decl(a.into()),
        ast.remove_decl(block.into()),
        ast.replace_decl(a.into(), detached.into()),
        ast.replace_decl(block.into(), detached_block.into()),
        ast.rename_function(a, None),
        ast.move_decl(a.into(), DeclPosition::End),
        ast.move_decl(block.into(), DeclPosition::End),
        ast.replace_expr(a_tail, literal),
        ast.move_expr(literal, ExprSlot::Tail(b_body)),
    ];
    for result in results {
        assert_eq!(result, Err(AstError::NoTransaction));
    }
    assert_eq!(ast, before);

    // The same edits succeed inside a transaction.
    ast.begin().unwrap();
    ast.rename_function(a, None).unwrap();
    ast.insert_decl(detached.into(), DeclPosition::End).unwrap();
}

#[test]
fn the_transaction_requirement_is_checked_before_other_preconditions() {
    let mut ast = program();
    let a = roots(&ast)[0];
    // The edit would also be rejected as attached.
    assert_eq!(
        ast.insert_decl(a.into(), DeclPosition::End),
        Err(AstError::NoTransaction)
    );
}

#[test]
fn allocation_works_inside_a_transaction_but_the_building_methods_are_refused() {
    let mut ast = program();
    ast.begin().unwrap();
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
        ast.add_function(built.clone(), provenance(0)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before);

    let block = alloc_block(&mut ast, "new", 2);
    assert_eq!(ast.parent(block), None);
    let body = ast.alloc_block(Block::new(None), provenance(0)).unwrap();
    let before = ast.clone();
    assert_eq!(
        ast.add_comptime_block(ComptimeBlock::new(body), provenance(0)),
        Err(AstError::TransactionActive)
    );
    assert_eq!(ast, before);

    // Outside the transaction the building methods work again.
    ast.commit().unwrap();
    let added = ast.add_function(built, provenance(0)).unwrap();
    assert_eq!(roots(&ast).last(), Some(&added));
    let added = ast
        .add_comptime_block(ComptimeBlock::new(body), provenance(0))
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
        ast.move_decl(f.a.into(), DeclPosition::End)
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
    let [a, b, c, d] = roots(&ast)[..] else {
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
        ast.begin().unwrap();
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
        expected.begin().unwrap();
        edit(&mut expected, fixture).unwrap();
        expected.commit().unwrap();

        ast.begin().unwrap();
        edit(&mut ast, fixture).unwrap();
        ast.commit().unwrap();
        assert_eq!(ast, expected, "{name}");
        assert!(!ast.in_transaction());
    }
}

#[test]
fn a_rollback_keeps_the_edits_of_earlier_committed_transactions() {
    let (mut ast, fixture) = fixture();
    ast.begin().unwrap();
    ast.insert_decl(fixture.new.into(), DeclPosition::End)
        .unwrap();
    ast.commit().unwrap();
    let committed = ast.clone();

    ast.begin().unwrap();
    ast.remove_decl(fixture.new.into()).unwrap();
    ast.move_decl(fixture.a.into(), DeclPosition::End).unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(ast, committed);
    assert_eq!(rolled_back, RolledBack { detached: vec![] });
    assert_eq!(roots(&ast).last(), Some(&fixture.new));
}

// The declarations that a rollback detaches.

#[test]
fn rollback_returns_the_declarations_the_transaction_attached() {
    let (mut ast, fixture) = fixture();
    let before = ast.clone();
    ast.begin().unwrap();
    // A declaration allocated inside the transaction, inserted first.
    let inner = alloc_function(&mut ast, "inner", 3);
    ast.insert_decl(inner.into(), DeclPosition::End).unwrap();
    // One allocated before, replacing `b`.
    ast.replace_decl(fixture.b.into(), fixture.new.into())
        .unwrap();
    // One inserted and removed again: not attached at the rollback.
    let gone = alloc_function(&mut ast, "gone", 4);
    ast.insert_decl(gone.into(), DeclPosition::End).unwrap();
    ast.remove_decl(gone.into()).unwrap();
    // A declaration of the file root moved by the transaction stays.
    ast.move_decl(fixture.a.into(), DeclPosition::End).unwrap();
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
    ast.begin().unwrap();
    ast.insert_decl(inner.into(), DeclPosition::End).unwrap();
    ast.commit().unwrap();
    assert_eq!(roots(&ast).last(), Some(&inner));
}

#[test]
fn ids_are_not_reused_after_a_rollback() {
    let mut ast = program();
    ast.begin().unwrap();
    let first = int(&mut ast, 1);
    ast.roll_back().unwrap();
    let second = int(&mut ast, 2);
    assert_ne!(first, second);
    assert_eq!(
        ast.expr(first),
        Some(&Expr::IntLiteral(IntValue::from(1_u64)))
    );
}

#[test]
fn an_allocation_keeps_an_adopted_older_node_after_a_rollback() {
    let mut ast = program();
    let older = int(&mut ast, 1);
    ast.begin().unwrap();
    let new_call = call(&mut ast, "f", vec![older]);
    assert_eq!(ast.parent(older), Some(new_call.into()));
    ast.roll_back().unwrap();
    // Allocation is not undone: the new call still refers to `older`.
    assert_eq!(ast.parent(older), Some(new_call.into()));
    assert_eq!(ast.parent(new_call), None);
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

/// The declaration and expression IDs that a generated test knows: every
/// node of the store lies in the subtree of one of them.
#[derive(Clone, Default)]
struct Known {
    /// Every declaration: function or compile-time block.
    decls: Vec<DeclId>,
    /// Expressions seen so far, so that detached expression subtrees stay
    /// known; the others are found by walking.
    exprs: Vec<ExprId>,
}

impl Known {
    /// The declarations of a freshly lowered `ast`, which contain all its
    /// nodes.
    fn of(ast: &Ast) -> Self {
        Self {
            decls: decls(ast),
            exprs: Vec::new(),
        }
    }

    /// Every known function.
    fn functions(&self) -> Vec<FunctionId> {
        self.decls
            .iter()
            .filter_map(|&decl| match decl {
                DeclId::Function(id) => Some(id),
                DeclId::ComptimeBlock(_) => None,
            })
            .collect()
    }

    /// Every statement in the subtrees of the known nodes.
    fn stmts(&self, ast: &Ast) -> Vec<StmtId> {
        self.nodes(ast)
            .into_iter()
            .filter_map(|node| match node {
                NodeId::Stmt(id) => Some(id),
                NodeId::Root
                | NodeId::Function(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::ParamList(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Expr(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every node in the subtrees of the known nodes, without duplicates.
    fn nodes(&self, ast: &Ast) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        let mut stack: Vec<NodeId> = self
            .decls
            .iter()
            .map(|&id| id.into())
            .chain(self.exprs.iter().map(|&id| id.into()))
            .collect();
        while let Some(node) = stack.pop() {
            if nodes.contains(&node) {
                continue;
            }
            nodes.push(node);
            stack.extend(children(ast, node));
        }
        nodes.sort();
        nodes
    }

    /// Every expression in the subtrees of the known nodes.
    fn all_exprs(&self, ast: &Ast) -> Vec<ExprId> {
        self.nodes(ast)
            .into_iter()
            .filter_map(|node| match node {
                NodeId::Expr(id) => Some(id),
                NodeId::Root
                | NodeId::Function(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::ParamList(_)
                | NodeId::TypeExpr(_)
                | NodeId::Block(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }

    /// Every block in the subtrees of the known nodes.
    fn blocks(&self, ast: &Ast) -> Vec<BlockId> {
        self.nodes(ast)
            .into_iter()
            .filter_map(|node| match node {
                NodeId::Block(id) => Some(id),
                NodeId::Root
                | NodeId::Function(_)
                | NodeId::ComptimeBlock(_)
                | NodeId::ParamList(_)
                | NodeId::TypeExpr(_)
                | NodeId::Expr(_)
                | NodeId::Stmt(_)
                | NodeId::Binding(_) => None,
            })
            .collect()
    }
}

/// The children of a node.
fn children(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    match node {
        NodeId::Function(id) => {
            let function = ast.function(id).unwrap();
            vec![
                function.params().into(),
                function.return_type().into(),
                function.body().into(),
            ]
        }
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
            Expr::IntLiteral(_)
            | Expr::Name(_)
            | Expr::Unit
            | Expr::TokenSequence(_)
            | Expr::Error => Vec::new(),
        },
        NodeId::Root | NodeId::ParamList(_) | NodeId::TypeExpr(_) | NodeId::Binding(_) => {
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
                NodeId::ComptimeBlock(id) => format!("{:?}", ast.comptime_block(id)),
                NodeId::ParamList(id) => format!("{:?}", ast.param_list(id)),
                NodeId::TypeExpr(id) => format!("{:?}", ast.type_expr(id)),
                NodeId::Block(id) => format!("{:?}", ast.block(id)),
                NodeId::Expr(id) => format!("{:?}", ast.expr(id)),
                NodeId::Stmt(id) => format!("{:?}", ast.stmt(id)),
                NodeId::Binding(id) => format!("{:?}", ast.binding(id)),
                NodeId::Root => String::new(),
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

/// The kinds of generated steps, for counting the successful edits.
const STEP_KINDS: [&str; 11] = [
    "allocate a function",
    "insert_decl",
    "remove_decl",
    "replace_decl",
    "rename_function",
    "move_decl",
    "replace_expr",
    "move_expr",
    "allocate a call",
    "allocate a block",
    "replace the expression of a statement",
];

/// Performs one random step on `ast` with arguments drawn from the known
/// nodes; the edit may be rejected. Allocations only adopt nodes that they
/// allocate themselves. Returns the index of the step's kind in
/// [`STEP_KINDS`] and whether it succeeded.
fn random_step(ast: &mut Ast, known: &mut Known, rng: &mut Rng) -> (usize, bool) {
    let kind = rng.below(STEP_KINDS.len());
    let decls = known.decls.clone();
    let functions = known.functions();
    let exprs = known.all_exprs(ast);
    // Remember every expression, so that one detached by this step stays
    // known.
    for &expr in &exprs {
        if !known.exprs.contains(&expr) {
            known.exprs.push(expr);
        }
    }
    let position = |rng: &mut Rng| match rng.below(3) {
        0 => DeclPosition::Before(rng.pick(&decls)),
        1 => DeclPosition::After(rng.pick(&decls)),
        _ => DeclPosition::End,
    };
    let result = match kind {
        0 => {
            let value = u32::try_from(rng.below(100)).unwrap();
            let function = alloc_function(ast, "generated", value);
            known.decls.push(function.into());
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
        7 => {
            let node = rng.pick(&exprs);
            let index = u32::try_from(rng.below(4)).unwrap();
            let slot = match rng.below(5) {
                0 => ExprSlot::Tail(rng.pick(&known.blocks(ast))),
                1 => ExprSlot::Argument { call: node, index },
                2 => ExprSlot::Callee(node),
                3 => ExprSlot::Operand(node),
                _ => ExprSlot::Argument {
                    call: node,
                    index: 0,
                },
            };
            ast.move_expr(rng.pick(&exprs), slot)
        }
        8 => {
            let argument = int(ast, 0);
            let new_call = call(ast, "generated", vec![argument]);
            known.exprs.push(new_call);
            Ok(())
        }
        9 => {
            let value = u32::try_from(rng.below(100)).unwrap();
            let block = alloc_block(ast, "generated", value);
            known.decls.push(block.into());
            Ok(())
        }
        _ => {
            let statement = rng.pick(&known.stmts(ast));
            let expr = ast.stmt(statement).unwrap().expr();
            ast.replace_expr(expr, rng.pick(&exprs))
        }
    };
    (kind, result.is_ok())
}

#[test]
fn rollback_of_generated_edit_sequences_restores_the_store() {
    let mut successes = [0_usize; STEP_KINDS.len()];
    let mut rollbacks = 0;
    let mut detached = 0;
    for seed in 0..300 {
        let mut rng = Rng(seed);
        let mut ast = program();
        let mut known = Known::of(&ast);
        // Several transactions in a row, so that later ones start from an
        // edited store with detached nodes.
        for _ in 0..4 {
            let nodes = known.nodes(&ast);
            let before = snapshot(&ast, &nodes);
            let dumped = dump(&ast);
            ast.begin().unwrap();
            for _ in 0..=rng.below(12) {
                let (kind, succeeded) = random_step(&mut ast, &mut known, &mut rng);
                successes[kind] += usize::from(succeeded);
            }
            let attached = decls(&ast);
            if rng.below(2) == 0 {
                let before_commit = snapshot(&ast, &known.nodes(&ast));
                ast.commit().unwrap();
                assert_eq!(snapshot(&ast, &known.nodes(&ast)), before_commit);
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
