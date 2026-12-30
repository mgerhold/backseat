//! Edits of the AST store (decision 0014, §1): insert, remove, replace,
//! rename and move for declarations; replace and move for expression
//! subtrees.
//!
//! Every edit requires an active transaction and checks all of its
//! preconditions before it changes anything, so a rejected edit leaves the
//! store unchanged. A successful edit is recorded in the journal of the
//! transaction ([`super::transaction`]).

use std::fmt;

use super::transaction::Change;
use super::{Ast, AstError};
use crate::id::{
    BlockId, ClassId, DeclId, ExprId, ExternFunctionId, FunctionId, MemberId, ModuleId, NodeId,
    StmtId, TypeExprId,
};
use crate::node::{Expr, Ident, TypeExpr};

/// A position in a module root, for inserting or moving a declaration.
///
/// The position names its module: the module root of the anchor of
/// [`DeclPosition::Before`] and [`DeclPosition::After`], the given module
/// of [`DeclPosition::End`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DeclPosition {
    /// Directly before a declaration attached to a module root, in that
    /// root.
    Before(DeclId),
    /// Directly after a declaration attached to a module root, in that
    /// root.
    After(DeclId),
    /// After the last declaration of the module root.
    End(ModuleId),
}

/// A place in a parent node that holds an expression.
///
/// The callee, the operand, the expression of a statement, the expression
/// of a splice and the expression of a type position are **mandatory**:
/// they always hold an expression, so a move can neither leave them empty
/// ([`AstError::SlotRequired`]) nor target them
/// ([`AstError::SlotOccupied`]); their expression is edited with
/// [`Ast::replace_expr`]. A block's tail and the arguments of a call are
/// **optional**.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ExprSlot {
    /// The tail expression of a block.
    Tail(BlockId),
    /// The expression of a statement: the initializer of a `comptime let`
    /// or the expression of an expression statement.
    Stmt(StmtId),
    /// The callee of a call.
    Callee(ExprId),
    /// The argument at `index` of a call. As the target of a move, it is a
    /// new argument inserted at `index`.
    Argument {
        /// The call.
        call: ExprId,
        /// The position of the argument, counted from 0.
        index: u32,
    },
    /// The operand of a compile-time expression, or the inner expression of
    /// a group.
    Operand(ExprId),
    /// The expression of the splice at `index` of a token-sequence
    /// literal.
    Splice {
        /// The token-sequence literal.
        literal: ExprId,
        /// The position of the splice, counted from 0.
        index: u32,
    },
    /// The expression of a type position that is not a name
    /// ([`TypeExpr::Expr`]).
    TypeExpr(TypeExprId),
}

impl ExprSlot {
    /// The node that has the slot.
    #[must_use]
    pub const fn node(self) -> NodeId {
        match self {
            Self::Tail(block) => NodeId::Block(block),
            Self::Stmt(stmt) => NodeId::Stmt(stmt),
            Self::Callee(expr)
            | Self::Argument { call: expr, .. }
            | Self::Operand(expr)
            | Self::Splice { literal: expr, .. } => NodeId::Expr(expr),
            Self::TypeExpr(ty) => NodeId::TypeExpr(ty),
        }
    }

    /// Whether the slot must always hold an expression: a callee, an
    /// operand, the expression of a statement, of a splice or of a type
    /// position.
    #[must_use]
    pub const fn is_mandatory(self) -> bool {
        matches!(
            self,
            Self::Stmt(_)
                | Self::Callee(_)
                | Self::Operand(_)
                | Self::Splice { .. }
                | Self::TypeExpr(_)
        )
    }
}

/// Formats the slot as a phrase such as `the tail of block0` or
/// `argument 1 of expr3`.
impl fmt::Display for ExprSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tail(block) => write!(f, "the tail of {block}"),
            Self::Stmt(stmt) => write!(f, "the expression of {stmt}"),
            Self::Callee(call) => write!(f, "the callee of {call}"),
            Self::Argument { call, index } => write!(f, "argument {index} of {call}"),
            Self::Operand(expr) => write!(f, "the operand of {expr}"),
            Self::Splice { literal, index } => write!(f, "splice {index} of {literal}"),
            Self::TypeExpr(ty) => write!(f, "the expression of {ty}"),
        }
    }
}

