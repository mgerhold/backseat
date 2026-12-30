//! Transactions of the AST store (decision 0014, §2): an undo journal of
//! the structural edits, with `begin`, `commit` and `roll_back`.
//!
//! Each transaction belongs to a module: the store keeps at most one open
//! transaction per module (decision 0025-modules-imports-and-the-scheduler,
//! §14), so that the compile-time block of a module that another module's
//! block requested runs in its own transaction while the requester's is
//! still open. The open transactions form a stack: a transaction begun
//! while another is open ends before it, edits are recorded in the
//! innermost one, and `commit` and `roll_back` end the innermost one.
//!
//! The journal records each successful edit as the information needed to
//! invert it. Allocations are not journaled: they only append to the
//! arenas, and a node allocated in a rolled-back transaction stays in its
//! arena with its ID, detached or inside a detached subtree. So that a
//! rollback restores every older node exactly, an allocation inside a
//! transaction may only adopt nodes allocated in the same transaction; the
//! journal keeps the arena lengths at [`Ast::begin`] to tell them apart.

use super::{Ast, AstError, ExprSlot};
use crate::id::{
    ClassId, DeclId, ExprId, ExternFunctionId, FunctionId, MemberId, ModuleId, NodeId,
};
use crate::node::Ident;

/// The result of [`Ast::roll_back`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RolledBack {
    /// The declarations that the transaction had attached to a module root
    /// and that the rollback detached, in their order before the rollback:
    /// by module in module-path order, then in the order of each root.
    ///
    /// They stay in the store with their IDs, subtrees and provenance and
    /// can be inspected through the getters of the [`Ast`].
    pub detached: Vec<DeclId>,
    /// The members that the transaction had attached to classes with
    /// [`Ast::insert_member`] and that the rollback detached, in the order
    /// of their insertion.
    ///
    /// They stay in the store with their IDs, subtrees and provenance.
    pub detached_members: Vec<MemberId>,
}

/// The journal of an active transaction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Journal {
    /// The module whose transaction this is.
    module: ModuleId,
    /// The successful edits of the transaction, in order.
    changes: Vec<Change>,
    /// The length of each arena at [`Ast::begin`]: the nodes below it
    /// existed before the transaction.
    watermark: Watermark,
}

impl Journal {
    /// Whether `node` existed before the transaction began. Module roots,
    /// imports and initializations always did: they are added by building
    /// methods, which are refused inside a transaction.
    pub(super) const fn existed_before(&self, node: NodeId) -> bool {
        let w = &self.watermark;
        match node {
            NodeId::Module(_) | NodeId::Import(_) | NodeId::Init(_) => true,
            NodeId::Function(id) => id.index() < w.functions,
            NodeId::ExternFunction(id) => id.index() < w.extern_functions,
            NodeId::ComptimeBlock(id) => id.index() < w.comptime_blocks,
            NodeId::Class(id) => id.index() < w.classes,
            NodeId::Field(id) => id.index() < w.fields,
            NodeId::Attribute(id) => id.index() < w.attributes,
            NodeId::ParamList(id) => id.index() < w.param_lists,
            NodeId::Param(id) => id.index() < w.params,
            NodeId::TypeExpr(id) => id.index() < w.type_exprs,
            NodeId::Block(id) => id.index() < w.blocks,
            NodeId::Expr(id) => id.index() < w.exprs,
            NodeId::Stmt(id) => id.index() < w.stmts,
            NodeId::Binding(id) => id.index() < w.bindings,
        }
    }
}

/// The number of nodes of each kind, as the index of the next node.
///
/// An arena never holds more than `u32::MAX` nodes, so a length that does
/// not fit `u32` is clamped, which only arises for a full arena.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Watermark {
    /// Number of functions.
    functions: u32,
    /// Number of extern declarations.
    extern_functions: u32,
    /// Number of compile-time blocks.
    comptime_blocks: u32,
    /// Number of classes.
    classes: u32,
    /// Number of fields.
    fields: u32,
    /// Number of attributes.
    attributes: u32,
    /// Number of parameter lists.
    param_lists: u32,
    /// Number of parameters.
    params: u32,
    /// Number of type expressions.
    type_exprs: u32,
    /// Number of blocks.
    blocks: u32,
    /// Number of expressions.
    exprs: u32,
    /// Number of statements.
    stmts: u32,
    /// Number of bindings.
    bindings: u32,
}

/// The length of a column as a `u32`, clamped to `u32::MAX`.
fn length<T>(column: &[T]) -> u32 {
    u32::try_from(column.len()).unwrap_or(u32::MAX)
}

