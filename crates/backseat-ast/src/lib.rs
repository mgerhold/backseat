//! The Backseat abstract syntax tree (AST): ID-based node storage, source
//! provenance and a debug dump.
//!
//! The AST is a program representation of its own, separate from the
//! immutable CST and transformable (architecture document §3.2). This crate
//! defines the nodes of the Milestone 1 subset (decision
//! 0005-milestone-1-grammar):
//!
//! - the file root, a list of function declarations;
//! - [`Function`]: name ([`Ident`]), [`ParamList`] (always empty in
//!   Milestone 1), return type and body;
//! - [`TypeExpr`]: a type name;
//! - [`Block`]: an optional tail expression;
//! - [`Expr`]: integer literal, name reference, call;
//! - error nodes ([`TypeExpr::Error`], [`Expr::Error`]) for parts of
//!   erroneous source that cannot be lowered, such as a malformed integer
//!   literal.
//!
//! Derived semantic information (what a name resolves to, types) is not
//! stored in the AST; semantic analysis keeps it separately, keyed by node
//! IDs (architecture document §6).
//!
//! # Storage
//!
//! An [`Ast`] value owns all nodes of one source file. Following Decision 5
//! (architecture document §7), storage is specialized, ECS-inspired and
//! ID-based, without a general ECS framework:
//!
//! - Each node kind has its own arena in the [`Ast`]. An arena stores the
//!   node data and, as a separate column, the [`Provenance`] of every node.
//!   Further per-node information can be added as further columns.
//! - Nodes refer to their children by typed ID, never by Rust reference.
//! - Nodes are allocated bottom-up: [`Ast::alloc_expr`],
//!   [`Ast::alloc_block`], [`Ast::alloc_type_expr`] and
//!   [`Ast::alloc_param_list`] allocate a node that is not yet attached to
//!   a parent, and [`Ast::add_function`] allocates a function declaration
//!   and appends it to the file root. Each allocation checks that the IDs
//!   the new node refers to exist, so the AST never contains dangling IDs.
//!   Since children exist before their parents, the AST is acyclic.
//! - After allocation, nodes change only through methods of the store, such
//!   as [`Ast::set_function_name`]. Read access returns shared references.
//!
//! Not enforced yet: that a node has at most one parent (allocating two
//! parents with the same child is not rejected) and that every allocated
//! node is attached. Removal, replacement and transactions are not
//! implemented; they are planned for Milestone 3 (architecture document
//! §14). The design leaves room for them: IDs are never reused, so removal
//! can mark a node as detached without invalidating other IDs, and edits
//! already go through the store, where a transaction mechanism can record or
//! isolate them.
//!
//! # ID scheme
//!
//! There is one ID type per node kind ([`FunctionId`], [`ParamListId`],
//! [`TypeExprId`], [`BlockId`], [`ExprId`]), plus [`NodeId`], which names a
//! node of any kind or the file root. An ID is the position of its node in
//! the arena of its kind, allocated densely from 0 in allocation order, so
//! allocation is deterministic and [`index`](ExprId::index) can key side
//! tables. Only the store creates IDs.
//!
//! - An ID is stable: renaming a function or otherwise editing a node keeps
//!   its ID, so IDs held elsewhere, such as in the file root, in parent
//!   nodes or in semantic side tables, still refer to the same node.
//! - An ID is meaningful only together with the [`Ast`] that allocated it.
//!   IDs do not contain the file, and using an ID with another AST names an
//!   unrelated node or none. Lookups return `None` and edits return
//!   [`AstError::UnknownNode`] for IDs that do not exist.
//! - IDs are stable within one AST value; they are not intended to stay
//!   the same across separate lowerings of edited source (architecture
//!   document §7).
//!
//! # Provenance
//!
//! Every node has a [`Provenance`], given at allocation and available
//! through [`Ast::provenance`] for every node kind and
//! [`Ast::root_provenance`] for the file root. Milestone 1 only has
//! [`Provenance::Source`] with the span of the node's source text. The name
//! of a function declaration is not a node of its own but an [`Ident`] with
//! its own provenance, because diagnostics point at it.
//!
//! # Integer literals
//!
//! The value of an integer literal is an [`IntValue`], an unbounded
//! non-negative integer. The AST does not check its range: whether
//! `2147483648` fits `I32` is decided by type checking. Malformed literals
//! have no value; lowering turns them into [`Expr::Error`].
//!
//! # Dump format
//!
//! [`Ast::dump`] produces a deterministic text for debugging and snapshot
//! tests. The first line is the file root. Below it, each node of the
//! function declarations is one line, indented by two spaces per level:
//! `<role>: <id> <details> @ <start>..<end>`. The role is the node's place
//! in its parent (`function`, `name`, `params`, `return type`, `body`,
//! `tail`, `callee`, `argument`), the details show the node's kind and data
//! (`int 42`, `name "answer"`, `call`, `error`), and the byte range is the
//! node's source span. The file ID is shown only on the root line and for
//! spans in a different file. A block without a tail expression has no
//! child line; a missing name is shown as `<missing>`.
//!
//! The reference program
//!
//! ```text
//! function answer() ~> I32 {
//!     42
//! }
//!
//! function main() ~> I32 {
//!     answer()
//! }
//! ```
//!
//! is represented by this AST:
//!
//! ```
//! use backseat_ast::{Ast, Block, Expr, Function, Ident, IntValue, ParamList, Provenance, TypeExpr};
//! use backseat_base::{SourceMap, Span, TextRange, TextSize};
//!
//! let text = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";
//! let mut sources = SourceMap::new();
//! let file = sources.add("answer.bs", text)?;
//! let source = |start: u32, end: u32| {
//!     Provenance::Source(Span::new(file, TextRange::new(TextSize::new(start), TextSize::new(end))))
//! };
//!
//! let mut ast = Ast::new(source(0, 77));
//!
//! let params = ast.alloc_param_list(ParamList::new(), source(15, 17))?;
//! let return_type = ast.alloc_type_expr(TypeExpr::Name("I32".into()), source(21, 24))?;
//! let tail = ast.alloc_expr(Expr::IntLiteral(IntValue::from(42)), source(31, 33))?;
//! let body = ast.alloc_block(Block::new(Some(tail)), source(25, 35))?;
//! let name = Ident::new("answer", source(9, 15));
//! ast.add_function(Function::new(Some(name), params, return_type, body), source(0, 35))?;
//!
//! let params = ast.alloc_param_list(ParamList::new(), source(50, 52))?;
//! let return_type = ast.alloc_type_expr(TypeExpr::Name("I32".into()), source(56, 59))?;
//! let callee = ast.alloc_expr(Expr::Name("answer".into()), source(66, 72))?;
//! let tail = ast.alloc_expr(Expr::Call { callee, args: Vec::new() }, source(66, 74))?;
//! let body = ast.alloc_block(Block::new(Some(tail)), source(60, 76))?;
//! let name = Ident::new("main", source(46, 50));
//! ast.add_function(Function::new(Some(name), params, return_type, body), source(37, 76))?;
//!
//! assert_eq!(
//!     ast.dump(),
//!     r#"file @ file #0 0..77
//!   function: fn0 @ 0..35
//!     name: "answer" @ 9..15
//!     params: params0 @ 15..17
//!     return type: type0 name "I32" @ 21..24
//!     body: block0 @ 25..35
//!       tail: expr0 int 42 @ 31..33
//!   function: fn1 @ 37..76
//!     name: "main" @ 46..50
//!     params: params1 @ 50..52
//!     return type: type1 name "I32" @ 56..59
//!     body: block1 @ 60..76
//!       tail: expr2 call @ 66..74
//!         callee: expr1 name "answer" @ 66..72
//! "#
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod ast;
mod dump;
mod id;
mod int_value;
mod node;
mod provenance;

pub use ast::{Ast, AstError};
pub use id::{BlockId, ExprId, FunctionId, NodeId, NodeKind, ParamListId, TypeExprId};
pub use int_value::{IntValue, ParseIntValueError};
pub use node::{Block, Expr, Function, Ident, ParamList, TypeExpr};
pub use provenance::Provenance;