impl Ast {
    /// Attaches a detached declaration to the module root of `at`, at `at`.
    ///
    /// The declaration keeps its ID and its subtree. A declaration that was
    /// removed and is inserted again is the same node, also in another
    /// module.
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `decl`, the anchor of `at` or the
    ///   module of [`DeclPosition::End`] does not exist;
    /// - [`AstError::Attached`] if `decl` is attached;
    /// - [`AstError::Detached`] if the anchor of `at` is not attached to a
    ///   module root.
    pub fn insert_decl(&mut self, decl: DeclId, at: DeclPosition) -> Result<(), AstError> {
        self.require_transaction()?;
        if self.parent_of(decl.into())?.is_some() {
            return Err(AstError::Attached { node: decl.into() });
        }
        let (module, index) = self.position_index(at)?;
        self.items_mut(module)?.insert(index, decl);
        self.set_parent(decl.into(), Some(module.into()))?;
        self.record(Change::DeclInserted {
            decl,
            module,
            index,
        });
        Ok(())
    }

    /// Attaches a detached member to the declared or anonymous class
    /// `class`, directly after its member `after` (decision 0021-reflection,
    /// §11: an injection into a class), or at the start of its members with
    /// `None`.
    ///
    /// The member keeps its ID and its subtree. A rollback detaches it again
    /// and reports it in [`RolledBack::detached_members`](super::RolledBack::detached_members).
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `class` or `member` does not exist;
    /// - [`AstError::Attached`] if `member` is attached;
    /// - [`AstError::Detached`] if `after` is not a member of `class`.
    pub fn insert_member(
        &mut self,
        class: ClassId,
        member: MemberId,
        after: Option<MemberId>,
    ) -> Result<(), AstError> {
        self.require_transaction()?;
        if self.parent_of(member.into())?.is_some() {
            return Err(AstError::Attached {
                node: member.into(),
            });
        }
        let node = self
            .classes
            .get(class.index())
            .ok_or_else(|| AstError::UnknownNode { node: class.into() })?;
        let index = match after {
            None => 0,
            Some(anchor) => {
                node.members()
                    .iter()
                    .position(|&existing| existing == anchor)
                    .ok_or_else(|| AstError::Detached {
                        node: anchor.into(),
                    })?
                    + 1
            }
        };
        if let Some(node) = self.classes.get_mut(class.index()) {
            node.members_mut().insert(index, member);
        }
        self.set_parent(member.into(), Some(class.into()))?;
        self.record(Change::MemberInserted {
            class,
            member,
            index,
        });
        Ok(())
    }

    /// Detaches a declaration from its module root.
    ///
    /// The declaration stays in the store with its ID and its whole
    /// subtree; it can be inspected through the getters and inserted again.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active,
    /// [`AstError::UnknownNode`] if `decl` does not exist and
    /// [`AstError::Detached`] if it is not attached to a module root.
    pub fn remove_decl(&mut self, decl: DeclId) -> Result<(), AstError> {
        self.require_transaction()?;
        let (module, index) = self.decl_index(decl)?;
        self.items_mut(module)?.remove(index);
        self.set_parent(decl.into(), None)?;
        self.record(Change::DeclRemoved {
            decl,
            module,
            index,
        });
        Ok(())
    }

    /// Puts the detached declaration `new` in the place of the declaration
    /// `old` in its module root; `old` is detached.
    ///
    /// `new` keeps its own ID; `old` keeps its ID and its subtree and stays
    /// in the store.
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `old` or `new` does not exist;
    /// - [`AstError::Detached`] if `old` is not attached to a module root;
    /// - [`AstError::Attached`] if `new` is attached (including when `new`
    ///   is `old`).
    pub fn replace_decl(&mut self, old: DeclId, new: DeclId) -> Result<(), AstError> {
        self.require_transaction()?;
        let new_parent = self.parent_of(new.into())?;
        let (module, index) = self.decl_index(old)?;
        if new_parent.is_some() {
            return Err(AstError::Attached { node: new.into() });
        }
        let item = self
            .items_mut(module)?
            .get_mut(index)
            .ok_or_else(|| AstError::Detached { node: old.into() })?;
        *item = new;
        self.set_parent(old.into(), None)?;
        self.set_parent(new.into(), Some(module.into()))?;
        self.record(Change::DeclReplaced {
            old,
            new,
            module,
            index,
        });
        Ok(())
    }

