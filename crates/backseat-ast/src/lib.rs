//! The Backseat abstract syntax tree (AST): ID-based node storage with
//! edits, source provenance and a debug dump.
//!
//! The AST is a program representation of its own, separate from the
//! immutable CST and transformable (architecture document §3.2). This crate
//! defines the nodes of the Milestone 1 subset (decision
//! 0005-milestone-1-grammar), of the compile-time syntax of Milestone 2
//! (decision 0009-compile-time-expressions), of the syntax of Milestone 3a
//! (decisions 0013-compile-time-blocks and 0016-token-sequences-and-inject),
//! of Milestone 3a.1 (decision 0017-first-output-slice), of Milestone 3b
//! (decisions 0020-classes-and-type-values, 0021-reflection and
//! 0022-factories-and-identity) and the modules and initializations of
//! Milestone 3c (decisions 0025-modules-imports-and-the-scheduler and
//! 0026-initialization-hooks-and-edit-ownership), and the grammar
//! declarations of Milestone 4 (decisions 0032-operator-syntax and
//! 0033-core-library-and-prelude):
//!
//! - one **module root** per module of the program ([`ModuleId`]), with
//!   the module's path ([`ModulePath`](backseat_base::ModulePath)), the
//!   provenance of its file, its imports, its initializations and a list of
//!   declarations
//!   ([`DeclId`]): function declarations, extern declarations, class
//!   declarations and compile-time blocks, in source order; a single file
//!   is the one module whose path is empty;
//! - [`Import`]: an import `import a::b::Name;` with its segments, whether
//!   it stands after a declaration and whether it is erroneous, or an
//!   operator import `import digits::operator <>;` with its module's
//!   segments and its [symbol](Import::operator);
//! - [`OperatorDecl`] ([`OperatorId`]) and [`PrecedenceDecl`]
//!   ([`PrecedenceId`]): the operator and precedence declarations of a
//!   module root, not declarations of its [`DeclId`] list; and
//!   [`PreludeDirective`], the module's `prelude = false;`, if any;
//! - [`Init`]: the initialization `init { … }` of a module ([`InitId`],
//!   not a declaration), with the span of its `init` keyword, its body, a
//!   [`Block`] like that of a compile-time block, and whether it is a
//!   duplicate, a second one of its module;
//! - [`Function`]: name ([`Ident`]), [`ParamList`], return type and body,
//!   and the span of its `export`, if any;
//! - [`ExternFunction`]: an extern declaration
//!   `unsafe extern function name(parameters) ~> Type;` with its name,
//!   [`ParamList`], return type, the span of its `unsafe` and the span of
//!   its `export`, if any, without a body;
//! - [`ParamList`]: the [`Param`]s of a function or an extern declaration,
//!   each a name ([`Ident`]) and a type;
//! - [`ComptimeBlock`]: a compile-time block `comptime { … }` among the
//!   declarations or the members of a class, an unnamed declaration with
//!   its body;
//! - [`Class`]: a class declaration `class Name { members }` (with the span
//!   of its `export`, if any) or an anonymous class `class { members }`,
//!   which share the node kind and the IDs of [`ClassId`]; its members ([`MemberId`]) are [`Field`]s, static
//!   [`Function`]s and [`ComptimeBlock`]s in member order;
//! - [`Field`]: a field `name: Type;` with its name ([`Ident`]) and its type
//!   position;
//! - [`Attribute`]: an attribute `[[path]]` before a class, a function, an
//!   extern declaration or a field (decision 0036, §7), with the names of
//!   its path ([`Ident`]s), whether its first segment is `intrinsic`, and
//!   the span of its arguments, if any; these declarations hold their
//!   attributes in written order, also across `export`, as their first
//!   children. A malformed attribute is no node;
//! - [`TypeExpr`]: a type position: a type name ([`TypeExpr::Name`]) or an
//!   expression ([`TypeExpr::Expr`]), a call such as `Box(I32)`, a path
//!   such as `Outer(I32)::Make()` or an anonymous class;
//! - [`Block`]: statements in source order and an optional tail
//!   expression, the body of a function, of a compile-time block or of an
//!   unsafe block;
//! - [`Stmt`]: the statement `comptime let` ([`Stmt::ComptimeLet`]) with its
//!   [`Binding`] and initializer, and the expression statement
//!   ([`Stmt::Expr`]);
//! - [`Binding`]: the name ([`Ident`]) that a `comptime let` binds, a node of
//!   its own so that semantic analysis can refer to it by ID;
//! - [`Expr`]: integer literal, name reference, call, compile-time
//!   expression ([`Expr::Comptime`]), the unsafe block ([`Expr::Unsafe`],
//!   whose contents are a [`Block`]), the unit literal ([`Expr::Unit`]) and
//!   the token-sequence literal ([`Expr::TokenSequence`]), whose
//!   [`TokenSequence`] keeps its tokens unparsed, each a [`Token`] with its
//!   kind, text and span, and lists its splices `$(expression)`, each a
//!   [`Splice`] with its expression, and its marked paths `#a::b`, each a
//!   [`MarkedPath`] with its names (decision 0035, §2), the path `left::name`
//!   ([`Expr::Path`], whose left side is a type position of its own),
//!   the anonymous class expression ([`Expr::Class`]), grouping
//!   parentheses ([`Expr::Group`], whose inner expression semantic analysis
//!   treats as the group itself, see [`Ast::ungrouped`]) and the unresolved
//!   operator application ([`Expr::Operator`] with its symbol, fixity and
//!   operands, decision 0032, §11 and §12);
//! - error nodes ([`TypeExpr::Error`], [`Expr::Error`]) for parts of
//!   erroneous source that cannot be lowered, such as a malformed integer
//!   literal.
//!
//! Derived semantic information (what a name resolves to, types) is not
//! stored in the AST; semantic analysis keeps it separately, keyed by node
//! IDs (architecture document §6).
//!
//! [`lower`](lower()) builds the AST of a source file from its CST, and
//! [`lower_project`] the AST of the modules of a project (see
//! [Lowering](#lowering)).
//!
//! # Storage
//!
//! An [`Ast`] value owns all nodes of one program: **one store for all
//! modules**, with one root per module (decision 0025, §11), so that IDs
//! are unique across modules and the keys of the creation log (decision
//! 0022, §7) and of provenance stay valid. [`Ast::new`] creates a store
//! without modules, and [`Ast::add_module`] adds a module root with its
//! path and the provenance of its file. [`Ast::modules`] lists the modules
//! in **module-path order** (decision 0025, §13), whatever the order of
//! their creation; [`Ast::module_path`] and [`Ast::module_by_path`] map
//! between a module and its path, and [`Ast::module_of`] finds the module
//! of any attached node. The accessors of a root take its module:
//! [`Ast::imports`], [`Ast::inits`], [`Ast::decls`], [`Ast::functions`],
//! [`Ast::extern_functions`], [`Ast::classes`], [`Ast::comptime_blocks`],
//! and [`Ast::provenance`] of the module for the root's provenance.
//! Following Decision 5
//! (architecture document §7), storage is specialized, ECS-inspired and
//! ID-based, without a general ECS framework:
//!
//! - Each node kind has its own arena in the [`Ast`]. An arena stores the
//!   node data and, as separate columns, the [`Provenance`] and the parent
//!   of every node. Further per-node information can be added as further
//!   columns.
//! - Nodes refer to their children by typed ID, never by Rust reference.
//! - Nodes are allocated bottom-up: [`Ast::alloc_expr`],
//!   [`Ast::alloc_binding`], [`Ast::alloc_stmt`], [`Ast::alloc_block`],
//!   [`Ast::alloc_type_expr`], [`Ast::alloc_param`],
//!   [`Ast::alloc_param_list`], [`Ast::alloc_function`],
//!   [`Ast::alloc_extern_function`], [`Ast::alloc_comptime_block`],
//!   [`Ast::alloc_field`] and [`Ast::alloc_class`] allocate a node that is
//!   not yet attached to a parent (**detached**), and [`Ast::add_import`],
//!   [`Ast::add_init`], [`Ast::add_function`], [`Ast::add_extern_function`],
//!   [`Ast::add_comptime_block`] and [`Ast::add_class`], the building
//!   methods that lowering uses, allocate an import, an initialization or a
//!   declaration and append it to the root of the module they name. Each allocation checks
//!   that the IDs the new node refers to exist, so the AST never contains
//!   dangling IDs.
//! - **Every node has at most one parent**, recorded in the parent column
//!   and returned by [`Ast::parent`]: the module root for an import, an
//!   initialization and an attached declaration, the referring node for every other attached
//!   node, none for a detached node and a module root. An allocation whose children already have a
//!   parent, or that names a child twice, fails with [`AstError::Attached`].
//!   Since children exist before their parents and edits refuse to place a
//!   node into its own subtree, the AST is acyclic.
//! - After allocation, nodes change only through the [edits](#edits) of
//!   the store, inside a [transaction](#transactions). Read access returns
//!   shared references.
//!
//! Not enforced: that every allocated node is attached; detached nodes are
//! allowed and are not part of the program.
//!
//! # Edits
//!
//! The store edits **declarations** of the module roots (identified by
//! [`DeclId`]: functions, extern declarations, classes and compile-time
//! blocks) and
//! **expression subtrees** (decision 0014-transactions-and-compile-time-blocks,
//! §1). Compile-time blocks have no name, so only functions and extern
//! declarations are renamed. Imports, statements, bindings, blocks, parameter lists,
//! parameters, type positions, fields and the members of a class have no
//! edits of their own; the body of an unsafe block is a [`Block`] whose
//! tail is a slot like that of any block, while the unsafe block itself has
//! no expression slots. The expression of a type position
//! ([`ExprSlot::TypeExpr`]) and the expression of a splice
//! ([`ExprSlot::Splice`]) are mandatory slots: they can be replaced, but
//! not left or targeted by a move. A path's left side and an anonymous
//! class expression's class are not expression slots.
//!
//! | Method | Effect |
//! | --- | --- |
//! | [`Ast::insert_decl`] | attaches a detached declaration at a [`DeclPosition`] of a module root |
//! | [`Ast::insert_member`] | attaches a detached member to a class, first or after one of its members |
//! | [`Ast::remove_decl`] | detaches a declaration from its module root |
//! | [`Ast::replace_decl`] | puts a detached declaration in the place of an attached one in its module root; the attached one is detached |
//! | [`Ast::rename_function`] | replaces the name of a function |
//! | [`Ast::rename_extern_function`] | replaces the name of an extern declaration |
//! | [`Ast::move_decl`] | moves an attached declaration within its module root |
//! | [`Ast::replace_expr`] | puts a detached expression in the [`ExprSlot`] of an attached one, which is detached with its subtree |
//! | [`Ast::move_expr`] | moves an expression with its subtree into an open slot: a block's absent tail or a new argument |
//!
//! **Modules.** Every edit of a declaration names its module: a
//! [`DeclPosition`] is a position in one module root, the root of its
//! anchor for [`DeclPosition::Before`] and [`DeclPosition::After`] and the
//! given module for [`DeclPosition::End`], and a removal or replacement
//! happens in the root of the declaration. A detached declaration belongs to
//! no root until it is inserted, into any module; [`Ast::move_decl`] moves
//! a declaration within its module only ([`AstError::OtherModule`]), so a
//! declaration changes its module only by a removal and an insertion.
//! Injected declarations are inserted into the module of the injecting
//! unit, which the caller names by the position.
//!
//! **Identity.** Rename and move keep the ID of the node and of every node
//! in its subtree. A replacement is a different node with its own ID.
//! Removal and replacement **detach** the original: it stays in the store
//! with its ID, its provenance and its whole subtree, without a parent, and
//! can be inspected through the getters, inserted or moved again (a remove
//! followed by an insert keeps the identity) or stay detached. A detached
//! node is not reachable from a module root: [`Ast::decls`],
//! [`Ast::functions`], [`Ast::extern_functions`], [`Ast::comptime_blocks`]
//! and the [dump](Ast::dump) do not show it. Edits do not change provenance.
//!
//! **Preconditions.** Each violated precondition is an [`AstError`], and a
//! rejected edit changes nothing: [`AstError::NoTransaction`] for an edit
//! outside a [transaction](#transactions), [`AstError::UnknownNode`] for an ID that
//! does not exist (also a module of [`DeclPosition::End`]),
//! [`AstError::Attached`] for a node that must be detached
//! (the argument of an insert, a replacement), [`AstError::Detached`] for a
//! node that must be attached to a module root (the argument of a remove or
//! of a declaration move, an anchor of a position, a replaced node),
//! [`AstError::OtherModule`] for a declaration move into another module,
//! [`AstError::SlotRequired`] for a move that would leave a mandatory slot
//! (callee, operand, the expression of a `comptime let`, an expression
//! statement, a type position or a splice) empty,
//! [`AstError::SlotOccupied`] for a target slot that is not open,
//! [`AstError::NoSlot`] for a slot that its node does not have, and
//! [`AstError::ContainsItself`] for an edit that would place a node into
//! its own subtree.
//!
//! ```
//! use backseat_ast::{DeclPosition, Ident, lower};
//! use backseat_base::SourceMap;
//!
//! let text = "function a() ~> I32 { 1 }\nfunction b() ~> I32 { 2 }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let mut ast = lower(&backseat_syntax::parse(file, text)?)?;
//! // A single file is the one module of its store.
//! let module = ast.modules().next().ok_or("no module")?;
//! let ids: Vec<_> = ast.functions(module).map(|(id, _)| id).collect();
//! let (a, b) = (ids[0], ids[1]);
//!
//! // Edits require a transaction.
//! ast.begin(module)?;
//!
//! // Rename and move keep the ID.
//! let name = ast.function(a).and_then(|function| function.name()).cloned();
//! ast.rename_function(a, name.map(|name| Ident::new("first", name.provenance().clone())))?;
//! ast.move_decl(a.into(), DeclPosition::After(b.into()))?;
//! assert_eq!(ast.functions(module).map(|(id, _)| id).collect::<Vec<_>>(), [b, a]);
//!
//! // A removed declaration stays in the store, detached.
//! ast.remove_decl(b.into())?;
//! assert_eq!(ast.functions(module).count(), 1);
//! assert_eq!(ast.parent(b), None);
//! assert!(ast.function(b).is_some());
//! ast.commit()?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Transactions
//!
//! Every edit happens inside a **transaction** (decision
//! 0014-transactions-and-compile-time-blocks, §2), the AST side of a
//! compile-time block. The store keeps an undo journal:
//!
//! | Method | Effect |
//! | --- | --- |
//! | [`Ast::begin`] | starts a transaction of a module with an empty journal |
//! | [`Ast::commit`] | ends the innermost one and keeps its edits |
//! | [`Ast::roll_back`] | ends the innermost one and undoes its edits, latest first; returns [`RolledBack`] |
//! | [`Ast::in_transaction`] | whether a transaction is active |
//! | [`Ast::transaction_modules`] | the modules of the open transactions |
//!
//! - **What is journaled:** every successful edit, as what is needed to
//!   invert it: the module and the index of a declaration inserted into,
//!   removed from, replaced in or moved within a module root, the old name of a renamed
//!   function or extern declaration, and the slot and old occupant of an expression edit,
//!   together with the parent links involved. A rejected edit changes
//!   nothing and records nothing.
//! - **Not journaled:** allocations, which only append to the arenas, and
//!   provenance, which never changes. The `alloc_*` methods work with or
//!   without a transaction. Inside a transaction, an allocation may only
//!   adopt children allocated in the same transaction: adopting a node
//!   that existed before [`Ast::begin`], such as an older detached
//!   expression, fails with [`AstError::AdoptsOlderNode`] and changes
//!   nothing. Such a node can still be attached by an edit, which is
//!   journaled.
//! - **Rollback** restores every module root and every node that existed
//!   before [`Ast::begin`] exactly: its data, its parent and its
//!   provenance. Nodes allocated in the transaction **stay in the store** with their
//!   IDs, because IDs are never reused. The declarations that the
//!   transaction had attached to a module root and that the rollback
//!   detaches are returned in [`RolledBack::detached`], by module in
//!   module-path order and in their order in each root; they keep their subtrees and provenance and can be inspected
//!   through the getters, but [`Ast::decls`] and the dump no longer show
//!   them.
//! - **One transaction per module** (decision
//!   0025-modules-imports-and-the-scheduler, §14): [`Ast::begin`] for a
//!   module whose transaction is open fails with
//!   [`AstError::TransactionActive`]. Transactions of different modules
//!   nest: the one begun last is the innermost, which records the edits
//!   and which [`Ast::commit`] and [`Ast::roll_back`] end, so it ends
//!   before the one it was begun in. A rollback keeps the edits of the
//!   transactions that committed inside it. An edit, [`Ast::commit`] or
//!   [`Ast::roll_back`] without one fails with [`AstError::NoTransaction`].
//!   [`Ast::add_module`], [`Ast::add_import`], [`Ast::add_init`],
//!   [`Ast::add_function`], [`Ast::add_extern_function`],
//!   [`Ast::add_comptime_block`] and [`Ast::add_class`], the building
//!   methods of lowering, are not edits
//!   and fail with
//!   [`AstError::TransactionActive`] inside a transaction. These errors
//!   are misuse of the store: semantic analysis reports them as internal
//!   errors.
//!
//! - **One store:** the store holds every module; the edits of one module
//!   leave the others unchanged. A transaction records every edit made
//!   while it is the innermost one; the compile-time blocks of a module
//!   edit only that module.
//!
//! [`lower`](lower()) builds a new AST without a transaction, and its
//! result has none active.
//!
//! ```
//! use backseat_ast::{DeclPosition, lower};
//! use backseat_base::SourceMap;
//!
//! let text = "function a() ~> I32 { 1 }\nfunction b() ~> I32 { 2 }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let mut ast = lower(&backseat_syntax::parse(file, text)?)?;
//! let module = ast.modules().next().ok_or("no module")?;
//! let ids: Vec<_> = ast.functions(module).map(|(id, _)| id).collect();
//! let (a, b) = (ids[0], ids[1]);
//! let before = ast.clone();
//!
//! ast.begin(module)?;
//! ast.remove_decl(a.into())?;
//! ast.insert_decl(a.into(), DeclPosition::After(b.into()))?;
//! let rolled_back = ast.roll_back()?;
//! assert_eq!(ast, before);
//! assert!(rolled_back.detached.is_empty());
//! assert!(!ast.in_transaction());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # ID scheme
//!
//! There is one ID type per node kind ([`ModuleId`] for the module roots,
//! [`ImportId`], [`FunctionId`],
//! [`ExternFunctionId`], [`ComptimeBlockId`], [`ClassId`], [`FieldId`],
//! [`ParamListId`], [`ParamId`], [`TypeExprId`], [`BlockId`], [`ExprId`],
//! [`StmtId`], [`BindingId`], [`AttributeId`], [`OperatorId`],
//! [`PrecedenceId`]), plus [`NodeId`], which names a node of any
//! kind or a module root, [`DeclId`], which names a declaration of a module
//! root, and [`MemberId`], which names a member of a class. Declared and
//! anonymous classes share the IDs of [`ClassId`]. An ID is the position of its node in
//! the arena of its kind, allocated densely from 0 in allocation order, so
//! allocation is deterministic and [`index`](ExprId::index) can key side
//! tables. Only the store creates IDs. The arenas are shared by all modules,
//! so IDs are **numbered across the whole store**: [`lower_project`] lowers
//! the modules in module-path order, and the first function of the second
//! module continues the numbering of the first. A module's ID is the order
//! of its [`Ast::add_module`] call.
//!
//! - An ID is stable: renaming or moving a node keeps its ID and the IDs of
//!   its subtree, so IDs held elsewhere, such as in a module root, in parent
//!   nodes or in semantic side tables, still refer to the same node. A
//!   replacement has its own ID (see [Edits](#edits)).
//! - IDs are never reused: a detached node keeps its ID and stays in its
//!   arena.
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
//! through [`Ast::provenance`] for every node kind and for the module
//! roots. A lowered file has
//! [`Provenance::Source`] with the span of the node's source text; the nodes
//! of an injected declaration have [`Provenance::Injected`] (see
//! [Injected declarations](#injected-declarations)), whose span is that of
//! their tokens inside the literal; the nodes of an operator expansion have
//! [`Provenance::Expanded`] (see [Expansions](#expansions)). The name
//! of a function declaration is not a node of its own but an [`Ident`] with
//! its own provenance, because diagnostics point at it; so are the names of
//! an extern declaration and of a parameter. The name of a
//! [`Binding`] is an [`Ident`] as well, and the binding's provenance is the
//! span of its name. A parameter's provenance is the span from its name to
//! its type (`c: I32`). The `unsafe` of an extern declaration is not a node
//! either; the declaration keeps its span ([`ExternFunction::unsafe_span`]),
//! at which diagnostics about calls of it point ("declared unsafe here"). A compile-time block has no name; its provenance is
//! the span from `comptime` to `}`, from which
//! [`Ast::comptime_block_name`] derives the name `comptime@L:C` that
//! diagnostics and the dump use (decision 0013, §1). An initialization has
//! no name either; its provenance is the span from `init` (or the `export`
//! before it) to `}`, and it keeps the span of its `init` keyword
//! ([`Init::keyword`]). An import's
//! provenance is the span from `import` (or the `export` of a re-export)
//! to its `;`, and each of its segments is an [`Ident`] with the span of
//! its identifier. The `export` of a declaration is not a node either; the
//! declaration keeps its span ([`Function::export_span`],
//! [`ExternFunction::export_span`], [`Class::export_span`]), on which
//! diagnostics about it are labeled (`E0071`). The tokens of a
//! token-sequence literal are not nodes; each keeps its own span. A
//! [`Splice`] is not a node either: it keeps the span from `$(` to `)`
//! ([`Splice::provenance`]), while its expression has the span of its own
//! source. The names of a class and of a field are [`Ident`]s, like a
//! function's name. The left side of a path (`Outer(I32)` in
//! `Outer(I32)::Make`) is a type position with the span of the left
//! expression.
//!
//! # Integer literals
//!
//! The value of an integer literal is an [`IntValue`], an unbounded
//! non-negative integer. The AST does not check its range: whether
//! `2147483648` fits `I32` is decided by type checking. Malformed literals
//! have no value; lowering turns them into [`Expr::Error`].
//!
//! # Lowering
//!
//! [`lower`](lower()) turns the full CST of one file, as returned by
//! [`backseat_syntax::parse`], into a new [`Ast`] with one module whose
//! path is empty, and [`lower_project`] the CSTs of the modules of a
//! project, each with its path, into one store:
//!
//! ```text
//! pub fn lower(parse: &backseat_syntax::Parse) -> Result<Ast, AstError>
//! pub fn lower_project<'parse>(
//!     modules: impl IntoIterator<Item = (ModulePath, &'parse Parse)>,
//! ) -> Result<Ast, AstError>
//! ```
//!
//! [`lower_project`] lowers the modules in **module-path order**, not in
//! the order of its argument, so the IDs are deterministic; each module is
//! lowered as [`lower`](lower()) lowers a file, and a project of one module
//! with the empty path gives the store of [`lower`](lower()). The result
//! does not refer to the CST; the provenance of every node holds the span
//! of the CST node it was lowered from, in the file of the
//! [`Parse`](backseat_syntax::Parse). The errors are a full node arena
//! ([`AstError::TooManyNodes`]) and, for [`lower_project`], two modules
//! with one path ([`AstError::ModuleExists`]). The project file
//! `project.bs` has no node in the AST. [`lower_into`] lowers one more
//! module into an existing store, the core library that semantic analysis
//! mounts into every program (decision 0033-core-library-and-prelude, §2);
//! it takes its place in module-path order without changing the IDs of the
//! nodes already in the store.
//!
//! A top-level function may end in `;` instead of a body (decision
//! 0033-core-library-and-prelude, §3): its node records the `;`
//! ([`Function::has_body`]) and whether it has a signature, and its body is
//! an empty block with an error tail. A class declaration written `class
//! Name;` is `class Name {}`, marked as written that way
//! ([`Class::is_shorthand`]).
//!
//! ## Injected declarations
//!
//! [`lower_injected`] lowers the function, extern and class declarations
//! of injected tokens,
//! as parsed by [`backseat_syntax::parse_tokens`], into an existing
//! [`Ast`], inside the transaction of the compile-time block that injects
//! them (decision 0016-token-sequences-and-inject, §4, §5). It follows the
//! same rules, with two differences: every node has
//! [`Provenance::Injected`], which names the run that injected it, its
//! [`Origin`] (a block's run, a hook run given by its registration and
//! class, decision 0026-initialization-hooks-and-edit-ownership, §10, or an
//! attribute run given by its attribute and class,
//! [`Origin::Attribute`], decision 0036-attributes, §12), the
//! span of the `inject` call and the span of the node's tokens inside the
//! literal;
//! and the declarations are allocated **detached** and returned in source
//! order, so that the caller attaches them with [`Ast::insert_decl`] at the
//! injection site. Compile-time blocks among the tokens are not lowered;
//! injecting one is an error that the caller reports. An extern
//! declaration may be injected (decision 0017, §3) and is lowered like one
//! of the file. [`Ast::injection_origin`] names the origin of an injected
//! function, extern declaration, class or field for dumps: the block or the
//! hook unit ([`Ast::hook_unit_name`], `Point::hook@2:5`) or the attribute
//! unit ([`Ast::attribute_unit_name`], `Point::attribute@1:3`, at the
//! attribute's path) and the position
//! of the `inject` call (`comptime@5:1 at 6:5`). An injected class is
//! lowered with its members; attaching it is the caller's.
//!
//! The injected tokens may hold **bound names** (decision 0035, §6), each a
//! [`SyntaxKind::BoundName`](backseat_syntax::SyntaxKind::BoundName) token
//! with the text `#helper`. The caller passes their [`Referent`]s in token
//! order; a bound name where a name or type name refers to something
//! becomes [`Expr::Name`] or [`TypeExpr::Name`] with the bound name's text,
//! and its referent is recorded in a side table ([`Ast::referent`]), which
//! never changes after the node is allocated. A bound name without a
//! referent is lowered as an error node. A bound name as an attribute's
//! path, `[[#add_fields]]`, gives the attribute the one-segment path
//! `#add_fields` and records the referent for the [`Attribute`]'s node.
//!
//! [`lower_members`] lowers tokens injected into a class, as parsed by
//! [`backseat_syntax::parse_members`] (decision 0021, §11): its fields and
//! static functions, with the rules of a class's members, the provenance of
//! [`lower_injected`] and allocated **detached** in member order, for the
//! caller to attach to the class: after a class-level block, or for a hook
//! run at the end of its class. Compile-time blocks and the erroneous
//! members that every class drops are not lowered.
//!
//! ## Expansions
//!
//! An operator use is lowered as [`Expr::Operator`] with its operands, and
//! the tokens of each operand are recorded with it ([`Ast::operand_tokens`],
//! [`OperandToken`]) for the transformer run (decision 0034, §3); an
//! invisible operand group is lowered like a parenthesized expression.
//! [`lower_expanded`] lowers the output of a run, as parsed with
//! [`Fragment::Expression`](backseat_syntax::Fragment::Expression), as one
//! **detached** expression whose nodes have [`Provenance::Expanded`]: the
//! use, the operator declaration, the transformer and the span by the rule
//! of injected tokens (in the transformer's literal, or at the use site for
//! an operand's tokens). [`Ast::link_expansion`] links the subtree from the
//! use ([`Ast::expansion`]); the link is no edit. The dump shows the uses,
//! not their expansions.
//!
//! ## Diagnostics
//!
//! Lowering **reports no diagnostics** and returns none. Every problem it
//! meets in the CST is a lexical or syntax error that the parser has
//! already reported in [`Parse::diagnostics`](backseat_syntax::Parse::diagnostics),
//! and lowering finds no problems of its own. Instead, it lowers erroneous
//! source to error nodes, which semantic analysis does not report again.
//! Tools report the parse diagnostics together with those of later stages.
//!
//! ## Rules
//!
//! - **Module root:** its provenance is the whole file. Each import node of
//!   the CST becomes an [`Import`] and each function node a [`Function`],
//!   each extern declaration node an [`ExternFunction`], each class node a
//!   [`Class`] and each compile-time block node a [`ComptimeBlock`], in
//!   source order; tokens the parser skipped between declarations (such as
//!   a `comptime` or `init` without `{`) are not lowered.
//! - **Initializations** (decision 0026, §1): each initialization node of
//!   the CST becomes an [`Init`] of the module root, also one after a
//!   declaration and one with `export` (the parser reported `E0021` and
//!   `E0023`); its body is lowered like that of a compile-time block. Every
//!   initialization after the first is marked as a
//!   [duplicate](Init::is_duplicate) (the parser reported `E0004`).
//!   Initializations in injected tokens are not lowered.
//! - **Imports** (decision 0025, §6): an import has the identifiers of its
//!   path as its segments, in source order. An import that follows a
//!   function, an extern declaration, a class, a compile-time block or an
//!   initialization of the file is marked as [after a declaration](Import::is_after_declaration)
//!   (the parser reported `E0021`). An import that is not exactly `import`,
//!   names separated by `::` and `;` (a glob, an alias, a group, a
//!   re-export with `export`, a missing name or `;`, stray tokens) is
//!   [erroneous](Import::is_erroneous); its segments are the identifiers
//!   outside the parser's error nodes, so that name resolution reports
//!   nothing more about it. Imports in injected tokens are not lowered.
//! - **Grammar declarations** (decision 0032, §5, §6; decision 0033, §8):
//!   an operator declaration with a valid symbol and fixity becomes an
//!   [`OperatorDecl`] with its symbol, fixity, group reference,
//!   associativity, transformer path and export span; one the parser
//!   rejected (`E0076`, an invalid operator symbol, or `E0023`, a postfix or
//!   word operator) is not lowered. A precedence declaration becomes a
//!   [`PrecedenceDecl`] with its name and the paths after `above` and
//!   `below`. The first prelude directive becomes the module's
//!   [`PreludeDirective`]. Their attributes are not kept (the parser
//!   reported them, `E0023`), and in injected tokens they are not lowered.
//! - **`export`** (decision 0025, §8): the span of the `export` keyword of
//!   a function, an extern declaration or a class of the file is its export
//!   span. `export` on a compile-time block, on a class member and in
//!   injected tokens is a syntax error and is not represented.
//! - **Classes:** a class declaration becomes a declared [`Class`] with the
//!   span from `class` to `}` and its name, `None` if it is missing (as in
//!   `class { … }` among the declarations, reported by the parser); a
//!   class without a body has no members. Its members follow the
//!   precedent of a module root: each field node becomes a [`Field`], each
//!   function node a [`Function`] (an access keyword or an `unsafe` that
//!   the parser reported is ignored) and each compile-time block a
//!   [`ComptimeBlock`], in member order. Everything else in the body is
//!   not lowered, like the tokens skipped between declarations: stray
//!   tokens, extern declarations and nested classes, all reported by the
//!   parser.
//! - **Fields:** a field becomes a [`Field`] with the span from its name
//!   (or its first token) to `;`, its name and its type position. A
//!   missing type, or one that is an error node as in `f: 42;`, becomes
//!   [`TypeExpr::Error`] with an empty span after the field's last part
//!   before `;`, as for a parameter.
//! - **Type positions:** the type of a field, a parameter and a return
//!   type is lowered whole. A name becomes [`TypeExpr::Name`]; a call, a
//!   path or an anonymous class becomes [`TypeExpr::Expr`] with the span
//!   of the expression, which is lowered like any other expression (so
//!   `Box(Box(I32))` is a call whose argument is a call); a type that is
//!   not exactly one expression is [`TypeExpr::Error`] over its non-trivia
//!   elements, and an incomplete one (`Box(I32;`) has an error expression.
//! - **Paths:** `left::name` becomes an [`Expr::Path`] with the span of
//!   both and the name after `::` (`None` if it is missing). Its left side
//!   is a type position of its own: [`TypeExpr::Name`] for a name and
//!   [`TypeExpr::Expr`] for a call or a path, so that each left side of a
//!   chain such as `Outer(I32)::Make()::get()` is a nested type position.
//!   A `::` without a left side that can be a type position (`::x`,
//!   `1::x`) is an error node of the parser, so the segment is an
//!   [`Expr::Error`].
//! - **Anonymous classes:** `class { members }` in an expression becomes an
//!   [`Expr::Class`] and an anonymous [`Class`], both with the span from
//!   `class` to `}`. Its members are lowered like those of a declared
//!   class; a compile-time block among them, which the parser reported, is
//!   a member as well. A `class` without a body is an [`Expr::Error`].
//! - **Parameters:** each segment of a parameter list between `(`, `,` and
//!   `)` that is not empty becomes one [`Param`], in source order, so a
//!   trailing comma adds none. A segment that is exactly one parameter node
//!   is lowered with its name and its type; a missing type becomes
//!   [`TypeExpr::Error`] with an empty span after the parameter (`x` in
//!   `function h(x)`). Any other segment, such as a parameter that the
//!   parser skipped (`function k(: I32)`), becomes a parameter with the name
//!   `None` and a [`TypeExpr::Error`] type, both with the span of the
//!   segment's non-trivia elements, so that the number of parameters stays
//!   the number of segments.
//! - **Extern declarations:** an extern declaration becomes an
//!   [`ExternFunction`] with the span of the whole declaration, its name,
//!   parameter list and return type, lowered like those of a function, and
//!   the span of its `unsafe`. Without `unsafe` (reported by the parser),
//!   the span is `None` and the declaration is otherwise lowered as usual.
//!   A body after the return type, which the parser reported, is not
//!   lowered. An `unsafe` before `function` (reported by the parser) is
//!   ignored: the declaration is an ordinary [`Function`].
//! - **Unsafe blocks:** `unsafe { … }` becomes an [`Expr::Unsafe`] with the
//!   span from `unsafe` to `}`, whose body is a [`Block`] with the span of
//!   the braces, lowered like a function body (see *Statements* and
//!   *Incomplete expressions*). An `unsafe` without `{` (reported by the
//!   parser) is an [`Expr::Error`].
//! - **Compile-time blocks:** a block's provenance is the span from
//!   `comptime` to `}` (or to its last token), and its body is lowered like
//!   a function body (see *Statements* and *Incomplete expressions*): an
//!   unclosed block has an error tail. A block contains only expression
//!   statements; a binding in it, which the parser reported, makes the rest
//!   of the body its tail segment.
//! - **Spans:** a node's provenance is the range of its CST node, which by
//!   the trivia attachment rule of `backseat-syntax` starts and ends with a
//!   non-trivia token: a function's span excludes the comments above it,
//!   and a block's span is the `{` up to the `}`. A function name
//!   ([`Ident`]) has the span of its identifier token.
//! - **Missing function parts.** A function or extern declaration whose
//!   name is missing is lowered with the name `None`: it stays in the AST,
//!   so that its body is still analyzed, but semantic analysis does not
//!   declare it. A missing parameter list becomes an empty [`ParamList`]. A
//!   missing return type or type name becomes [`TypeExpr::Error`]. A
//!   missing body becomes a [`Block`] whose tail is an [`Expr::Error`], so
//!   that type checking does not report a missing tail expression on top of
//!   the syntax error. The span of a missing part is empty and lies directly
//!   after the last non-trivia element before it (in the function, or in
//!   the return type for a missing type name).
//! - **Statements.** The statement nodes of a body become its
//!   [`Stmt`]s, in source order; the parser places them before everything
//!   else in the body, and the rest of the body is its tail segment (see
//!   below). An expression statement becomes a [`Stmt::Expr`] with the span
//!   from its expression to `;`, and its expression. A `comptime let`
//!   becomes a [`Stmt::ComptimeLet`] with the span
//!   from `comptime` to `;` (or to its last token), its [`Binding`] and its
//!   initializer. The binding's name is the identifier token, with its
//!   span; a missing name is `None`, and the binding's span is then empty.
//!   A missing initializer becomes an [`Expr::Error`] with an empty span;
//!   the initializer of a statement without `;` is an error as well (see
//!   *Incomplete expressions*). A missing `=` leaves no trace in the AST. A
//!   runtime `let`, which the parser does not parse as a statement, is part
//!   of the tail segment, and so is a stray `;` after a statement.
//! - **Compile-time expressions:** `comptime` and its operand become an
//!   [`Expr::Comptime`] with the span of both. A missing operand becomes an
//!   [`Expr::Error`] with an empty span after `comptime`. A nested
//!   `comptime`, which the parser reported, is lowered like any other. A
//!   compile-time block (`comptime { … }`) is a compile-time expression
//!   without an operand next to an error node, so it is a segment that is
//!   not exactly one expression (see below).
//! - **Expression segments.** The contents of a body (also the body of an
//!   unsafe block) after its statements
//!   and each argument of a call (the elements between `(`, `,` and `)`)
//!   are lowered as a segment: a segment of only trivia has no expression
//!   (a body without a tail, an empty argument such as in `f(,)`, which is
//!   omitted), a segment
//!   that is exactly one expression node is that expression, and **any
//!   other segment is one [`Expr::Error`]** that spans its non-trivia
//!   elements. In particular, a valid expression next to an error node is
//!   not kept: `{ 1 + 2 }` and `{ 1 2 }` have an error tail, and
//!   `f(1 + 2, 3)` has the arguments error and `3`. This keeps semantic
//!   analysis from reporting problems of an expression whose source the
//!   user is likely to change while fixing the syntax error
//!   (`{ answer + 1 }` is not also a type mismatch), while the rest of the body, such as the
//!   call to `f`, is still analyzed. An argument list with an empty
//!   argument (other than after a trailing comma) or an argument that is
//!   not exactly one expression is marked as **malformed**
//!   ([`ArgumentList::is_malformed`]), because the number of its arguments
//!   may differ from the intended one; semantic analysis does not check its
//!   argument count.
//! - **Incomplete expressions:** the tail of a body without `}`, a call
//!   whose argument list has no `)` and the initializer of a statement
//!   without `;` are error expressions, because their source is incomplete;
//!   the parser reported the missing `}`, `)` or `;` (or the unexpected
//!   token after the initializer, as in `comptime let x = 1 + 2;`). The
//!   error spans the incomplete source; the statements of a body without
//!   `}` are lowered as usual.
//! - **Literals:** a valid integer literal becomes [`Expr::IntLiteral`]
//!   with the value of its digits in its base, without prefix and
//!   separators (decision 0005-milestone-1-grammar, §6), computed by
//!   [`IntValue::from_str_radix`] without any bound. A malformed literal,
//!   which the lexer reported, becomes [`Expr::Error`]. The keyword `unit`
//!   becomes [`Expr::Unit`].
//! - **Token sequences:** a token-sequence literal becomes an
//!   [`Expr::TokenSequence`] with the span from `` `{ `` to `` }` ``. Its
//!   contents stay unparsed (decision 0016, §1): every token between the
//!   delimiters, trivia and the delimiters of nested literals included,
//!   becomes a [`Token`] with its kind, text and span, in source order. An
//!   unclosed literal, which the parser reported, is incomplete and becomes
//!   an [`Expr::Error`].
//! - **Splices:** each splice `$(expression)` of a literal becomes a
//!   [`Splice`] of the literal, in source order, whose expression is the
//!   contents between `$(` and `)` lowered as a segment (see below): an
//!   empty splice is an error with an empty span after `$(`, contents that
//!   are not exactly one expression are an error, and an unclosed splice
//!   is incomplete and an error over its contents. The tokens of the
//!   splice stay tokens of the literal. A literal nested in the literal
//!   (outside a splice) stays tokens, and its splices are not splices of
//!   the outer literal; a literal inside a splice is an expression with
//!   its own splices.
//! - **Marked paths:** each marked path `#a::b` of a literal becomes a
//!   [`MarkedPath`] of the literal, in source order, with its names and the
//!   span from `#` to the end of its last name (decision 0035, §2). Its
//!   tokens stay tokens of the literal; the marked paths of a nested
//!   literal are its own.
//! - **Names and calls:** a name reference becomes [`Expr::Name`] and a
//!   call [`Expr::Call`] with its callee and its [`ArgumentList`]: the
//!   arguments in source order and the span from `(` to `)`.
//!
//! The span of a missing part is empty and lies directly after the last
//! non-trivia element before it, as for the missing parts of a function:
//! in `comptime let = 1;`, the missing name is at the end of `let`.
//!
//! Expressions are lowered with an explicit stack instead of recursion,
//! so deeply nested calls, paths and compile-time expressions cannot
//! overflow the call stack. The body of an unsafe block and the expression
//! of a splice are lowered recursively; the parser limits the nesting
//! depth of unsafe blocks, literals and splices (decision 0017, §5). The
//! members of an anonymous class are lowered after the declaration that
//! contains it, from a work list, so nested anonymous classes do not
//! recurse either; an anonymous class therefore has a smaller ID than the
//! class whose field type contains it.
//!
//! ```
//! use backseat_ast::{Expr, lower};
//! use backseat_base::{LineIndex, SourceMap};
//!
//! let text = "function main() ~> I32 { answer(1 + 2) }\nfunction () ~> I32 { 0x2A }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let parse = backseat_syntax::parse(file, text)?;
//! assert_eq!(parse.diagnostics().len(), 2); // `+` and the missing name
//!
//! let ast = lower(&parse)?;
//! assert_eq!(
//!     ast.dump(&LineIndex::new(text)?),
//!     r#"file @ file #0 0..68
//!   function: fn0 @ 0..40
//!     name: "main" @ 9..13
//!     params: params0 @ 13..15
//!     return type: type0 name "I32" @ 19..22
//!     body: block0 @ 23..40
//!       tail: expr2 call @ 25..38
//!         callee: expr0 name "answer" @ 25..31
//!         arguments: malformed list @ 31..38
//!           argument: expr1 error @ 32..37
//!   function: fn1 @ 41..68
//!     name: <missing>
//!     params: params1 @ 50..52
//!     return type: type1 name "I32" @ 56..59
//!     body: block1 @ 60..68
//!       tail: expr3 int 42 @ 62..66
//! "#
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Dump format
//!
//! [`Ast::dump`] produces a deterministic text for debugging and snapshot
//! tests. It takes the [`LineIndex`](backseat_base::LineIndex) of the
//! source text, from which the names of compile-time blocks are derived.
//! The first line is the module root, `file @ file #0 0..68`. Below it,
//! each import is the line `import: import0 shapes::Point @ 0..21` with the
//! segments of its path, after `error` for an erroneous import and before
//! `after declaration` for one after a declaration, each initialization is
//! the line `init: init0 @ 22..58` (in a project with the name of the
//! module's `init`, `init: init0 shapes::init @ 22..58`, and ending with
//! `(duplicate)` for a second one) followed by its body, and each node of
//! the initializations and declarations is one line, indented by two spaces per level:
//! `<role>: <id> <details> @ <start>..<end>`. The role is the node's place
//! in its parent (`function`, `extern function`, `comptime block`,
//! `class`, `field`, `name`, `params`, `param`, `type`, `return type`,
//! `body`, `statement`, `binding`, `initializer`, `expression`, `tail`,
//! `callee`, `arguments`, `argument`, `operand`, `left`, `token`), the
//! details show the node's kind and data (`int 42`, `name "answer"`,
//! `call`, `comptime`, `unsafe`, `unit`, `tokens`, `path`, `class`,
//! `comptime let`,
//! `expression` for an expression statement, the quoted name of a binding,
//! the name `comptime@L:C` of a compile-time block, `list` or
//! `malformed list` for an argument list, `error`), and the byte range is
//! the node's source span. A call's argument list is a line of its own
//! below the callee, with the arguments as its children. A block's
//! statements come before its tail, each with its binding and initializer
//! or its expression as children. Each token of a token-sequence literal
//! is a `token` line below the literal, with its kind, its quoted text and
//! its span, and without an ID. The file ID is shown only on the root line
//! and for spans in a different file. A block without a tail expression
//! has no `tail` line; a missing name is shown as `<missing>` (for a
//! binding, followed by its empty span). A parameter list has a `param`
//! line for each parameter, with its `name` and `type` as children. The
//! `unsafe` of an extern declaration is the line `unsafe @ <start>..<end>`
//! before its name, without an ID; a declaration without `unsafe` has no
//! such line. An unsafe block has its block as the child `body`.
//!
//! The prelude directive is the line `prelude: false @ 0..16` after the
//! root line. An operator import is the line `import: import0
//! digits::operator "<>" @ 18..45`. Operator and precedence declarations
//! are lines among the declarations, in source order: `operator: op0
//! export infix "~~" @ …` with the children `group: path "Wide"`,
//! `associativity: right` (if written) and `transformer: path
//! "digits::chain"`, and `precedence: group0 export "Wide" @ …` with an
//! `above: path …` or `below: path …` child for each reference.
//!
//! The attributes of a class, function, extern declaration or field are its
//! first children, in written order, each the line `attribute: attr0
//! derive::add_fields @ <start>..<end>` with its path, and `with
//! arguments` after the path for an attribute with arguments. A bound
//! attribute path of injected code is printed with its referent,
//! `attribute: attr0 #add_fields → add_fields @ <start>..<end>`.
//!
//! An exported declaration has the marker `export` after its ID, as in
//! `function: fn0 export @ 0..36` and `extern function: extern0 export`,
//! or, for a class, after its name, as in `class: class0 "Point" export`.
//!
//! A class is the line `class: class0 "Point"` (`<missing>` for a declared
//! class without a name, `anonymous` for an anonymous class) with its
//! members as children in member order (`field`, `function`,
//! `comptime block`); a field is the line `field: field0 "x"` with its
//! `type`. A type position is `name "I32"`, `error` or `expression` with
//! its expression as the child `expression`. A path is the expression
//! line `path` with its left side as the type position `left` and the
//! line `name: "seen" @ <start>..<end>`; an anonymous class expression is
//! the line `class` with its class as the child `class`. The splices of a
//! literal follow its tokens, each the line `splice @ <start>..<end>`
//! without an ID, with its expression as the child `expression`, and its
//! marked paths follow its splices, each the line `marked: path "a::b" @
//! <start>..<end>`. A bound name of injected code is printed with its
//! referent ([`Ast::referent_name`]), `name #helper → derive::helper` for
//! a name expression or a type position (decision 0035, §7).
//!
//! The line of an injected function, extern declaration, class or field
//! ends with its origin ([`Ast::injection_note`]), e.g.
//! `function: fn1 @ 66..97 injected by comptime@5:1 at 6:5`, unless its
//! parent has the same origin; its other lines are as usual, with the
//! spans of their tokens inside the literal.
//! [`Ast::dump_with_notes`] also ends the line of chosen compile-time
//! blocks and initializations with a note, which the driver uses for the
//! outcome of each block (`comptime block: comptime0 comptime@5:1 @
//! 41..104 committed`) and the registrations of each initialization
//! (`init: init0 @ 0..40 registers add_tag (2:5)`); its last argument ends
//! each declared class with its attribute and hook runs ([`ClassRun`]), one
//! line each after the members, which the driver fills with the unit, the
//! handler and the outcome (`attribute: Point::attribute@1:3 add_fields
//! committed`, `hook: Point::hook@2:5 add_tag committed`). In a project, the
//! note of a node injected by a call in another module's file names that
//! file ([`Ast::injection_note_in`]). The body
//! of `main` in the
//! second compile-time reference program of Milestone 2,
//! `comptime let value = answer(); comptime value`, is dumped as:
//!
//! ```text
//! body: block1 @ 60..117
//!   statement: stmt0 comptime let @ 66..96
//!     binding: binding0 "value" @ 79..84
//!     initializer: expr2 call @ 87..95
//!       callee: expr1 name "answer" @ 87..93
//!       arguments: list @ 93..95
//!   tail: expr4 comptime @ 101..115
//!     operand: expr3 name "value" @ 110..115
//! ```
//!
//! The compile-time block of the reference program
//! `comptime {\n    emit();\n}` of Milestone 3a, at line 5 of its file, is
//! dumped as:
//!
//! ```text
//! comptime block: comptime0 comptime@5:1 @ 80..104
//!   body: block1 @ 89..104
//!     statement: stmt1 expression @ 95..102
//!       expression: expr4 call @ 95..101
//!         callee: expr3 name "emit" @ 95..99
//!         arguments: list @ 99..101
//! ```
//!
//! and the literal `` `{ answer }` `` as:
//!
//! ```text
//! argument: expr1 tokens @ 37..49
//!   token: Whitespace " " @ 39..40
//!   token: Ident "answer" @ 40..46
//!   token: Whitespace " " @ 46..47
//! ```
//!
//! The reference program of Milestone 3a.1 (decision 0017, Examples),
//! `unsafe extern function putchar(c: I32) ~> I32;` and a `main` whose
//! body is `unsafe { putchar(72); putchar(105); putchar(10); 0 }`, is
//! dumped as (the statements of the unsafe block shortened):
//!
//! ```text
//! extern function: extern0 @ 0..46
//!   unsafe @ 0..6
//!   name: "putchar" @ 23..30
//!   params: params0 @ 30..38
//!     param: param0 @ 31..37
//!       name: "c" @ 31..32
//!       type: type0 name "I32" @ 34..37
//!   return type: type1 name "I32" @ 42..45
//! function: fn0 @ 48..167
//!   name: "main" @ 57..61
//!   params: params1 @ 61..63
//!   return type: type2 name "I32" @ 67..70
//!   body: block1 @ 71..167
//!     tail: expr10 unsafe @ 77..165
//!       body: block0 @ 84..165
//!         statement: stmt0 expression @ 94..106
//!           expression: expr2 call @ 94..105
//!         …
//!         tail: expr9 int 0 @ 158..159
//! ```
//!
//! **Projects** (decision 0025, §17). [`Ast::dump_project`] prints every
//! module in module-path order, each after the heading line
//! `// module shapes (src/shapes.bs)` with its path and the path of its
//! file, which the caller supplies with the module's line index
//! ([`ModuleDisplay`]), and with a blank line between two modules. The IDs
//! are numbered across the whole store, so the second section continues the
//! numbering of the first. [`Ast::dump`] dumps a single file without a
//! heading. A module `census` with one import and one exported function is
//! dumped as:
//!
//! ```text
//! // module census (src/census.bs)
//! file @ file #1 0..137
//!   import: import0 shapes::Point @ 22..43
//!   function: fn0 export @ 45..81
//!     name: "count" @ 61..66
//!     …
//! ```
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
//! use backseat_ast::{
//!     ArgumentList, Ast, Block, Expr, Function, Ident, IntValue, ParamList, Provenance, TypeExpr,
//! };
//! use backseat_base::{LineIndex, ModulePath, SourceMap, Span, TextRange, TextSize};
//!
//! let text = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";
//! let mut sources = SourceMap::new();
//! let file = sources.add("answer.bs", text)?;
//! let source = |start: u32, end: u32| {
//!     Provenance::Source(Span::new(file, TextRange::new(TextSize::new(start), TextSize::new(end))))
//! };
//!
//! let mut ast = Ast::new();
//! let module = ast.add_module(ModulePath::empty(), source(0, 77))?;
//!
//! let params = ast.alloc_param_list(ParamList::new(), source(15, 17))?;
//! let return_type = ast.alloc_type_expr(TypeExpr::Name("I32".into()), source(21, 24))?;
//! let tail = ast.alloc_expr(Expr::IntLiteral(IntValue::from(42)), source(31, 33))?;
//! let body = ast.alloc_block(Block::new(Some(tail)), source(25, 35))?;
//! let name = Ident::new("answer", source(9, 15));
//! ast.add_function(module, Function::new(Some(name), params, return_type, body), source(0, 35))?;
//!
//! let params = ast.alloc_param_list(ParamList::new(), source(50, 52))?;
//! let return_type = ast.alloc_type_expr(TypeExpr::Name("I32".into()), source(56, 59))?;
//! let callee = ast.alloc_expr(Expr::Name("answer".into()), source(66, 72))?;
//! let args = ArgumentList::new(Vec::new(), source(72, 74));
//! let tail = ast.alloc_expr(Expr::Call { callee, args }, source(66, 74))?;
//! let body = ast.alloc_block(Block::new(Some(tail)), source(60, 76))?;
//! let name = Ident::new("main", source(46, 50));
//! ast.add_function(module, Function::new(Some(name), params, return_type, body), source(37, 76))?;
//!
//! assert_eq!(
//!     ast.dump(&LineIndex::new(text)?),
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
//!         arguments: list @ 72..74
//! "#
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod ast;
mod dump;
mod id;
mod int_value;
mod lower;
mod node;
mod provenance;

pub use ast::{Ast, AstError, DeclPosition, ExprSlot, RolledBack, comptime_name};
pub use dump::{ClassRun, ModuleDisplay};
pub use id::{
    AttributeId, BindingId, BlockId, ClassId, ComptimeBlockId, DeclId, ExprId, ExternFunctionId,
    FieldId, FunctionId, ImportId, InitId, MemberId, ModuleId, NodeId, NodeKind, OperatorId,
    ParamId, ParamListId, PrecedenceId, StmtId, TypeExprId,
};
pub use int_value::{IntValue, ParseIntValueError};
pub use lower::{lower, lower_expanded, lower_injected, lower_into, lower_members, lower_project};
pub use node::{
    ArgumentList, Attribute, Binding, Block, Class, ComptimeBlock, Expr, ExternFunction, Field,
    Function, Ident, Import, Init, MarkedPath, OperandToken, OperatorDecl, Param, ParamList,
    PrecedenceDecl, PreludeDirective, Referent, Splice, Stmt, Token, TokenSequence, TypeExpr,
};
pub use provenance::{Origin, Provenance};