/// One journaled edit, with what is needed to undo it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Change {
    /// [`Ast::insert_decl`] attached `decl` at `index` of the root of
    /// `module`.
    DeclInserted {
        /// The inserted declaration.
        decl: DeclId,
        /// The module root.
        module: ModuleId,
        /// Its index in the module root after the insert.
        index: usize,
    },
    /// [`Ast::insert_member`] attached `member` at `index` of the members
    /// of `class`.
    MemberInserted {
        /// The class.
        class: ClassId,
        /// The inserted member.
        member: MemberId,
        /// Its index among the members of the class after the insert.
        index: usize,
    },
    /// [`Ast::remove_decl`] detached `decl` from `index` of the root of
    /// `module`.
    DeclRemoved {
        /// The removed declaration.
        decl: DeclId,
        /// The module root.
        module: ModuleId,
        /// Its index in the module root before the removal.
        index: usize,
    },
    /// [`Ast::replace_decl`] put `new` in the place of `old` at `index` of
    /// the root of `module`.
    DeclReplaced {
        /// The replaced declaration, detached by the edit.
        old: DeclId,
        /// The replacement, attached by the edit.
        new: DeclId,
        /// The module root.
        module: ModuleId,
        /// The index of both in the module root.
        index: usize,
    },
    /// [`Ast::rename_function`] replaced the name `old` of `function`.
    FunctionRenamed {
        /// The renamed function.
        function: FunctionId,
        /// The name before the edit.
        old: Option<Ident>,
    },
    /// [`Ast::rename_extern_function`] replaced the name `old` of
    /// `function`.
    ExternFunctionRenamed {
        /// The renamed extern declaration.
        function: ExternFunctionId,
        /// The name before the edit.
        old: Option<Ident>,
    },
    /// [`Ast::move_decl`] moved `decl` from index `from` of the root of
    /// `module` to index `to`.
    DeclMoved {
        /// The moved declaration.
        decl: DeclId,
        /// The module root.
        module: ModuleId,
        /// The index before the move.
        from: usize,
        /// The index after the move.
        to: usize,
    },
    /// [`Ast::replace_expr`] put `new` in the `slot` of `old`.
    ExprReplaced {
        /// The slot of both.
        slot: ExprSlot,
        /// The replaced expression, detached by the edit.
        old: ExprId,
        /// The replacement, attached by the edit.
        new: ExprId,
    },
    /// [`Ast::move_expr`] moved `expr` from the slot `from` (`None` if it
    /// was detached) into the open slot `to`.
    ExprMoved {
        /// The moved expression.
        expr: ExprId,
        /// The optional slot it left, or `None` if it was detached.
        from: Option<ExprSlot>,
        /// The slot it was moved into.
        to: ExprSlot,
    },
}

impl Ast {
    /// Starts a transaction of the module `module` with an empty journal.
    /// It becomes the innermost open transaction, which the edits are
    /// recorded in until it ends.
    ///
    /// Every edit requires an active transaction; see the
    /// [crate documentation](crate#transactions).
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the module does not exist and
    /// [`AstError::TransactionActive`] if a transaction of the module is
    /// already open: a module has at most one.
    pub fn begin(&mut self, module: ModuleId) -> Result<(), AstError> {
        if self.module_path(module).is_none() {
            return Err(AstError::UnknownNode {
                node: module.into(),
            });
        }
        if self.journals.iter().any(|journal| journal.module == module) {
            return Err(AstError::TransactionActive);
        }
        let watermark = Watermark {
            functions: length(&self.functions.nodes),
            extern_functions: length(&self.extern_functions.nodes),
            comptime_blocks: length(&self.comptime_blocks.nodes),
            classes: length(&self.classes.nodes),
            fields: length(&self.fields.nodes),
            attributes: length(&self.attributes.nodes),
            param_lists: length(&self.param_lists.nodes),
            params: length(&self.params.nodes),
            type_exprs: length(&self.type_exprs.nodes),
            blocks: length(&self.blocks.nodes),
            exprs: length(&self.exprs.nodes),
            stmts: length(&self.stmts.nodes),
            bindings: length(&self.bindings.nodes),
        };
        self.journals.push(Journal {
            module,
            changes: Vec::new(),
            watermark,
        });
        Ok(())
    }

    /// Ends the innermost open transaction and keeps its edits.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active.
    pub fn commit(&mut self) -> Result<(), AstError> {
        self.journals
            .pop()
            .map(|_| ())
            .ok_or(AstError::NoTransaction)
    }