    /// Replaces the name of a function declaration (renaming).
    ///
    /// The function keeps its ID and its provenance, so IDs held elsewhere
    /// (the module root, side tables of semantic analysis) still refer to it.
    /// Name references in expressions are text and are not changed; which
    /// declaration they resolve to is derived information. Attached and
    /// detached functions can be renamed.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active and
    /// [`AstError::UnknownNode`] if the function does not exist.
    pub fn rename_function(
        &mut self,
        function: FunctionId,
        name: Option<Ident>,
    ) -> Result<(), AstError> {
        self.require_transaction()?;
        let node =
            self.functions
                .get_mut(function.index())
                .ok_or_else(|| AstError::UnknownNode {
                    node: function.into(),
                })?;
        let old = node.name().cloned();
        node.set_name(name);
        self.record(Change::FunctionRenamed { function, old });
        Ok(())
    }

    /// Replaces the name of an extern declaration (renaming), like
    /// [`Ast::rename_function`] for a function.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active and
    /// [`AstError::UnknownNode`] if the extern declaration does not exist.
    pub fn rename_extern_function(
        &mut self,
        function: ExternFunctionId,
        name: Option<Ident>,
    ) -> Result<(), AstError> {
        self.require_transaction()?;
        let node = self
            .extern_functions
            .get_mut(function.index())
            .ok_or_else(|| AstError::UnknownNode {
                node: function.into(),
            })?;
        let old = node.name().cloned();
        node.set_name(name);
        self.record(Change::ExternFunctionRenamed { function, old });
        Ok(())
    }

    /// Moves a declaration to `to` within its module root.
    ///
    /// The declaration keeps its ID and its subtree. `to` is resolved as if
    /// the declaration had been taken out of the root first, so a position
    /// relative to the declaration itself leaves it where it is.
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `decl`, the anchor of `to` or the
    ///   module of [`DeclPosition::End`] does not exist;
    /// - [`AstError::Detached`] if `decl` or the anchor of `to` is not
    ///   attached to a module root;
    /// - [`AstError::OtherModule`] if `to` lies in another module root.
    pub fn move_decl(&mut self, decl: DeclId, to: DeclPosition) -> Result<(), AstError> {
        self.require_transaction()?;
        let (module, from) = self.decl_index(decl)?;
        let (target, mut index) = self.position_index(to)?;
        if target != module {
            return Err(AstError::OtherModule { node: decl.into() });
        }
        if from < index {
            index -= 1;
        }
        let items = self.items_mut(module)?;
        items.remove(from);
        items.insert(index, decl);
        self.record(Change::DeclMoved {
            decl,
            module,
            from,
            to: index,
        });
        Ok(())
    }

    /// Puts the detached expression `new` in the slot of the attached
    /// expression `old`, which is detached together with its subtree.
    ///
    /// `new` keeps its own ID; `old` keeps its ID and its subtree and stays
    /// in the store, so it can be moved into another slot. An expression is
    /// attached if it has a parent, even if that parent lies in a detached
    /// subtree.
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `old` or `new` does not exist;
    /// - [`AstError::Detached`] if `old` is detached;
    /// - [`AstError::Attached`] if `new` is attached (including when `new`
    ///   is `old`);
    /// - [`AstError::ContainsItself`] if `old` lies in the subtree of `new`.
    pub fn replace_expr(&mut self, old: ExprId, new: ExprId) -> Result<(), AstError> {
        self.require_transaction()?;
        let old_parent = self.parent_of(old.into())?;
        let new_parent = self.parent_of(new.into())?;
        let slot = old_parent
            .and_then(|parent| self.slot_of(old, parent))
            .ok_or_else(|| AstError::Detached { node: old.into() })?;
        if new_parent.is_some() {
            return Err(AstError::Attached { node: new.into() });
        }
        if self.is_within(old.into(), new.into()) {
            return Err(AstError::ContainsItself { node: new.into() });
        }
        self.overwrite_slot(slot, new)?;
        self.set_parent(old.into(), None)?;
        self.set_parent(new.into(), Some(slot.node()))?;
        self.record(Change::ExprReplaced { slot, old, new });
        Ok(())
    }

