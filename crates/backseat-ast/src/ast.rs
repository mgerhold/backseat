//! The AST store: per-kind node arenas and the file root.

use crate::id::{
    BindingId, BlockId, ExprId, FunctionId, NodeId, NodeKind, ParamListId, StmtId, TypeExprId,
};
use crate::node::{Binding, Block, Expr, Function, Ident, ParamList, Stmt, TypeExpr};
use crate::provenance::Provenance;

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
}

/// One arena: the nodes of one kind and their provenance, both indexed by
/// the ID's index.
///
/// Node data and provenance are separate columns, in the manner of ECS
/// components, so that further per-node information can be added as further
/// columns without changing the node types.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Arena<T> {
    /// The node data.
    nodes: Vec<T>,
    /// The provenance of each node; always as long as `nodes`.
    provenance: Vec<Provenance>,
}

impl<T> Arena<T> {
    /// Creates an empty arena.
    const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            provenance: Vec::new(),
        }
    }

    /// Appends a node and returns its index, or `None` if all `u32` indices
    /// are in use.
    fn alloc(&mut self, node: T, provenance: Provenance) -> Option<u32> {
        let index = u32::try_from(self.nodes.len()).ok()?;
        self.nodes.push(node);
        self.provenance.push(provenance);
        Some(index)
    }

    /// Whether a node with the index exists.
    fn contains(&self, index: u32) -> bool {
        self.get(index).is_some()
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
}

/// The AST of one source file: the file root and arenas that own all nodes.
///
/// See the [crate documentation](crate) for the ID scheme, the storage
/// design and an example.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ast {
    /// Provenance of the file root.
    root_provenance: Provenance,
    /// The function declarations of the file root, in source order.
    items: Vec<FunctionId>,
    /// All function declarations.
    functions: Arena<Function>,
    /// All parameter lists.
    param_lists: Arena<ParamList>,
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
}

impl Ast {
    /// Creates an AST whose file root has the given provenance (for a lowered
    /// file, the span of the whole file) and no declarations.
    #[must_use]
    pub const fn new(root_provenance: Provenance) -> Self {
        Self {
            root_provenance,
            items: Vec::new(),
            functions: Arena::new(),
            param_lists: Arena::new(),
            type_exprs: Arena::new(),
            blocks: Arena::new(),
            exprs: Arena::new(),
            stmts: Arena::new(),
            bindings: Arena::new(),
        }
    }

    /// Allocates a function declaration, appends it to the declarations of
    /// the file root and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the parameter list, return type
    /// or body does not exist, and [`AstError::TooManyNodes`] if the
    /// function arena is full.
    pub fn add_function(
        &mut self,
        function: Function,
        provenance: Provenance,
    ) -> Result<FunctionId, AstError> {
        self.check(function.params().into())?;
        self.check(function.return_type().into())?;
        self.check(function.body().into())?;
        let id = alloc(
            &mut self.functions,
            function,
            provenance,
            NodeKind::Function,
        )
        .map(FunctionId::new)?;
        self.items.push(id);
        Ok(id)
    }

    /// Allocates a parameter list and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TooManyNodes`] if the parameter list arena is
    /// full.
    pub fn alloc_param_list(
        &mut self,
        params: ParamList,
        provenance: Provenance,
    ) -> Result<ParamListId, AstError> {
        alloc(
            &mut self.param_lists,
            params,
            provenance,
            NodeKind::ParamList,
        )
        .map(ParamListId::new)
    }

    /// Allocates a type expression and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TooManyNodes`] if the type expression arena is
    /// full.
    pub fn alloc_type_expr(
        &mut self,
        type_expr: TypeExpr,
        provenance: Provenance,
    ) -> Result<TypeExprId, AstError> {
        alloc(
            &mut self.type_exprs,
            type_expr,
            provenance,
            NodeKind::TypeExpr,
        )
        .map(TypeExprId::new)
    }

    /// Allocates a block and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if a statement or the tail
    /// expression does not exist, and [`AstError::TooManyNodes`] if the
    /// block arena is full.
    pub fn alloc_block(
        &mut self,
        block: Block,
        provenance: Provenance,
    ) -> Result<BlockId, AstError> {
        for statement in block.statements() {
            self.check((*statement).into())?;
        }
        if let Some(tail) = block.tail() {
            self.check(tail.into())?;
        }
        alloc(&mut self.blocks, block, provenance, NodeKind::Block).map(BlockId::new)
    }

