//! The AST store: per-kind node arenas, the parent column and the module
//! roots.

mod edit;
mod transaction;

pub use edit::{DeclPosition, ExprSlot};
pub use transaction::RolledBack;

use std::collections::BTreeMap;
use std::sync::Arc;

use backseat_base::{FileId, LineCol, LineIndex, ModulePath, Span};

use crate::id::{
    AttributeId, BindingId, BlockId, ClassId, ComptimeBlockId, DeclId, ExprId, ExternFunctionId,
    FieldId, FunctionId, ImportId, InitId, MemberId, ModuleId, NodeId, NodeKind, OperatorId,
    ParamId, ParamListId, PrecedenceId, StmtId, TypeExprId,
};
use crate::node::{
    Attribute, Binding, Block, Class, ComptimeBlock, Expr, ExternFunction, Field, Function, Ident,
    Import, Init, OperandToken, OperatorDecl, Param, ParamList, PrecedenceDecl, PreludeDirective,
    Referent, Stmt, TypeExpr,
};
use crate::provenance::{Origin, Provenance};

/// Error returned when the AST rejects an allocation or edit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AstError {
    /// The arena of a node kind already holds as many nodes as its `u32`
    /// IDs can address.
    #[error("an AST cannot have more than {} {kind}", u32::MAX)]
    TooManyNodes {
        /// The kind whose arena is full.
        kind: NodeKind,
    },
    /// A node ID does not name a node of this AST.
    #[error("{node} does not exist in this AST")]
    UnknownNode {
        /// The unknown ID.
        node: NodeId,
    },
    /// A node must be detached but has a parent: the declaration of an
    /// insert, the replacement of a replace, or a child of a new node.
    #[error("{node} already has a parent")]
    Attached {
        /// The node that has a parent.
        node: NodeId,
    },
    /// A node must be attached but has no parent: the declaration of a
    /// remove or move, the anchor of a [`DeclPosition`], or the replaced
    /// node of a replace. A declaration that is not attached to a module
    /// root, such as a member of a class, is not an attached declaration
    /// either.
    #[error("{node} is detached")]
    Detached {
        /// The node without a parent.
        node: NodeId,
    },
    /// A move would leave a mandatory slot (a callee, an operand, the
    /// expression of a statement) empty.
    #[error("{slot} cannot be left empty")]
    SlotRequired {
        /// The slot that the move would leave empty.
        slot: ExprSlot,
    },
    /// The target slot of a move is not open: a block's tail that is
    /// present, or a mandatory slot, which is always occupied.
    #[error("{slot} is occupied")]
    SlotOccupied {
        /// The occupied slot.
        slot: ExprSlot,
    },
    /// The node of a slot has no such slot: a callee or argument of an
    /// expression that is not a call, an operand of an expression that is
    /// not a compile-time expression, or an argument index greater than the
    /// number of arguments.
    #[error("{slot} does not exist")]
    NoSlot {
        /// The slot that does not exist.
        slot: ExprSlot,
    },
    /// An edit would place a node into its own subtree.
    #[error("{node} cannot be placed into its own subtree")]
    ContainsItself {
        /// The node that would contain itself.
        node: NodeId,
    },
    /// An edit, [`Ast::commit`] or [`Ast::roll_back`] without an active
    /// transaction.
    #[error("no AST transaction is active")]
    NoTransaction,
    /// [`Ast::begin`] while a transaction is active (transactions do not
    /// nest), or a building method ([`Ast::add_module`],
    /// [`Ast::add_import`], [`Ast::add_function`],
    /// [`Ast::add_extern_function`], [`Ast::add_class`],
    /// [`Ast::add_comptime_block`]) inside a transaction.
    #[error("an AST transaction is already active")]
    TransactionActive,
    /// An allocation inside a transaction would adopt a node that existed
    /// before the transaction began, which a rollback could not restore.
    #[error("{node} existed before the active AST transaction and cannot be adopted inside it")]
    AdoptsOlderNode {
        /// The older node.
        node: NodeId,
    },
    /// [`Ast::add_module`] with the path of a module that the store already
    /// has.
    #[error("{module} already has this module path")]
    ModuleExists {
        /// The module that has the path.
        module: ModuleId,
    },
    /// A move of a declaration to a position in another module root;
    /// declarations move within their module.
    #[error("{node} cannot be moved into another module")]
    OtherModule {
        /// The moved declaration.
        node: NodeId,
    },
}

/// One arena: the nodes of one kind, their provenance and their parents,
/// all indexed by the ID's index.
///
/// Node data, provenance and parent are separate columns, in the manner of
/// ECS components, so that further per-node information can be added as
/// further columns without changing the node types.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Arena<T> {
    /// The node data.
    nodes: Vec<T>,
    /// The provenance of each node; always as long as `nodes`.
    provenance: Vec<Provenance>,
    /// The parent of each node, or `None` for a detached node; always as
    /// long as `nodes`.
    parents: Vec<Option<NodeId>>,
}

impl<T> Arena<T> {
    /// Creates an empty arena.
    const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            provenance: Vec::new(),
            parents: Vec::new(),
        }
    }

    /// Appends a detached node and returns its index, or `None` if all
    /// `u32` indices are in use.
    fn alloc(&mut self, node: T, provenance: Provenance) -> Option<u32> {
        let index = u32::try_from(self.nodes.len()).ok()?;
        self.nodes.push(node);
        self.provenance.push(provenance);
        self.parents.push(None);
        Some(index)
    }

    /// The node with the index.
    fn get(&self, index: u32) -> Option<&T> {
        self.nodes.get(usize::try_from(index).ok()?)
    }

    /// Mutable access to the node with the index.
    fn get_mut(&mut self, index: u32) -> Option<&mut T> {
        self.nodes.get_mut(usize::try_from(index).ok()?)
    }

    /// The provenance of the node with the index.
    fn provenance(&self, index: u32) -> Option<&Provenance> {
        self.provenance.get(usize::try_from(index).ok()?)
    }

    /// The parent entry of the node with the index (`None` inside for a
    /// detached node), or `None` if the node does not exist.
    fn parent(&self, index: u32) -> Option<&Option<NodeId>> {
        self.parents.get(usize::try_from(index).ok()?)
    }

    /// Mutable access to the parent entry of the node with the index.
    fn parent_mut(&mut self, index: u32) -> Option<&mut Option<NodeId>> {
        self.parents.get_mut(usize::try_from(index).ok()?)
    }
}

/// The root of one module (decision 0025, §11): its path, the provenance
/// of its file, its imports, its initializations and its declarations.
#[derive(Clone, PartialEq, Eq, Debug)]
struct ModuleRoot {
    /// The module path; empty for a single file.
    path: ModulePath,
    /// Provenance of the root: for a lowered module, the whole file.
    provenance: Provenance,
    /// The imports, in source order.
    imports: Vec<ImportId>,
    /// The initializations, in source order: at most one that is not a
    /// duplicate, the first (decision 0026, §1).
    inits: Vec<InitId>,
    /// The declarations, in order.
    items: Vec<DeclId>,
    /// The operator declarations, in source order (decision 0032, §5).
    operators: Vec<OperatorId>,
    /// The precedence declarations, in source order (decision 0032, §6).
    groups: Vec<PrecedenceId>,
    /// The prelude directive that counts, if written (decision 0033, §8).
    prelude: Option<PreludeDirective>,
}