    /// Moves an expression with its subtree into the open slot `to`.
    ///
    /// An open slot is a block's absent tail or a new argument at an index
    /// up to the number of arguments. The expression may be detached, or in
    /// an optional slot (a tail or an argument), which is left empty: a
    /// tail becomes absent and the later arguments move up. `to` is resolved
    /// as if the expression had been taken out of its slot first, so moving
    /// an expression to its own slot leaves it where it is. The expression
    /// keeps its ID and its subtree.
    ///
    /// # Errors
    ///
    /// - [`AstError::NoTransaction`] if no transaction is active;
    /// - [`AstError::UnknownNode`] if `expr` or the node of `to` does not
    ///   exist;
    /// - [`AstError::SlotRequired`] if `expr` is in a mandatory slot;
    /// - [`AstError::NoSlot`] if the node of `to` has no such slot;
    /// - [`AstError::SlotOccupied`] if `to` is not open;
    /// - [`AstError::ContainsItself`] if the node of `to` is `expr` or lies
    ///   in its subtree.
    pub fn move_expr(&mut self, expr: ExprId, to: ExprSlot) -> Result<(), AstError> {
        self.require_transaction()?;
        let source = match self.parent_of(expr.into())? {
            Some(parent) => Some(
                self.slot_of(expr, parent)
                    .ok_or_else(|| AstError::Detached { node: expr.into() })?,
            ),
            None => None,
        };
        if let Some(source) = source
            && source.is_mandatory()
        {
            return Err(AstError::SlotRequired { slot: source });
        }
        self.check_open(to, expr)?;
        if self.is_within(to.node(), expr.into()) {
            return Err(AstError::ContainsItself { node: expr.into() });
        }
        if let Some(source) = source {
            self.vacate_slot(source)?;
        }
        self.fill_slot(to, expr)?;
        self.set_parent(expr.into(), Some(to.node()))?;
        self.record(Change::ExprMoved {
            expr,
            from: source,
            to,
        });
        Ok(())
    }

    /// The module root of a declaration attached to one, and its index in
    /// that root.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the declaration does not exist
    /// and [`AstError::Detached`] if it is not in a module root.
    fn decl_index(&self, decl: DeclId) -> Result<(ModuleId, usize), AstError> {
        let detached = AstError::Detached { node: decl.into() };
        let Some(NodeId::Module(module)) = self.parent_of(decl.into())? else {
            return Err(detached);
        };
        let index = self
            .module_root(module)
            .and_then(|root| root.items.iter().position(|&item| item == decl))
            .ok_or(detached)?;
        Ok((module, index))
    }

    /// The module root and the index in it at which a declaration is
    /// inserted at `position`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Ast::decl_index`] for the anchor, and
    /// [`AstError::UnknownNode`] if the module of [`DeclPosition::End`]
    /// does not exist.
    fn position_index(&self, position: DeclPosition) -> Result<(ModuleId, usize), AstError> {
        match position {
            DeclPosition::Before(anchor) => self.decl_index(anchor),
            DeclPosition::After(anchor) => {
                let (module, index) = self.decl_index(anchor)?;
                Ok((module, index + 1))
            }
            DeclPosition::End(module) => {
                let root = self
                    .module_root(module)
                    .ok_or_else(|| AstError::UnknownNode {
                        node: module.into(),
                    })?;
                Ok((module, root.items.len()))
            }
        }
    }

    /// Mutable access to the declarations of the module root `module`.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the module does not exist.
    pub(super) fn items_mut(&mut self, module: ModuleId) -> Result<&mut Vec<DeclId>, AstError> {
        self.module_root_mut(module)
            .map(|root| &mut root.items)
            .ok_or_else(|| AstError::UnknownNode {
                node: module.into(),
            })
    }

    /// The slot of `parent` that holds `expr`, or `None` if `parent` has
    /// none (which the parent column rules out).
    fn slot_of(&self, expr: ExprId, parent: NodeId) -> Option<ExprSlot> {
        match parent {
            NodeId::Block(block) => Some(ExprSlot::Tail(block)),
            NodeId::Stmt(stmt) => Some(ExprSlot::Stmt(stmt)),
            NodeId::Expr(parent) => match self.expr(parent)? {
                Expr::Call { callee, .. } if *callee == expr => Some(ExprSlot::Callee(parent)),
                Expr::Call { args, .. } => {
                    let index = args.iter().position(|&arg| arg == expr)?;
                    Some(ExprSlot::Argument {
                        call: parent,
                        index: u32::try_from(index).ok()?,
                    })
                }
                Expr::Comptime { .. } | Expr::Group { .. } => Some(ExprSlot::Operand(parent)),
                Expr::TokenSequence(tokens) => {
                    let index = tokens
                        .splices()
                        .iter()
                        .position(|splice| splice.expr() == expr)?;
                    Some(ExprSlot::Splice {
                        literal: parent,
                        index: u32::try_from(index).ok()?,
                    })
                }
                Expr::Unsafe { .. }
                | Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Unit
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Operator { .. }
                | Expr::Error => None,
            },
            NodeId::TypeExpr(ty) => Some(ExprSlot::TypeExpr(ty)),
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
            | NodeId::Binding(_) => None,
        }
    }