    /// Allocates an expression and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if an expression that `expr` refers
    /// to (the callee or an argument of a call, the operand of a
    /// compile-time expression) does not exist, and
    /// [`AstError::TooManyNodes`] if the expression arena is full.
    pub fn alloc_expr(&mut self, expr: Expr, provenance: Provenance) -> Result<ExprId, AstError> {
        match &expr {
            Expr::Call { callee, args } => {
                self.check((*callee).into())?;
                for arg in args {
                    self.check((*arg).into())?;
                }
            }
            Expr::Comptime { operand } => self.check((*operand).into())?,
            Expr::IntLiteral(_) | Expr::Name(_) | Expr::Error => {}
        }
        alloc(&mut self.exprs, expr, provenance, NodeKind::Expr).map(ExprId::new)
    }

    /// Allocates a statement and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the binding or the initializer
    /// of a `comptime let` does not exist, and [`AstError::TooManyNodes`]
    /// if the statement arena is full.
    pub fn alloc_stmt(&mut self, stmt: Stmt, provenance: Provenance) -> Result<StmtId, AstError> {
        match &stmt {
            Stmt::ComptimeLet {
                binding,
                initializer,
            } => {
                self.check((*binding).into())?;
                self.check((*initializer).into())?;
            }
        }
        alloc(&mut self.stmts, stmt, provenance, NodeKind::Stmt).map(StmtId::new)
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

    /// Replaces the name of a function declaration (renaming).
    ///
    /// The function keeps its ID, so IDs held elsewhere (the file root, side
    /// tables of semantic analysis) still refer to it. Name references in
    /// expressions are text and are not changed; which declaration they
    /// resolve to is derived information.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the function does not exist.
    pub fn set_function_name(
        &mut self,
        function: FunctionId,
        name: Option<Ident>,
    ) -> Result<(), AstError> {
        self.functions
            .get_mut(function.index())
            .ok_or(AstError::UnknownNode {
                node: NodeId::Function(function),
            })?
            .set_name(name);
        Ok(())
    }

    /// Provenance of the file root.
    #[must_use]
    pub const fn root_provenance(&self) -> &Provenance {
        &self.root_provenance
    }

    /// The function declarations of the file root with their IDs, in source
    /// order.
    pub fn functions(&self) -> impl Iterator<Item = (FunctionId, &Function)> {
        // Every item was allocated by `add_function`, so the lookup succeeds.
        self.items
            .iter()
            .filter_map(|&id| Some((id, self.functions.get(id.index())?)))
    }

    /// The function declaration with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn function(&self, id: FunctionId) -> Option<&Function> {
        self.functions.get(id.index())
    }

    /// The parameter list with the ID, or `None` if it does not exist.
    #[must_use]
    pub fn param_list(&self, id: ParamListId) -> Option<&ParamList> {
        self.param_lists.get(id.index())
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
            NodeId::Root => Some(&self.root_provenance),
            NodeId::Function(id) => self.functions.provenance(id.index()),
            NodeId::ParamList(id) => self.param_lists.provenance(id.index()),
            NodeId::TypeExpr(id) => self.type_exprs.provenance(id.index()),
            NodeId::Block(id) => self.blocks.provenance(id.index()),
            NodeId::Expr(id) => self.exprs.provenance(id.index()),
            NodeId::Stmt(id) => self.stmts.provenance(id.index()),
            NodeId::Binding(id) => self.bindings.provenance(id.index()),
        }
    }

    /// Checks that a node exists.
    fn check(&self, node: NodeId) -> Result<(), AstError> {
        let exists = match node {
            NodeId::Root => true,
            NodeId::Function(id) => self.functions.contains(id.index()),
            NodeId::ParamList(id) => self.param_lists.contains(id.index()),
            NodeId::TypeExpr(id) => self.type_exprs.contains(id.index()),
            NodeId::Block(id) => self.blocks.contains(id.index()),
            NodeId::Expr(id) => self.exprs.contains(id.index()),
            NodeId::Stmt(id) => self.stmts.contains(id.index()),
            NodeId::Binding(id) => self.bindings.contains(id.index()),
        };
        if exists {
            Ok(())
        } else {
            Err(AstError::UnknownNode { node })
        }
    }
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