/// The AST of a program, one store for all of its modules: one root per
/// module and arenas that own all nodes (decision 0025, §11).
///
/// A single source file is a store with one module whose path is empty.
/// See the [crate documentation](crate) for the ID scheme, the storage
/// design and an example.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ast {
    /// The module roots, indexed by [`ModuleId`].
    modules: Vec<ModuleRoot>,
    /// The module IDs in module-path order (decision 0025, §13).
    order: Vec<ModuleId>,
    /// All imports.
    imports: Arena<Import>,
    /// All initializations.
    inits: Arena<Init>,
    /// All function declarations.
    functions: Arena<Function>,
    /// All extern declarations.
    extern_functions: Arena<ExternFunction>,
    /// All compile-time blocks.
    comptime_blocks: Arena<ComptimeBlock>,
    /// All classes, declared and anonymous.
    classes: Arena<Class>,
    /// All fields.
    fields: Arena<Field>,
    /// All attributes.
    attributes: Arena<Attribute>,
    /// All parameter lists.
    param_lists: Arena<ParamList>,
    /// All parameters.
    params: Arena<Param>,
    /// All type expressions.
    type_exprs: Arena<TypeExpr>,
    /// All blocks.
    blocks: Arena<Block>,
    /// All expressions.
    exprs: Arena<Expr>,
    /// All statements.
    stmts: Arena<Stmt>,
    /// All bindings.
    bindings: Arena<Binding>,
    /// All operator declarations, with their provenance.
    operators: Vec<(OperatorDecl, Provenance)>,
    /// All precedence declarations, with their provenance.
    groups: Vec<(PrecedenceDecl, Provenance)>,
    /// The journals of the open transactions, at most one per module, the
    /// innermost (the one that edits are recorded in) last; empty outside
    /// a transaction.
    journals: Vec<transaction::Journal>,
    /// The referent of each name expression and type name that is a bound
    /// name of injected code (decision 0035, §6). An entry is added when
    /// its node is allocated and never removed: nodes are never freed, so
    /// a rollback needs no journal for it.
    referents: BTreeMap<NodeId, Referent>,
    /// The tokens of the operands of each operator use (decision 0034,
    /// §3), recorded by lowering. Like `referents`, an entry is added when
    /// its node is allocated and never removed.
    operand_tokens: BTreeMap<ExprId, Arc<[Vec<OperandToken>]>>,
    /// The root of the expansion of each operator use that semantic
    /// analysis expanded (decision 0034, §8): a detached subtree linked
    /// from the use. It is no edit: no transaction records it, and a new
    /// expansion of the use replaces the link (node IDs are never reused).
    expansions: BTreeMap<ExprId, ExprId>,
}

impl Default for Ast {
    fn default() -> Self {
        Self::new()
    }
}