    /// Checks that `slot` is open for `expr`, treating a slot that `expr`
    /// itself occupies as if `expr` had been taken out of it.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the node of the slot does not
    /// exist, [`AstError::NoSlot`] if it has no such slot and
    /// [`AstError::SlotOccupied`] if the slot is not open.
    fn check_open(&self, slot: ExprSlot, expr: ExprId) -> Result<(), AstError> {
        let unknown = AstError::UnknownNode { node: slot.node() };
        match slot {
            ExprSlot::Tail(block) => match self.block(block).ok_or(unknown)?.tail() {
                Some(tail) if tail != expr => Err(AstError::SlotOccupied { slot }),
                _ => Ok(()),
            },
            ExprSlot::Stmt(stmt) => {
                self.stmt(stmt).ok_or(unknown)?;
                Err(AstError::SlotOccupied { slot })
            }
            ExprSlot::Callee(call) => match self.expr(call).ok_or(unknown)? {
                Expr::Call { .. } => Err(AstError::SlotOccupied { slot }),
                Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Comptime { .. }
                | Expr::Unsafe { .. }
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Group { .. }
                | Expr::Operator { .. }
                | Expr::Error => Err(AstError::NoSlot { slot }),
            },
            ExprSlot::Operand(operand) => match self.expr(operand).ok_or(unknown)? {
                Expr::Comptime { .. } | Expr::Group { .. } => Err(AstError::SlotOccupied { slot }),
                Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Call { .. }
                | Expr::Unsafe { .. }
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Operator { .. }
                | Expr::Error => Err(AstError::NoSlot { slot }),
            },
            ExprSlot::Splice { literal, index } => match self.expr(literal).ok_or(unknown)? {
                Expr::TokenSequence(tokens)
                    if usize::try_from(index).is_ok_and(|index| index < tokens.splices().len()) =>
                {
                    Err(AstError::SlotOccupied { slot })
                }
                Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Call { .. }
                | Expr::Comptime { .. }
                | Expr::Unsafe { .. }
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Group { .. }
                | Expr::Operator { .. }
                | Expr::Error => Err(AstError::NoSlot { slot }),
            },
            ExprSlot::TypeExpr(ty) => match self.type_expr(ty).ok_or(unknown)? {
                TypeExpr::Expr(_) => Err(AstError::SlotOccupied { slot }),
                TypeExpr::Name(_) | TypeExpr::Error => Err(AstError::NoSlot { slot }),
            },
            ExprSlot::Argument { call, index } => match self.expr(call).ok_or(unknown)? {
                Expr::Call { args, .. } => {
                    let remaining = args.iter().filter(|&&arg| arg != expr).count();
                    match usize::try_from(index) {
                        Ok(index) if index <= remaining => Ok(()),
                        _ => Err(AstError::NoSlot { slot }),
                    }
                }
                Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Comptime { .. }
                | Expr::Unsafe { .. }
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Group { .. }
                | Expr::Operator { .. }
                | Expr::Error => Err(AstError::NoSlot { slot }),
            },
        }
    }