    /// Ends the innermost open transaction and undoes its edits, latest
    /// first.
    ///
    /// Afterward every node that the transaction's edits changed and every
    /// module root are exactly as they were at [`Ast::begin`], except for
    /// the edits of the transactions of other modules that began and
    /// committed while it was open, which stay: an allocation inside the
    /// transaction could not adopt an older node
    /// ([`AstError::AdoptsOlderNode`]). Nodes allocated in the transaction stay in the store with
    /// their IDs; the declarations among them, and every other declaration
    /// that the transaction had attached to a module root, are detached and
    /// returned in [`RolledBack::detached`].
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active. The
    /// undo steps invert edits that succeeded, so they fail only if the
    /// store is inconsistent, with the error of the failing step; the
    /// transaction has ended then.
    pub fn roll_back(&mut self) -> Result<RolledBack, AstError> {
        let journal = self.journals.pop().ok_or(AstError::NoTransaction)?;
        let mut detached: Vec<DeclId> = self
            .modules()
            .flat_map(|module| self.decls(module))
            .collect();
        let detached_members = journal
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::MemberInserted { member, .. } => Some(*member),
                Change::DeclInserted { .. }
                | Change::DeclRemoved { .. }
                | Change::DeclReplaced { .. }
                | Change::FunctionRenamed { .. }
                | Change::ExternFunctionRenamed { .. }
                | Change::DeclMoved { .. }
                | Change::ExprReplaced { .. }
                | Change::ExprMoved { .. } => None,
            })
            .collect();
        for change in journal.changes.into_iter().rev() {
            self.undo(change)?;
        }
        // Of the declarations attached before the rollback, those that it
        // detached.
        detached.retain(|&decl| self.parent(decl).is_none());
        Ok(RolledBack {
            detached,
            detached_members,
        })
    }

    /// Whether a transaction is active.
    #[must_use]
    pub const fn in_transaction(&self) -> bool {
        !self.journals.is_empty()
    }

    /// The modules of the open transactions, the innermost last.
    pub fn transaction_modules(&self) -> impl Iterator<Item = ModuleId> {
        self.journals.iter().map(|journal| journal.module)
    }

    /// Checks that a transaction is active, as every edit requires.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] otherwise.
    pub(super) const fn require_transaction(&self) -> Result<(), AstError> {
        if self.journals.is_empty() {
            Err(AstError::NoTransaction)
        } else {
            Ok(())
        }
    }

    /// Appends a successful edit to the journal of the innermost open
    /// transaction.
    pub(super) fn record(&mut self, change: Change) {
        if let Some(journal) = self.journals.last_mut() {
            journal.changes.push(change);
        }
    }

    /// Undoes one journaled edit; the store is in the state directly after
    /// that edit.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] or a slot error if the store does
    /// not match the journal, which the edits rule out.
    fn undo(&mut self, change: Change) -> Result<(), AstError> {
        match change {
            Change::DeclInserted {
                decl,
                module,
                index,
            } => {
                self.remove_item(module, index, decl)?;
                self.set_parent(decl.into(), None)
            }
            Change::MemberInserted {
                class,
                member,
                index,
            } => {
                let node = self
                    .classes
                    .get_mut(class.index())
                    .ok_or_else(|| AstError::UnknownNode { node: class.into() })?;
                if node.members().get(index) != Some(&member) {
                    return Err(AstError::Detached {
                        node: member.into(),
                    });
                }
                node.members_mut().remove(index);
                self.set_parent(member.into(), None)
            }
            Change::DeclRemoved {
                decl,
                module,
                index,
            } => {
                self.insert_item(module, index, decl)?;
                self.set_parent(decl.into(), Some(module.into()))
            }
            Change::DeclReplaced {
                old,
                new,
                module,
                index,
            } => {
                self.remove_item(module, index, new)?;
                self.insert_item(module, index, old)?;
                self.set_parent(new.into(), None)?;
                self.set_parent(old.into(), Some(module.into()))
            }
            Change::FunctionRenamed { function, old } => {
                self.functions
                    .get_mut(function.index())
                    .ok_or_else(|| AstError::UnknownNode {
                        node: function.into(),
                    })?
                    .set_name(old);
                Ok(())
            }
            Change::ExternFunctionRenamed { function, old } => {
                self.extern_functions
                    .get_mut(function.index())
                    .ok_or_else(|| AstError::UnknownNode {
                        node: function.into(),
                    })?
                    .set_name(old);
                Ok(())
            }
            Change::DeclMoved {
                decl,
                module,
                from,
                to,
            } => {
                self.remove_item(module, to, decl)?;
                self.insert_item(module, from, decl)
            }
            Change::ExprReplaced { slot, old, new } => {
                self.overwrite_slot(slot, old)?;
                self.set_parent(new.into(), None)?;
                self.set_parent(old.into(), Some(slot.node()))
            }
            Change::ExprMoved { expr, from, to } => {
                self.vacate_slot(to)?;
                match from {
                    Some(from) => {
                        self.fill_slot(from, expr)?;
                        self.set_parent(expr.into(), Some(from.node()))
                    }
                    None => self.set_parent(expr.into(), None),
                }
            }
        }
    }

    /// Removes `decl` from `index` of the root of `module`.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the module does not exist and
    /// [`AstError::Detached`] if `decl` is not at `index`.
    fn remove_item(
        &mut self,
        module: ModuleId,
        index: usize,
        decl: DeclId,
    ) -> Result<(), AstError> {
        let items = self.items_mut(module)?;
        if items.get(index) != Some(&decl) {
            return Err(AstError::Detached { node: decl.into() });
        }
        items.remove(index);
        Ok(())
    }

    /// Inserts `decl` at `index` of the root of `module`.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::UnknownNode`] if the module does not exist and
    /// [`AstError::Detached`] if `index` lies after the end of the root.
    fn insert_item(
        &mut self,
        module: ModuleId,
        index: usize,
        decl: DeclId,
    ) -> Result<(), AstError> {
        let items = self.items_mut(module)?;
        if index > items.len() {
            return Err(AstError::Detached { node: decl.into() });
        }
        items.insert(index, decl);
        Ok(())
    }
}