impl Ast {
    /// Creates an AST without modules; [`Ast::add_module`] adds them.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            modules: Vec::new(),
            order: Vec::new(),
            imports: Arena::new(),
            inits: Arena::new(),
            functions: Arena::new(),
            extern_functions: Arena::new(),
            comptime_blocks: Arena::new(),
            classes: Arena::new(),
            fields: Arena::new(),
            attributes: Arena::new(),
            param_lists: Arena::new(),
            params: Arena::new(),
            type_exprs: Arena::new(),
            blocks: Arena::new(),
            exprs: Arena::new(),
            stmts: Arena::new(),
            bindings: Arena::new(),
            operators: Vec::new(),
            groups: Vec::new(),
            journals: Vec::new(),
            referents: BTreeMap::new(),
            operand_tokens: BTreeMap::new(),
            expansions: BTreeMap::new(),
        }
    }

    /// Adds a module root with the module path `path` and the provenance of
    /// its file (for a lowered module, the span of the whole file), without
    /// imports and declarations, and returns its ID.
    ///
    /// Module IDs are allocated in the order of the calls; [`Ast::modules`]
    /// lists the modules in module-path order, whatever that order is.
    /// This is a building method, like [`Ast::add_function`], so it is
    /// refused inside a transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::ModuleExists`] if a module has the path already, and
    /// [`AstError::TooManyNodes`] if the store has `u32::MAX` modules.
    pub fn add_module(
        &mut self,
        path: ModulePath,
        provenance: Provenance,
    ) -> Result<ModuleId, AstError> {
        if self.in_transaction() {
            return Err(AstError::TransactionActive);
        }
        let position = self
            .order
            .partition_point(|&module| self.module_path(module) < Some(&path));
        if let Some(&module) = self.order.get(position)
            && self.module_path(module) == Some(&path)
        {
            return Err(AstError::ModuleExists { module });
        }
        let id = u32::try_from(self.modules.len())
            .map(ModuleId::new)
            .map_err(|_| AstError::TooManyNodes {
                kind: NodeKind::Module,
            })?;
        self.modules.push(ModuleRoot {
            path,
            provenance,
            imports: Vec::new(),
            inits: Vec::new(),
            items: Vec::new(),
            operators: Vec::new(),
            groups: Vec::new(),
            prelude: None,
        });
        self.order.insert(position, id);
        Ok(id)
    }

    /// Allocates an import and appends it to the imports of the module root
    /// `module`.
    ///
    /// This is a building method, like [`Ast::add_function`]: imports are
    /// written in the file and have no edits (decision 0025, §6: an import
    /// in injected code is not supported), so it is refused inside a
    /// transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module does not exist, and
    /// [`AstError::TooManyNodes`] if the import arena is full.
    pub fn add_import(
        &mut self,
        module: ModuleId,
        import: Import,
        provenance: Provenance,
    ) -> Result<ImportId, AstError> {
        if self.in_transaction() {
            return Err(AstError::TransactionActive);
        }
        self.module_root(module)
            .ok_or_else(|| AstError::UnknownNode {
                node: module.into(),
            })?;
        let id =
            alloc(&mut self.imports, import, provenance, NodeKind::Import).map(ImportId::new)?;
        self.set_parent(id.into(), Some(module.into()))?;
        if let Some(root) = self.module_root_mut(module) {
            root.imports.push(id);
        }
        Ok(id)
    }

    /// Adds the operator declaration `decl`, written at `provenance`, to
    /// the module root `module` (decision 0032, §5).
    ///
    /// This is a building method, like [`Ast::add_import`]: operator
    /// declarations are written in the file (in generated code they are
    /// not supported), so it is refused inside a transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module does not exist, and
    /// [`AstError::TooManyNodes`] if the program has `u32::MAX` operator
    /// declarations.
    pub fn add_operator(
        &mut self,
        module: ModuleId,
        decl: OperatorDecl,
        provenance: Provenance,
    ) -> Result<OperatorId, AstError> {
        self.check_building(module)?;
        let id = u32::try_from(self.operators.len())
            .map(OperatorId::new)
            .map_err(|_| AstError::TooManyNodes {
                kind: NodeKind::Module,
            })?;
        self.operators.push((decl, provenance));
        if let Some(root) = self.module_root_mut(module) {
            root.operators.push(id);
        }
        Ok(id)
    }

    /// Adds the precedence declaration `decl`, written at `provenance`, to
    /// the module root `module` (decision 0032, §6), like
    /// [`Ast::add_operator`].
    ///
    /// # Errors
    ///
    /// As for [`Ast::add_operator`].
    pub fn add_precedence(
        &mut self,
        module: ModuleId,
        decl: PrecedenceDecl,
        provenance: Provenance,
    ) -> Result<PrecedenceId, AstError> {
        self.check_building(module)?;
        let id = u32::try_from(self.groups.len())
            .map(PrecedenceId::new)
            .map_err(|_| AstError::TooManyNodes {
                kind: NodeKind::Module,
            })?;
        self.groups.push((decl, provenance));
        if let Some(root) = self.module_root_mut(module) {
            root.groups.push(id);
        }
        Ok(id)
    }

    /// Sets the prelude directive of the module root `module` (decision
    /// 0033, §8), a building method like [`Ast::add_operator`].
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction and
    /// [`AstError::UnknownNode`] if the module does not exist.
    pub fn set_prelude(
        &mut self,
        module: ModuleId,
        directive: PreludeDirective,
    ) -> Result<(), AstError> {
        self.check_building(module)?;
        if let Some(root) = self.module_root_mut(module) {
            root.prelude = Some(directive);
        }
        Ok(())
    }

    /// Allocates an initialization and appends it to the initializations of
    /// the module root `module` (decision 0026, §1).
    ///
    /// This is a building method, like [`Ast::add_import`]: initializations
    /// are written in the file and have no edits (an injected one is not
    /// supported), so it is refused inside a transaction. The root keeps
    /// every initialization it is given, also a second one, which the
    /// caller [marks](Init::duplicate).
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module or the body does not exist,
    /// [`AstError::Attached`] if the body already has a parent, and
    /// [`AstError::TooManyNodes`] if the initialization arena is full.
    pub fn add_init(
        &mut self,
        module: ModuleId,
        init: Init,
        provenance: Provenance,
    ) -> Result<InitId, AstError> {
        self.check_building(module)?;
        let children = [init.body().into()];
        self.check_children(&children)?;
        let id = alloc(&mut self.inits, init, provenance, NodeKind::Init).map(InitId::new)?;
        self.adopt(&children, id.into())?;
        self.set_parent(id.into(), Some(module.into()))?;
        if let Some(root) = self.module_root_mut(module) {
            root.inits.push(id);
        }
        Ok(id)
    }

    /// Appends the allocated, detached declaration `decl` to the
    /// declarations of the module root `module`, for the building methods.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the module does not exist.
    fn append_decl(&mut self, module: ModuleId, decl: DeclId) -> Result<(), AstError> {
        let root = self
            .module_root_mut(module)
            .ok_or_else(|| AstError::UnknownNode {
                node: module.into(),
            })?;
        root.items.push(decl);
        self.set_parent(decl.into(), Some(module.into()))
    }

    /// Checks that a building method may add a declaration to `module`: no
    /// transaction is active and the module exists.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction and
    /// [`AstError::UnknownNode`] if the module does not exist.
    fn check_building(&self, module: ModuleId) -> Result<(), AstError> {
        if self.in_transaction() {
            return Err(AstError::TransactionActive);
        }
        self.module_root(module)
            .map(|_| ())
            .ok_or_else(|| AstError::UnknownNode {
                node: module.into(),
            })
    }

    /// The root of `module`, or `None` if it does not exist.
    fn module_root(&self, module: ModuleId) -> Option<&ModuleRoot> {
        self.modules.get(usize::try_from(module.index()).ok()?)
    }

    /// Mutable access to the root of `module`.
    fn module_root_mut(&mut self, module: ModuleId) -> Option<&mut ModuleRoot> {
        self.modules.get_mut(usize::try_from(module.index()).ok()?)
    }

    /// Allocates a function declaration, appends it to the declarations of
    /// the module root `module` and returns its ID.
    ///
    /// This is the building method that lowering uses; to create a
    /// declaration without attaching it, use [`Ast::alloc_function`]. It is
    /// not an edit and is not journaled, so it is refused inside a
    /// transaction, where [`Ast::alloc_function`] and [`Ast::insert_decl`]
    /// attach a declaration.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module, the parameter list, the
    /// return type or the body does not exist, [`AstError::Attached`] if one
    /// of them already has a parent, and [`AstError::TooManyNodes`] if the
    /// function arena is full.
    pub fn add_function(
        &mut self,
        module: ModuleId,
        function: Function,
        provenance: Provenance,
    ) -> Result<FunctionId, AstError> {
        self.check_building(module)?;
        let id = self.alloc_function(function, provenance)?;
        self.append_decl(module, id.into())?;
        Ok(id)
    }

    /// Allocates a detached function declaration and returns its ID.
    ///
    /// The declaration is not part of a module root until
    /// [`Ast::insert_decl`] attaches it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the parameter list, return type
    /// or body does not exist, [`AstError::Attached`] if one of them already
    /// has a parent, and [`AstError::TooManyNodes`] if the function arena is
    /// full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if one
    /// of them existed before the transaction began.
    pub fn alloc_function(
        &mut self,
        function: Function,
        provenance: Provenance,
    ) -> Result<FunctionId, AstError> {
        let children: Vec<NodeId> = attribute_children(function.attributes())
            .chain([
                function.params().into(),
                function.return_type().into(),
                function.body().into(),
            ])
            .collect();
        self.check_children(&children)?;
        let id = alloc(
            &mut self.functions,
            function,
            provenance,
            NodeKind::Function,
        )
        .map(FunctionId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates an extern declaration, appends it to the declarations of
    /// the module root `module` and returns its ID.
    ///
    /// This is the building method that lowering uses, like
    /// [`Ast::add_function`]; to create a declaration without attaching it,
    /// use [`Ast::alloc_extern_function`]. It is refused inside a
    /// transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module, the parameter list or the
    /// return type does not exist, [`AstError::Attached`] if one of them
    /// already has a parent, and [`AstError::TooManyNodes`] if the extern
    /// declaration arena is full.
    pub fn add_extern_function(
        &mut self,
        module: ModuleId,
        function: ExternFunction,
        provenance: Provenance,
    ) -> Result<ExternFunctionId, AstError> {
        self.check_building(module)?;
        let id = self.alloc_extern_function(function, provenance)?;
        self.append_decl(module, id.into())?;
        Ok(id)
    }

    /// Allocates a detached extern declaration and returns its ID.
    ///
    /// The declaration is not part of a module root until
    /// [`Ast::insert_decl`] attaches it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the parameter list or return
    /// type does not exist, [`AstError::Attached`] if one of them already
    /// has a parent, and [`AstError::TooManyNodes`] if the extern
    /// declaration arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if one
    /// of them existed before the transaction began.
    pub fn alloc_extern_function(
        &mut self,
        function: ExternFunction,
        provenance: Provenance,
    ) -> Result<ExternFunctionId, AstError> {
        let children: Vec<NodeId> = attribute_children(function.attributes())
            .chain([function.params().into(), function.return_type().into()])
            .collect();
        self.check_children(&children)?;
        let id = alloc(
            &mut self.extern_functions,
            function,
            provenance,
            NodeKind::ExternFunction,
        )
        .map(ExternFunctionId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a compile-time block, appends it to the declarations of
    /// the module root `module` and returns its ID.
    ///
    /// This is the building method that lowering uses, like
    /// [`Ast::add_function`]; to create a block without attaching it, use
    /// [`Ast::alloc_comptime_block`]. It is refused inside a transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module or the body does not exist,
    /// [`AstError::Attached`] if the body already has a parent, and
    /// [`AstError::TooManyNodes`] if the compile-time block arena is full.
    pub fn add_comptime_block(
        &mut self,
        module: ModuleId,
        block: ComptimeBlock,
        provenance: Provenance,
    ) -> Result<ComptimeBlockId, AstError> {
        self.check_building(module)?;
        let id = self.alloc_comptime_block(block, provenance)?;
        self.append_decl(module, id.into())?;
        Ok(id)
    }

    /// Allocates a detached compile-time block and returns its ID.
    ///
    /// The block is not part of a module root until [`Ast::insert_decl`]
    /// attaches it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the body does not exist,
    /// [`AstError::Attached`] if it already has a parent, and
    /// [`AstError::TooManyNodes`] if the compile-time block arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if the
    /// body existed before the transaction began.
    pub fn alloc_comptime_block(
        &mut self,
        block: ComptimeBlock,
        provenance: Provenance,
    ) -> Result<ComptimeBlockId, AstError> {
        let children = [block.body().into()];
        self.check_children(&children)?;
        let id = alloc(
            &mut self.comptime_blocks,
            block,
            provenance,
            NodeKind::ComptimeBlock,
        )
        .map(ComptimeBlockId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a class declaration, appends it to the declarations of the
    /// module root `module` and returns its ID.
    ///
    /// This is the building method that lowering uses, like
    /// [`Ast::add_function`]; to create a class without attaching it, use
    /// [`Ast::alloc_class`]. It is refused inside a transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] inside a transaction,
    /// [`AstError::UnknownNode`] if the module does not exist, and the
    /// errors of [`Ast::alloc_class`].
    pub fn add_class(
        &mut self,
        module: ModuleId,
        class: Class,
        provenance: Provenance,
    ) -> Result<ClassId, AstError> {
        self.check_building(module)?;
        let id = self.alloc_class(class, provenance)?;
        self.append_decl(module, id.into())?;
        Ok(id)
    }

    /// Allocates a detached class, declared or anonymous, and returns its
    /// ID; its members become its children.
    ///
    /// A declared class is not part of a module root until
    /// [`Ast::insert_decl`] attaches it; an anonymous class becomes part of
    /// the program when an [`Expr::Class`] refers to it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if a member does not exist,
    /// [`AstError::Attached`] if one already has a parent or occurs twice,
    /// and [`AstError::TooManyNodes`] if the class arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if a
    /// member existed before the transaction began.
    pub fn alloc_class(
        &mut self,
        class: Class,
        provenance: Provenance,
    ) -> Result<ClassId, AstError> {
        let children: Vec<NodeId> = attribute_children(class.attributes())
            .chain(class.members().iter().map(|&member| member.into()))
            .collect();
        self.check_children(&children)?;
        let id = alloc(&mut self.classes, class, provenance, NodeKind::Class).map(ClassId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Makes `members` the members of `class`, an anonymous class that
    /// lowering allocated without members, so that nested anonymous classes
    /// are lowered without recursion.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the class or a member does not
    /// exist, [`AstError::Attached`] if a member already has a parent or
    /// occurs twice, and, inside a transaction,
    /// [`AstError::AdoptsOlderNode`] if a member existed before the
    /// transaction began.
    pub(crate) fn fill_class(
        &mut self,
        class: ClassId,
        members: Vec<MemberId>,
    ) -> Result<(), AstError> {
        let children: Vec<NodeId> = members.iter().map(|&member| member.into()).collect();
        self.check_children(&children)?;
        let node = self
            .classes
            .get_mut(class.index())
            .ok_or_else(|| AstError::UnknownNode { node: class.into() })?;
        node.members_mut().extend(members);
        self.adopt(&children, class.into())
    }

    /// Allocates a field and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the type position does not
    /// exist, [`AstError::Attached`] if it already has a parent, and
    /// [`AstError::TooManyNodes`] if the field arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if the
    /// type position existed before the transaction began.
    pub fn alloc_field(
        &mut self,
        field: Field,
        provenance: Provenance,
    ) -> Result<FieldId, AstError> {
        let children: Vec<NodeId> = attribute_children(field.attributes())
            .chain([field.ty().into()])
            .collect();
        self.check_children(&children)?;
        let id = alloc(&mut self.fields, field, provenance, NodeKind::Field).map(FieldId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates an attribute (decision 0036, §7) and returns its ID. It
    /// becomes a child of the declaration or member that is allocated with
    /// it in its attribute list.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TooManyNodes`] if the attribute arena is full.
    pub fn alloc_attribute(
        &mut self,
        attribute: Attribute,
        provenance: Provenance,
    ) -> Result<AttributeId, AstError> {
        alloc(
            &mut self.attributes,
            attribute,
            provenance,
            NodeKind::Attribute,
        )
        .map(AttributeId::new)
    }

    /// Allocates a parameter list and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if a parameter does not exist,
    /// [`AstError::Attached`] if one already has a parent or occurs twice,
    /// and [`AstError::TooManyNodes`] if the parameter list arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if a
    /// parameter existed before the transaction began.
    pub fn alloc_param_list(
        &mut self,
        params: ParamList,
        provenance: Provenance,
    ) -> Result<ParamListId, AstError> {
        let children: Vec<NodeId> = params.params().iter().map(|&param| param.into()).collect();
        self.check_children(&children)?;
        let id = alloc(
            &mut self.param_lists,
            params,
            provenance,
            NodeKind::ParamList,
        )
        .map(ParamListId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a parameter and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the type does not exist,
    /// [`AstError::Attached`] if it already has a parent, and
    /// [`AstError::TooManyNodes`] if the parameter arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if the
    /// type existed before the transaction began.
    pub fn alloc_param(
        &mut self,
        param: Param,
        provenance: Provenance,
    ) -> Result<ParamId, AstError> {
        let children = [param.ty().into()];
        self.check_children(&children)?;
        let id = alloc(&mut self.params, param, provenance, NodeKind::Param).map(ParamId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a type expression and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the expression of a
    /// [`TypeExpr::Expr`] does not exist, [`AstError::Attached`] if it
    /// already has a parent, and [`AstError::TooManyNodes`] if the type
    /// expression arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if the
    /// expression existed before the transaction began.
    pub fn alloc_type_expr(
        &mut self,
        type_expr: TypeExpr,
        provenance: Provenance,
    ) -> Result<TypeExprId, AstError> {
        let children: Vec<NodeId> = match &type_expr {
            TypeExpr::Expr(expr) => vec![(*expr).into()],
            TypeExpr::Name(_) | TypeExpr::Error => Vec::new(),
        };
        self.check_children(&children)?;
        let id = alloc(
            &mut self.type_exprs,
            type_expr,
            provenance,
            NodeKind::TypeExpr,
        )
        .map(TypeExprId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a block and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if a statement or the tail
    /// expression does not exist, [`AstError::Attached`] if one of them
    /// already has a parent or occurs twice, and [`AstError::TooManyNodes`]
    /// if the block arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if one
    /// of them existed before the transaction began.
    pub fn alloc_block(
        &mut self,
        block: Block,
        provenance: Provenance,
    ) -> Result<BlockId, AstError> {
        let children: Vec<NodeId> = block
            .statements()
            .iter()
            .map(|&statement| statement.into())
            .chain(block.tail().map(NodeId::from))
            .collect();
        self.check_children(&children)?;
        let id = alloc(&mut self.blocks, block, provenance, NodeKind::Block).map(BlockId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates an expression and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if a node that `expr` refers to (the
    /// callee or an argument of a call, the operand of a compile-time
    /// expression, the body of an unsafe block, the expression of a splice,
    /// the left side of a path, the class of an anonymous class
    /// expression, the inner expression of a group or an operand of an
    /// operator application) does not exist, [`AstError::Attached`] if
    /// one of them already has a parent or occurs twice, and
    /// [`AstError::TooManyNodes`] if the expression arena is full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if one
    /// of them existed before the transaction began.
    pub fn alloc_expr(&mut self, expr: Expr, provenance: Provenance) -> Result<ExprId, AstError> {
        let children: Vec<NodeId> = match &expr {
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
        };
        self.check_children(&children)?;
        let id = alloc(&mut self.exprs, expr, provenance, NodeKind::Expr).map(ExprId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a statement and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the binding or the initializer
    /// of a `comptime let` or the expression of an expression statement
    /// does not exist, [`AstError::Attached`] if one of them already has a
    /// parent, and [`AstError::TooManyNodes`] if the statement arena is
    /// full.
    ///
    /// Inside a transaction, returns [`AstError::AdoptsOlderNode`] if one
    /// of them existed before the transaction began.
    pub fn alloc_stmt(&mut self, stmt: Stmt, provenance: Provenance) -> Result<StmtId, AstError> {
        let children: Vec<NodeId> = match &stmt {
            Stmt::ComptimeLet {
                binding,
                initializer,
            } => vec![(*binding).into(), (*initializer).into()],
            Stmt::Expr { expr } => vec![(*expr).into()],
        };
        self.check_children(&children)?;
        let id = alloc(&mut self.stmts, stmt, provenance, NodeKind::Stmt).map(StmtId::new)?;
        self.adopt(&children, id.into())?;
        Ok(id)
    }

    /// Allocates a binding and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TooManyNodes`] if the binding arena is full.
    pub fn alloc_binding(
        &mut self,
        binding: Binding,
        provenance: Provenance,
    ) -> Result<BindingId, AstError> {
        alloc(&mut self.bindings, binding, provenance, NodeKind::Binding).map(BindingId::new)
    }

    /// The modules of the store, in module-path order (decision 0025,
    /// §13); for a single file, its one module.
    pub fn modules(&self) -> impl Iterator<Item = ModuleId> {
        self.order.iter().copied()
    }

    /// The module path of `module`, or `None` if it does not exist.
    #[must_use]
    pub fn module_path(&self, module: ModuleId) -> Option<&ModulePath> {
        self.module_root(module).map(|root| &root.path)
    }

    /// The module with the path, or `None` if the store has none.
    #[must_use]
    pub fn module_by_path(&self, path: &ModulePath) -> Option<ModuleId> {
        let position = self
            .order
            .binary_search_by(|&module| self.module_path(module).cmp(&Some(path)))
            .ok()?;
        self.order.get(position).copied()
    }

    /// The module whose root `node` is attached to, directly (an import or
    /// a declaration) or through its ancestors; the module itself for a
    /// module root.
    ///
    /// `None` for a node that does not exist and for a node in a detached
    /// subtree, such as a removed declaration, a declaration that a
    /// compile-time block injected before it is inserted, or the members of
    /// an anonymous class that no expression refers to.
    #[must_use]
    pub fn module_of(&self, node: impl Into<NodeId>) -> Option<ModuleId> {
        let mut current = node.into();
        loop {
            if let NodeId::Module(module) = current {
                return self.module_root(module).map(|_| module);
            }
            current = self.parent_of(current).ok()??;
        }
    }

    /// The imports of the module root `module` with their IDs, in source
    /// order; none if the module does not exist.
    pub fn imports(&self, module: ModuleId) -> impl Iterator<Item = (ImportId, &Import)> {
        // Every import of a root is an allocated node, so the lookup
        // succeeds.
        self.module_root(module)
            .map_or(&[][..], |root| &root.imports)
            .iter()
            .filter_map(|&id| Some((id, self.imports.get(id.index())?)))
    }

    /// The operator declarations of the module root `module` with their
    /// IDs, in source order.
    pub fn operators(&self, module: ModuleId) -> impl Iterator<Item = (OperatorId, &OperatorDecl)> {
        self.module_root(module)
            .map_or(&[][..], |root| &root.operators)
            .iter()
            .filter_map(|&id| Some((id, self.operator(id)?)))
    }

    /// The operator declaration with the ID, or `None` if it does not
    /// exist.
    #[must_use]
    pub fn operator(&self, id: OperatorId) -> Option<&OperatorDecl> {
        self.operators
            .get(usize::try_from(id.index()).ok()?)
            .map(|(decl, _)| decl)
    }

    /// The provenance of the operator declaration with the ID.
    #[must_use]
    pub fn operator_provenance(&self, id: OperatorId) -> Option<&Provenance> {
        self.operators
            .get(usize::try_from(id.index()).ok()?)
            .map(|(_, provenance)| provenance)
    }

    /// The precedence declarations of the module root `module` with their
    /// IDs, in source order.
    pub fn precedence_decls(
        &self,
        module: ModuleId,
    ) -> impl Iterator<Item = (PrecedenceId, &PrecedenceDecl)> {
        self.module_root(module)
            .map_or(&[][..], |root| &root.groups)
            .iter()
            .filter_map(|&id| Some((id, self.precedence(id)?)))
    }

    /// The precedence declaration with the ID, or `None` if it does not
    /// exist.
    #[must_use]
    pub fn precedence(&self, id: PrecedenceId) -> Option<&PrecedenceDecl> {
        self.groups
            .get(usize::try_from(id.index()).ok()?)
            .map(|(decl, _)| decl)
    }

    /// The provenance of the precedence declaration with the ID.
    #[must_use]
    pub fn precedence_provenance(&self, id: PrecedenceId) -> Option<&Provenance> {
        self.groups
            .get(usize::try_from(id.index()).ok()?)
            .map(|(_, provenance)| provenance)
    }

    /// The prelude directive of the module root `module`, if written
    /// (decision 0033, §8).
    #[must_use]
    pub fn prelude(&self, module: ModuleId) -> Option<&PreludeDirective> {
        self.module_root(module)?.prelude.as_ref()
    }

    /// The import with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn import(&self, id: ImportId) -> Option<&Import> {
        self.imports.get(id.index())
    }

    /// The initializations of the module root `module` with their IDs, in
    /// source order: at most one that is not a
    /// [duplicate](Init::is_duplicate), the first; none if the module does
    /// not exist or has none (decision 0026, §1).
    pub fn inits(&self, module: ModuleId) -> impl Iterator<Item = (InitId, &Init)> {
        // Every initialization of a root is an allocated node, so the
        // lookup succeeds.
        self.module_root(module)
            .map_or(&[][..], |root| &root.inits)
            .iter()
            .filter_map(|&id| Some((id, self.inits.get(id.index())?)))
    }

    /// The initialization with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn init(&self, id: InitId) -> Option<&Init> {
        self.inits.get(id.index())
    }

    /// The declarations of the module root `module`, functions, extern
    /// declarations, classes and compile-time blocks, in their order in the
    /// root (source order for a lowered module); none if the module does not
    /// exist.
    ///
    /// Detached declarations are not part of a module root and are not
    /// included.
    pub fn decls(&self, module: ModuleId) -> impl Iterator<Item = DeclId> {
        self.items(module).iter().copied()
    }

    /// The declarations of the module root `module`, empty if the module does
    /// not exist.
    fn items(&self, module: ModuleId) -> &[DeclId] {
        self.module_root(module).map_or(&[], |root| &root.items)
    }

    /// The function declarations of the module root `module` with their
    /// IDs, in their order in the root (source order for a lowered module).
    ///
    /// Detached declarations are not part of a module root and are not
    /// included; they are still available through [`Ast::function`].
    pub fn functions(&self, module: ModuleId) -> impl Iterator<Item = (FunctionId, &Function)> {
        // Every item is an allocated node, so the lookup succeeds.
        self.items(module).iter().filter_map(|&decl| match decl {
            DeclId::Function(id) => Some((id, self.functions.get(id.index())?)),
            DeclId::ExternFunction(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_) => None,
        })
    }

    /// The extern declarations of the module root `module` with their IDs,
    /// in their order in the root (source order for a lowered module).
    ///
    /// Detached declarations are not part of a module root and are not
    /// included; they are still available through [`Ast::extern_function`].
    pub fn extern_functions(
        &self,
        module: ModuleId,
    ) -> impl Iterator<Item = (ExternFunctionId, &ExternFunction)> {
        // Every item is an allocated node, so the lookup succeeds.
        self.items(module).iter().filter_map(|&decl| match decl {
            DeclId::ExternFunction(id) => Some((id, self.extern_functions.get(id.index())?)),
            DeclId::Function(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_) => None,
        })
    }

    /// The class declarations of the module root `module` with their IDs,
    /// in their order in the root (source order for a lowered module).
    ///
    /// Detached classes and anonymous classes are not part of a module root
    /// and are not included; they are still available through
    /// [`Ast::class`].
    pub fn classes(&self, module: ModuleId) -> impl Iterator<Item = (ClassId, &Class)> {
        // Every item is an allocated node, so the lookup succeeds.
        self.items(module).iter().filter_map(|&decl| match decl {
            DeclId::Class(id) => Some((id, self.classes.get(id.index())?)),
            DeclId::Function(_) | DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => None,
        })
    }

    /// The compile-time blocks of the module root `module` with their IDs,
    /// in their order in the root (source order for a lowered module).
    ///
    /// Detached blocks are not part of a module root and are not included;
    /// they are still available through [`Ast::comptime_block`].
    pub fn comptime_blocks(
        &self,
        module: ModuleId,
    ) -> impl Iterator<Item = (ComptimeBlockId, &ComptimeBlock)> {
        // Every item is an allocated node, so the lookup succeeds.
        self.items(module).iter().filter_map(|&decl| match decl {
            DeclId::ComptimeBlock(id) => Some((id, self.comptime_blocks.get(id.index())?)),
            DeclId::Function(_) | DeclId::ExternFunction(_) | DeclId::Class(_) => None,
        })
    }

    /// The function declaration with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn function(&self, id: FunctionId) -> Option<&Function> {
        self.functions.get(id.index())
    }

    /// The extern declaration with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn extern_function(&self, id: ExternFunctionId) -> Option<&ExternFunction> {
        self.extern_functions.get(id.index())
    }

    /// The compile-time block with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn comptime_block(&self, id: ComptimeBlockId) -> Option<&ComptimeBlock> {
        self.comptime_blocks.get(id.index())
    }

    /// The class, declared or anonymous, with the ID, or `None` if it does
    /// not exist.
    #[must_use]
    pub fn class(&self, id: ClassId) -> Option<&Class> {
        self.classes.get(id.index())
    }

    /// The field with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn field(&self, id: FieldId) -> Option<&Field> {
        self.fields.get(id.index())
    }

    /// The attribute with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn attribute(&self, id: AttributeId) -> Option<&Attribute> {
        self.attributes.get(id.index())
    }

    /// The declared name of the function, extern declaration or class
    /// `id`, or `None` if the declaration does not exist, has no name (from
    /// erroneous source) or is a compile-time block, which has none.
    #[must_use]
    pub fn decl_name(&self, id: DeclId) -> Option<&Ident> {
        match id {
            DeclId::Function(id) => self.function(id)?.name(),
            DeclId::ExternFunction(id) => self.extern_function(id)?.name(),
            DeclId::Class(id) => self.class(id)?.name(),
            DeclId::ComptimeBlock(_) => None,
        }
    }

    /// The name of a compile-time block in diagnostics, dumps and internal
    /// errors: `comptime@L:C`, the one-based line and column of its
    /// `comptime` keyword (decision 0013, §1), qualified by the path of
    /// its module in a project: `a::comptime@5:1` (decision
    /// 0025-modules-imports-and-the-scheduler, §10). A block of the module
    /// with the empty path, a single file, is not qualified.
    ///
    /// The name is derived from the start of the block's provenance with
    /// `lines`, the line index of the text of the block's file; it is not
    /// stored. If the block does not exist, has no source span or its start
    /// is not a position of `lines`, the name is `comptime@?:?`.
    #[must_use]
    pub fn comptime_block_name(&self, id: ComptimeBlockId, lines: &LineIndex) -> String {
        self.qualified_name(
            id,
            comptime_name(
                self.provenance(id)
                    .and_then(Provenance::span)
                    .and_then(|span| lines.line_col(span.range().start()).ok()),
            ),
        )
    }

    /// `name` qualified by the path of the module of `node`, `a::b::name`,
    /// or `name` itself if the node belongs to the module with the empty
    /// path or to no module (decision
    /// 0025-modules-imports-and-the-scheduler, §10).
    #[must_use]
    pub fn qualified_name(&self, node: impl Into<NodeId>, name: String) -> String {
        match self
            .module_of(node)
            .and_then(|module| self.module_path(module))
            .filter(|path| !path.is_empty())
        {
            Some(path) => format!("{path}::{name}"),
            None => name,
        }
    }

    /// The origin of an injected node, such as a declaration or a member,
    /// in dumps (decision 0014-transactions-and-compile-time-blocks, §1):
    /// the name of the originating compile-time block
    /// ([`comptime_block_name`]) and the one-based line and column of the
    /// start of the `inject` call, as `comptime@1:1 at 1:12`. The dumps show
    /// it as `injected by comptime@1:1 at 1:12`.
    ///
    /// `None` if the node does not exist or was not injected
    /// ([`Provenance::injection`]). If the start of the call is not a
    /// position of `lines`, the position is `?:?`.
    ///
    /// [`comptime_block_name`]: Self::comptime_block_name
    #[must_use]
    pub fn injection_origin(&self, id: impl Into<NodeId>, lines: &LineIndex) -> Option<String> {
        let (origin, call) = self.provenance(id)?.injection()?;
        let position = lines
            .line_col(call.range().start())
            .map_or_else(|_| "?:?".to_owned(), |line_col| line_col.to_string());
        Some(format!("{} at {position}", self.origin_name(origin, lines)))
    }

    /// The name of the run `origin` in dumps and diagnostics: the
    /// [name of the block](Self::comptime_block_name), the
    /// [name of the hook unit](Self::hook_unit_name) or the
    /// [name of the attribute unit](Self::attribute_unit_name).
    #[must_use]
    pub fn origin_name(&self, origin: Origin, lines: &LineIndex) -> String {
        match origin {
            Origin::Block(block) => self.comptime_block_name(block, lines),
            Origin::Hook {
                registration,
                class,
            } => self.hook_unit_name(registration, class, Some(lines)),
            Origin::Attribute { attribute, class } => {
                self.attribute_unit_name(attribute, class, Some(lines))
            }
        }
    }

    /// The name of the hook unit of the registration `registration`, the
    /// call of `on_class_complete`, for the class `class` (decision
    /// 0026-initialization-hooks-and-edit-ownership, §9): `Point::hook@6:5`,
    /// the class's name and the one-based line and column of the start of
    /// the call in `lines`, the line index of the call's file, qualified by
    /// the class's module path in a project (`shapes::Point::hook@6:5`). A
    /// class without a name is `?`, a position without `lines` or that
    /// `lines` lacks `?:?`.
    #[must_use]
    pub fn hook_unit_name(
        &self,
        registration: ExprId,
        class: ClassId,
        lines: Option<&LineIndex>,
    ) -> String {
        let class_name = self
            .class(class)
            .and_then(Class::name)
            .map_or_else(|| "?".to_owned(), |name| name.text().to_owned());
        let position = self
            .provenance(registration)
            .and_then(Provenance::span)
            .and_then(|span| lines?.line_col(span.range().start()).ok())
            .map_or_else(|| "?:?".to_owned(), |line_col| line_col.to_string());
        self.qualified_name(class, format!("{class_name}::hook@{position}"))
    }

    /// The name of the attribute unit of the attribute `attribute` for the
    /// class `class` (decision 0036-attributes, §11): `Point::attribute@1:3`,
    /// the class's name and the one-based line and column of the start of
    /// the attribute's path (its first segment) in `lines`, the line index
    /// of the file that holds the path, qualified by the class's module
    /// path in a project (`shapes::Point::attribute@1:3`). For an attribute
    /// in injected tokens, the position is in the file of the literal. A
    /// class without a name is `?`, a position without `lines` or that
    /// `lines` lacks `?:?`.
    #[must_use]
    pub fn attribute_unit_name(
        &self,
        attribute: AttributeId,
        class: ClassId,
        lines: Option<&LineIndex>,
    ) -> String {
        let class_name = self
            .class(class)
            .and_then(Class::name)
            .map_or_else(|| "?".to_owned(), |name| name.text().to_owned());
        let position = self
            .attribute_path_start(attribute)
            .and_then(|span| lines?.line_col(span.range().start()).ok())
            .map_or_else(|| "?:?".to_owned(), |line_col| line_col.to_string());
        self.qualified_name(class, format!("{class_name}::attribute@{position}"))
    }

    /// The span of the first segment of the path of the attribute
    /// `attribute`, which names its unit; `None` if the attribute does not
    /// exist or its path has no source text.
    #[must_use]
    pub fn attribute_path_start(&self, attribute: AttributeId) -> Option<Span> {
        self.attribute(attribute)?
            .path()
            .first()
            .and_then(|segment| segment.provenance().span())
    }

    /// The note that the dumps add to an injected declaration or member:
    /// `injected by comptime@1:1 at 1:12`, the [`injection_origin`] of the
    /// node after `injected by`.
    ///
    /// `None` if the node does not exist or was not injected.
    ///
    /// [`injection_origin`]: Self::injection_origin
    #[must_use]
    pub fn injection_note(&self, id: impl Into<NodeId>, lines: &LineIndex) -> Option<String> {
        self.injection_origin(id, lines)
            .map(|origin| format!("injected by {origin}"))
    }

    /// The [injection note](Self::injection_note) of a node of a program of
    /// several files (decision 0026-initialization-hooks-and-edit-ownership,
    /// §14): each position is derived with the line index of its own file,
    /// `lines(file)`, so that the name of a hook unit has the position of
    /// its registration even if the `inject` call lies in another file. If
    /// the call lies in another file than the node's module, the position of
    /// the call starts with the file's name, `file_name(file)`: `injected by
    /// shapes::Point::hook@6:5 at src/derive.bs:2:5`.
    ///
    /// `None` if the node does not exist or was not injected. A position
    /// without a line index, or that the line index lacks, is `?:?`; a file
    /// without a name is left out.
    #[must_use]
    pub fn injection_note_in<'a>(
        &self,
        id: impl Into<NodeId>,
        lines: impl Fn(FileId) -> Option<&'a LineIndex>,
        file_name: impl Fn(FileId) -> Option<&'a str>,
    ) -> Option<String> {
        let id = id.into();
        let (origin, call) = self.provenance(id)?.injection()?;
        let line_col = |span: Span| lines(span.file())?.line_col(span.range().start()).ok();
        let mut position = line_col(call).map_or_else(|| "?:?".to_owned(), |at| at.to_string());
        let module_file = self
            .module_of(id)
            .and_then(|module| self.provenance(module))
            .and_then(Provenance::span)
            .map(Span::file);
        if module_file != Some(call.file())
            && let Some(file) = file_name(call.file())
        {
            position = format!("{file}:{position}");
        }
        let name = match origin {
            Origin::Block(block) => self.qualified_name(
                block,
                comptime_name(
                    self.provenance(block)
                        .and_then(Provenance::span)
                        .and_then(line_col),
                ),
            ),
            Origin::Hook {
                registration,
                class,
            } => self.hook_unit_name(
                registration,
                class,
                self.provenance(registration)
                    .and_then(Provenance::span)
                    .and_then(|span| lines(span.file())),
            ),
            Origin::Attribute { attribute, class } => self.attribute_unit_name(
                attribute,
                class,
                self.attribute_path_start(attribute)
                    .and_then(|span| lines(span.file())),
            ),
        };
        Some(format!("injected by {name} at {position}"))
    }

    /// The parameter list with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn param_list(&self, id: ParamListId) -> Option<&ParamList> {
        self.param_lists.get(id.index())
    }

    /// The parameters of the parameter list with the ID, in order; none if
    /// the list does not exist.
    #[must_use]
    pub fn params(&self, id: ParamListId) -> &[ParamId] {
        self.param_list(id).map_or(&[], ParamList::params)
    }

    /// The parameter with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn param(&self, id: ParamId) -> Option<&Param> {
        self.params.get(id.index())
    }

    /// The type expression with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn type_expr(&self, id: TypeExprId) -> Option<&TypeExpr> {
        self.type_exprs.get(id.index())
    }

    /// The block with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&Block> {
        self.blocks.get(id.index())
    }

    /// The expression with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn expr(&self, id: ExprId) -> Option<&Expr> {
        self.exprs.get(id.index())
    }

    /// The ID of the expression at position `index` of its arena
    /// ([`ExprId::index`]), if one is allocated there: for example the use
    /// whose index an expanded node's span carries as its tag
    /// ([`Provenance::Expanded`]).
    #[must_use]
    pub fn expr_at(&self, index: u32) -> Option<ExprId> {
        let id = ExprId::new(index);
        self.expr(id).is_some().then_some(id)
    }

    /// The IDs of all expressions, attached or detached, in allocation
    /// order.
    pub fn all_exprs(&self) -> impl Iterator<Item = ExprId> + use<> {
        let count = u32::try_from(self.exprs.nodes.len()).unwrap_or(u32::MAX);
        (0..count).map(ExprId::new)
    }

    /// The expression inside any number of [groups](Expr::Group) around
    /// `id`: `id` itself unless it is a group, the inner expression of
    /// `(f)`, and `f` for `((f))` (decision 0032, §11). Semantic analysis
    /// treats a group as its contents.
    #[must_use]
    pub fn ungrouped(&self, mut id: ExprId) -> ExprId {
        while let Some(Expr::Group { inner }) = self.expr(id) {
            id = *inner;
        }
        id
    }

    /// The referent of `node` if it is a name expression or a type name that
    /// is a bound name of injected code (decision 0035, §6), or `None`.
    #[must_use]
    pub fn referent(&self, node: impl Into<NodeId>) -> Option<&Referent> {
        self.referents.get(&node.into())
    }

    /// The name of `referent` in dumps (decision 0035, §7): a declaration by
    /// its path in a project (`derive::helper`, `shapes::Point::make`), by
    /// its plain name in a single file; a built-in name as written. A
    /// declaration without a name is `?`.
    #[must_use]
    pub fn referent_name(&self, referent: &Referent) -> String {
        let named = |node: NodeId, name: Option<&Ident>| {
            let name = name.map_or("?", Ident::text);
            let name = match self.parent(node) {
                Some(NodeId::Class(class)) => {
                    let class = self
                        .class(class)
                        .and_then(Class::name)
                        .map_or("?", Ident::text);
                    format!("{class}::{name}")
                }
                _ => name.to_owned(),
            };
            self.qualified_name(node, name)
        };
        match referent {
            Referent::Function(id) => named((*id).into(), self.decl_name(DeclId::Function(*id))),
            Referent::ExternFunction(id) => {
                named((*id).into(), self.decl_name(DeclId::ExternFunction(*id)))
            }
            Referent::Class(id) => named((*id).into(), self.decl_name(DeclId::Class(*id))),
            Referent::Builtin(name) => name.clone(),
        }
    }

    /// The tokens of each operand of the operator use `use_`, in operand
    /// order, as lowering recorded them (decision 0034, §3), or `None` if
    /// `use_` is no operator use of a lowered file or of lowered tokens.
    #[must_use]
    pub fn operand_tokens(&self, use_: ExprId) -> Option<&[Vec<OperandToken>]> {
        self.operand_tokens.get(&use_).map(|tokens| &tokens[..])
    }

    /// Records the tokens of the operands of the operator use `use_`; used
    /// by lowering.
    pub(crate) fn set_operand_tokens(&mut self, use_: ExprId, tokens: Vec<Vec<OperandToken>>) {
        self.operand_tokens.insert(use_, tokens.into());
    }

    /// The root of the expansion of the operator use `use_`, if semantic
    /// analysis has expanded it (decision 0034, §8).
    #[must_use]
    pub fn expansion(&self, use_: ExprId) -> Option<ExprId> {
        self.expansions.get(&use_).copied()
    }

    /// Links the detached expression `root` as the expansion of the
    /// operator use `use_` (decision 0034, §8), replacing an earlier link.
    /// This is no edit: no transaction records it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if `use_` or `root` does not
    /// exist, and [`AstError::Attached`] if `root` has a parent.
    pub fn link_expansion(&mut self, use_: ExprId, root: ExprId) -> Result<(), AstError> {
        if self.expr(use_).is_none() {
            return Err(AstError::UnknownNode { node: use_.into() });
        }
        match self.parent(root) {
            None if self.expr(root).is_none() => {
                return Err(AstError::UnknownNode { node: root.into() });
            }
            None => {}
            Some(_) => return Err(AstError::Attached { node: root.into() }),
        }
        self.expansions.insert(use_, root);
        Ok(())
    }

    /// Records `referent` as the referent of the bound name `node`; used by
    /// lowering when it allocates the node.
    pub(crate) fn set_referent(&mut self, node: impl Into<NodeId>, referent: Referent) {
        self.referents.insert(node.into(), referent);
    }

    /// The statement with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn stmt(&self, id: StmtId) -> Option<&Stmt> {
        self.stmts.get(id.index())
    }

    /// The binding with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn binding(&self, id: BindingId) -> Option<&Binding> {
        self.bindings.get(id.index())
    }

    /// The provenance of a node of any kind, or `None` if it does not exist.
    #[must_use]
    pub fn provenance(&self, node: impl Into<NodeId>) -> Option<&Provenance> {
        match node.into() {
            NodeId::Module(id) => self.module_root(id).map(|root| &root.provenance),
            NodeId::Import(id) => self.imports.provenance(id.index()),
            NodeId::Init(id) => self.inits.provenance(id.index()),
            NodeId::Function(id) => self.functions.provenance(id.index()),
            NodeId::ExternFunction(id) => self.extern_functions.provenance(id.index()),
            NodeId::ComptimeBlock(id) => self.comptime_blocks.provenance(id.index()),
            NodeId::Class(id) => self.classes.provenance(id.index()),
            NodeId::Field(id) => self.fields.provenance(id.index()),
            NodeId::Attribute(id) => self.attributes.provenance(id.index()),
            NodeId::ParamList(id) => self.param_lists.provenance(id.index()),
            NodeId::Param(id) => self.params.provenance(id.index()),
            NodeId::TypeExpr(id) => self.type_exprs.provenance(id.index()),
            NodeId::Block(id) => self.blocks.provenance(id.index()),
            NodeId::Expr(id) => self.exprs.provenance(id.index()),
            NodeId::Stmt(id) => self.stmts.provenance(id.index()),
            NodeId::Binding(id) => self.bindings.provenance(id.index()),
        }
    }

    /// The parent of a node: its module root for an import and an attached
    /// declaration, the node that refers to it for every other attached
    /// node.
    ///
    /// Returns `None` for a module root, for a detached node (allocated and
    /// not attached yet, or detached by a removal or replacement) and for an
    /// ID that does not exist. A node inside a detached subtree still has its
    /// parent; only the root of the detached subtree has none.
    #[must_use]
    pub fn parent(&self, node: impl Into<NodeId>) -> Option<NodeId> {
        self.parent_of(node.into()).ok().flatten()
    }

    /// The parent of a node, `None` for a detached node or a module root.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the node does not exist.
    fn parent_of(&self, node: NodeId) -> Result<Option<NodeId>, AstError> {
        let parent = match node {
            NodeId::Module(id) => self.module_root(id).map(|_| &None),
            NodeId::Import(id) => self.imports.parent(id.index()),
            NodeId::Init(id) => self.inits.parent(id.index()),
            NodeId::Function(id) => self.functions.parent(id.index()),
            NodeId::ExternFunction(id) => self.extern_functions.parent(id.index()),
            NodeId::ComptimeBlock(id) => self.comptime_blocks.parent(id.index()),
            NodeId::Class(id) => self.classes.parent(id.index()),
            NodeId::Field(id) => self.fields.parent(id.index()),
            NodeId::Attribute(id) => self.attributes.parent(id.index()),
            NodeId::ParamList(id) => self.param_lists.parent(id.index()),
            NodeId::Param(id) => self.params.parent(id.index()),
            NodeId::TypeExpr(id) => self.type_exprs.parent(id.index()),
            NodeId::Block(id) => self.blocks.parent(id.index()),
            NodeId::Expr(id) => self.exprs.parent(id.index()),
            NodeId::Stmt(id) => self.stmts.parent(id.index()),
            NodeId::Binding(id) => self.bindings.parent(id.index()),
        };
        parent.copied().ok_or(AstError::UnknownNode { node })
    }

    /// Sets the parent of a node in the parent column.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the node does not exist or is
    /// a module root, which has no parent entry.
    fn set_parent(&mut self, node: NodeId, parent: Option<NodeId>) -> Result<(), AstError> {
        let entry = match node {
            NodeId::Module(_) => None,
            NodeId::Import(id) => self.imports.parent_mut(id.index()),
            NodeId::Init(id) => self.inits.parent_mut(id.index()),
            NodeId::Function(id) => self.functions.parent_mut(id.index()),
            NodeId::ExternFunction(id) => self.extern_functions.parent_mut(id.index()),
            NodeId::ComptimeBlock(id) => self.comptime_blocks.parent_mut(id.index()),
            NodeId::Class(id) => self.classes.parent_mut(id.index()),
            NodeId::Field(id) => self.fields.parent_mut(id.index()),
            NodeId::Attribute(id) => self.attributes.parent_mut(id.index()),
            NodeId::ParamList(id) => self.param_lists.parent_mut(id.index()),
            NodeId::Param(id) => self.params.parent_mut(id.index()),
            NodeId::TypeExpr(id) => self.type_exprs.parent_mut(id.index()),
            NodeId::Block(id) => self.blocks.parent_mut(id.index()),
            NodeId::Expr(id) => self.exprs.parent_mut(id.index()),
            NodeId::Stmt(id) => self.stmts.parent_mut(id.index()),
            NodeId::Binding(id) => self.bindings.parent_mut(id.index()),
        };
        *entry.ok_or(AstError::UnknownNode { node })? = parent;
        Ok(())
    }

    /// Checks that the children of a node about to be allocated exist, are
    /// detached and are distinct, so that each gets exactly one parent, and
    /// inside a transaction that they were allocated in it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] for the first child that does not
    /// exist, otherwise [`AstError::Attached`] for the first child that
    /// has a parent or occurs a second time, and otherwise
    /// [`AstError::AdoptsOlderNode`] for the first child that existed
    /// before the active transaction.
    fn check_children(&self, children: &[NodeId]) -> Result<(), AstError> {
        for &child in children {
            self.parent_of(child)?;
        }
        for (position, &child) in children.iter().enumerate() {
            let earlier = children.get(..position).unwrap_or_default();
            if self.parent_of(child)?.is_some() || earlier.contains(&child) {
                return Err(AstError::Attached { node: child });
            }
        }
        if let Some(journal) = self.journals.last()
            && let Some(&child) = children
                .iter()
                .find(|&&child| journal.existed_before(child))
        {
            return Err(AstError::AdoptsOlderNode { node: child });
        }
        Ok(())
    }

    /// Records `parent` as the parent of each of the checked `children`.
    fn adopt(&mut self, children: &[NodeId], parent: NodeId) -> Result<(), AstError> {
        for &child in children {
            self.set_parent(child, Some(parent))?;
        }
        Ok(())
    }

    /// Whether `node` is `ancestor` or lies in its subtree.
    ///
    /// The walk follows the parent column, which is acyclic: allocation
    /// only adopts existing nodes, and edits refuse to place a node into its
    /// own subtree ([`AstError::ContainsItself`]).
    fn is_within(&self, node: NodeId, ancestor: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(node) = current {
            if node == ancestor {
                return true;
            }
            current = self.parent_of(node).ok().flatten();
        }
        false
    }
}

/// The node IDs of the attributes `attributes`, the first children of their
/// declaration.
fn attribute_children(attributes: &[AttributeId]) -> impl Iterator<Item = NodeId> + '_ {
    attributes.iter().map(|&attribute| attribute.into())
}

/// Allocates a node in `arena` and returns its index, or a
/// [`AstError::TooManyNodes`] error for `kind` if the arena is full.
fn alloc<T>(
    arena: &mut Arena<T>,
    node: T,
    provenance: Provenance,
    kind: NodeKind,
) -> Result<u32, AstError> {
    arena
        .alloc(node, provenance)
        .ok_or(AstError::TooManyNodes { kind })
}

/// The name `comptime@L:C` of a compile-time block or evaluation unit
/// that starts at `start`, or `comptime@?:?` if the position is unknown.
///
/// The line and column are shown one-based (decision
/// 0013-compile-time-blocks, §1; decision 0010-interpreter-and-host-interface,
/// §5).
///
/// [`Ast::comptime_block_name`] names a block with it; the semantic
/// analysis names the units of `comptime` expressions and `comptime let`
/// statements with it.
#[must_use]
pub fn comptime_name(start: Option<LineCol>) -> String {
    start.map_or_else(
        || "comptime@?:?".to_owned(),
        |line_col| format!("comptime@{line_col}"),
    )
}