    /// Puts `new` into the occupied `slot`, replacing its expression.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoSlot`] if the slot does not exist, which the
    /// caller has ruled out.
    pub(super) fn overwrite_slot(&mut self, slot: ExprSlot, new: ExprId) -> Result<(), AstError> {
        let missing = AstError::NoSlot { slot };
        match slot {
            ExprSlot::Tail(block) => {
                self.blocks
                    .get_mut(block.index())
                    .ok_or(missing)?
                    .set_tail(Some(new));
            }
            ExprSlot::Stmt(stmt) => {
                *self.stmts.get_mut(stmt.index()).ok_or(missing)?.expr_mut() = new;
            }
            ExprSlot::Callee(call) => {
                let Some(Expr::Call { callee, .. }) = self.exprs.get_mut(call.index()) else {
                    return Err(missing);
                };
                *callee = new;
            }
            ExprSlot::Operand(expr) => match self.exprs.get_mut(expr.index()) {
                Some(Expr::Comptime { operand } | Expr::Group { inner: operand }) => {
                    *operand = new;
                }
                _ => return Err(missing),
            },
            ExprSlot::Argument { call, index } => {
                *self
                    .argument_list_mut(call)
                    .and_then(|args| args.get_mut(usize::try_from(index).ok()?))
                    .ok_or(missing)? = new;
            }
            ExprSlot::Splice { literal, index } => {
                let Some(Expr::TokenSequence(tokens)) = self.exprs.get_mut(literal.index()) else {
                    return Err(missing);
                };
                *tokens
                    .splices_mut()
                    .get_mut(usize::try_from(index).map_err(|_| missing)?)
                    .ok_or(missing)?
                    .expr_mut() = new;
            }
            ExprSlot::TypeExpr(ty) => {
                *self
                    .type_exprs
                    .get_mut(ty.index())
                    .and_then(TypeExpr::expr_mut)
                    .ok_or(missing)? = new;
            }
        }
        Ok(())
    }

    /// Leaves the optional `slot` empty: a tail becomes absent, an argument
    /// is removed and the later arguments move up.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::SlotRequired`] for a mandatory slot and
    /// [`AstError::NoSlot`] if the slot does not exist; the caller has ruled
    /// out both.
    pub(super) fn vacate_slot(&mut self, slot: ExprSlot) -> Result<(), AstError> {
        let missing = AstError::NoSlot { slot };
        match slot {
            ExprSlot::Tail(block) => {
                self.blocks
                    .get_mut(block.index())
                    .ok_or(missing)?
                    .set_tail(None);
            }
            ExprSlot::Argument { call, index } => {
                let args = self.argument_list_mut(call).ok_or(missing)?;
                let index = usize::try_from(index).map_err(|_| missing)?;
                if index >= args.len() {
                    return Err(missing);
                }
                args.remove(index);
            }
            ExprSlot::Stmt(_)
            | ExprSlot::Callee(_)
            | ExprSlot::Operand(_)
            | ExprSlot::Splice { .. }
            | ExprSlot::TypeExpr(_) => {
                return Err(AstError::SlotRequired { slot });
            }
        }
        Ok(())
    }

    /// Puts `expr` into the open `slot`: sets an absent tail or inserts an
    /// argument.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::SlotOccupied`] for a mandatory slot and
    /// [`AstError::NoSlot`] if the slot does not exist; the caller has ruled
    /// out both.
    pub(super) fn fill_slot(&mut self, slot: ExprSlot, expr: ExprId) -> Result<(), AstError> {
        let missing = AstError::NoSlot { slot };
        match slot {
            ExprSlot::Tail(block) => {
                self.blocks
                    .get_mut(block.index())
                    .ok_or(missing)?
                    .set_tail(Some(expr));
            }
            ExprSlot::Argument { call, index } => {
                let args = self.argument_list_mut(call).ok_or(missing)?;
                let index = usize::try_from(index).map_err(|_| missing)?;
                if index > args.len() {
                    return Err(missing);
                }
                args.insert(index, expr);
            }
            ExprSlot::Stmt(_)
            | ExprSlot::Callee(_)
            | ExprSlot::Operand(_)
            | ExprSlot::Splice { .. }
            | ExprSlot::TypeExpr(_) => {
                return Err(AstError::SlotOccupied { slot });
            }
        }
        Ok(())
    }

    /// Mutable access to the arguments of a call, or `None` if `call` is not
    /// a call.
    fn argument_list_mut(&mut self, call: ExprId) -> Option<&mut Vec<ExprId>> {
        match self.exprs.get_mut(call.index())? {
            Expr::Call { args, .. } => Some(args.args_mut()),
            Expr::IntLiteral(_)
            | Expr::Name(_)
            | Expr::Comptime { .. }
            | Expr::Unsafe { .. }
            | Expr::Unit
            | Expr::TokenSequence(_)
            | Expr::Path { .. }
            | Expr::Class(_)
            | Expr::Group { .. }
            | Expr::Operator { .. }
            | Expr::Error => None,
        }
    }
}
