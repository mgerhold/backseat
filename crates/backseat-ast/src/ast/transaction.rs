//! Transactions of the AST store (decision 0014, §2): an undo journal of
//! the structural edits, with `begin`, `commit` and `roll_back`.
//!
//! The journal records each successful edit as the information needed to
//! invert it. Allocations are not journaled: they only append to the
//! arenas, and a node allocated in a rolled-back transaction stays in its
//! arena with its ID, detached or inside a detached subtree.

use super::{Ast, AstError, ExprSlot};
use crate::id::{DeclId, ExprId, FunctionId, NodeId};
use crate::node::Ident;

/// The result of [`Ast::roll_back`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RolledBack {
    /// The declarations that the transaction had attached to the file root
    /// and that the rollback detached, in their order in the root before
    /// the rollback.
    ///
    /// They stay in the store with their IDs, subtrees and provenance and
    /// can be inspected through the getters of the [`Ast`].
    pub detached: Vec<DeclId>,
}

/// One journaled edit, with what is needed to undo it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Change {
    /// [`Ast::insert_decl`] attached `decl` at `index` of the file root.
    DeclInserted {
        /// The inserted declaration.
        decl: DeclId,
        /// Its index in the file root after the insert.
        index: usize,
    },
    /// [`Ast::remove_decl`] detached `decl` from `index` of the file root.
    DeclRemoved {
        /// The removed declaration.
        decl: DeclId,
        /// Its index in the file root before the removal.
        index: usize,
    },
    /// [`Ast::replace_decl`] put `new` in the place of `old` at `index`.
    DeclReplaced {
        /// The replaced declaration, detached by the edit.
        old: DeclId,
        /// The replacement, attached by the edit.
        new: DeclId,
        /// The index of both in the file root.
        index: usize,
    },
    /// [`Ast::rename_function`] replaced the name `old` of `function`.
    FunctionRenamed {
        /// The renamed function.
        function: FunctionId,
        /// The name before the edit.
        old: Option<Ident>,
    },
    /// [`Ast::move_decl`] moved `decl` from index `from` of the file root
    /// to index `to`.
    DeclMoved {
        /// The moved declaration.
        decl: DeclId,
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
    /// Starts a transaction with an empty journal.
    ///
    /// Every edit requires an active transaction; see the
    /// [crate documentation](crate#transactions).
    ///
    /// # Errors
    ///
    /// Returns [`AstError::TransactionActive`] if a transaction is already
    /// active: transactions do not nest.
    pub fn begin(&mut self) -> Result<(), AstError> {
        if self.journal.is_some() {
            return Err(AstError::TransactionActive);
        }
        self.journal = Some(Vec::new());
        Ok(())
    }

    /// Ends the active transaction and keeps its edits.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active.
    pub fn commit(&mut self) -> Result<(), AstError> {
        self.journal
            .take()
            .map(|_| ())
            .ok_or(AstError::NoTransaction)
    }

    /// Ends the active transaction and undoes its edits, latest first.
    ///
    /// Afterward the file root, the parents, the names and the expression
    /// slots of every node that existed before [`Ast::begin`] are as they
    /// were then. Nodes allocated in the transaction stay in the store with
    /// their IDs; the declarations among them, and every other declaration
    /// that the transaction had attached to the file root, are detached and
    /// returned in [`RolledBack::detached`].
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] if no transaction is active. The
    /// undo steps invert edits that succeeded, so they fail only if the
    /// store is inconsistent, with the error of the failing step; the
    /// transaction has ended then.
    pub fn roll_back(&mut self) -> Result<RolledBack, AstError> {
        let journal = self.journal.take().ok_or(AstError::NoTransaction)?;
        let attached = self.items.clone();
        for change in journal.into_iter().rev() {
            self.undo(change)?;
        }
        let detached = attached
            .into_iter()
            .filter(|decl| !self.items.contains(decl))
            .collect();
        Ok(RolledBack { detached })
    }

    /// Whether a transaction is active.
    #[must_use]
    pub const fn in_transaction(&self) -> bool {
        self.journal.is_some()
    }

    /// Checks that a transaction is active, as every edit requires.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::NoTransaction`] otherwise.
    pub(super) const fn require_transaction(&self) -> Result<(), AstError> {
        if self.journal.is_some() {
            Ok(())
        } else {
            Err(AstError::NoTransaction)
        }
    }

    /// Appends a successful edit to the journal of the active transaction.
    pub(super) fn record(&mut self, change: Change) {
        if let Some(journal) = &mut self.journal {
            journal.push(change);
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
            Change::DeclInserted { decl, index } => {
                self.remove_item(index, decl)?;
                self.set_parent(decl.into(), None)
            }
            Change::DeclRemoved { decl, index } => {
                self.insert_item(index, decl)?;
                self.set_parent(decl.into(), Some(NodeId::Root))
            }
            Change::DeclReplaced { old, new, index } => {
                self.remove_item(index, new)?;
                self.insert_item(index, old)?;
                self.set_parent(new.into(), None)?;
                self.set_parent(old.into(), Some(NodeId::Root))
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
            Change::DeclMoved { decl, from, to } => {
                self.remove_item(to, decl)?;
                self.insert_item(from, decl)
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

    /// Removes `decl` from `index` of the file root.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::Detached`] if `decl` is not at `index`.
    fn remove_item(&mut self, index: usize, decl: DeclId) -> Result<(), AstError> {
        if self.items.get(index) != Some(&decl) {
            return Err(AstError::Detached { node: decl.into() });
        }
        self.items.remove(index);
        Ok(())
    }

    /// Inserts `decl` at `index` of the file root.
    ///
    /// # Errors
    ///
    /// Returns [`AstError::Detached`] if `index` lies after the end of the
    /// file root.
    fn insert_item(&mut self, index: usize, decl: DeclId) -> Result<(), AstError> {
        if index > self.items.len() {
            return Err(AstError::Detached { node: decl.into() });
        }
        self.items.insert(index, decl);
        Ok(())
    }
}
