//! The handle table of token sequences (decision
//! 0016-token-sequences-and-inject, §2): one [`TokenSequenceHandle`] per
//! token-sequence literal.
//!
//! In Milestone 3a every token sequence is a literal, and a literal denotes
//! the same immutable sequence every time it is evaluated. BIR therefore
//! refers to a literal by the constant `Constant::TokenSequence(handle)`,
//! and the interpreter passes the handle around without looking into it.
//! Sema keeps the table from handle to literal; no host method creates or
//! resolves a sequence.
//!
//! Handles are numbered in the order of the literals in the function
//! bodies, then in the bodies of the compile-time blocks: the functions in
//! declaration order (the static functions of a class at the class's
//! position, in member order), then the blocks in source order, each body in source
//! order (its statements, then its tail expression, each expression in a
//! pre-order walk). Numbering the blocks after the functions keeps the
//! handles of the functions independent of the blocks. The literals of the
//! functions that the blocks inject follow, in the order of the constructed
//! program, so the handles of the input stay the same once the program is
//! constructed (decision 0016-token-sequences-and-inject, §2). The
//! numbering is deterministic, so the BIR dump is too. The table only grows
//! within a revision of the input: AST IDs are never reused, so a handle
//! never changes its literal.

use std::collections::HashMap;

use backseat_ast::{Ast, Expr, ExprId, Stmt};
use backseat_interpreter::TokenSequenceHandle;

use crate::database::Database;
use crate::scope::program_functions;
use crate::walk::{ExprWalk, WalkEvent};

/// The handles of the token-sequence literals of an input.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct TokenSequences {
    /// The literal of each handle, indexed by the handle's number.
    literals: Vec<ExprId>,
    /// The handle of each literal.
    handles: HashMap<ExprId, TokenSequenceHandle>,
}

impl TokenSequences {
    /// Assigns a handle to every token-sequence literal of the function
    /// bodies and the compile-time blocks of the database's input, then to
    /// the literals of the functions that the blocks injected, once the
    /// program is constructed.
    ///
    /// A literal beyond the `u32` range of handles gets none; the BIR
    /// builder reports it as an internal error.
    pub(crate) fn collect(db: &Database) -> Self {
        let mut table = Self::default();
        table.add_bodies(db.ast());
        table.add_bodies(db.program_now());
        table
    }

    /// Assigns a handle to every literal of the function bodies and the
    /// compile-time blocks of `ast` that has none yet, in the order of the
    /// [module documentation](self).
    fn add_bodies(&mut self, ast: &Ast) {
        let bodies = program_functions(ast)
            .into_iter()
            .filter_map(|function| Some(ast.function(function)?.body()))
            .chain(ast.comptime_blocks().map(|(_, block)| block.body()));
        for body in bodies {
            let Some(block) = ast.block(body) else {
                continue;
            };
            let roots = block
                .statements()
                .iter()
                .filter_map(|&statement| ast.stmt(statement).map(Stmt::expr))
                .chain(block.tail());
            for root in roots {
                for event in ExprWalk::new(ast, root) {
                    if let WalkEvent::Enter(id) = event
                        && let Some(Expr::TokenSequence(_)) = ast.expr(id)
                        && !self.handles.contains_key(&id)
                    {
                        self.add(id);
                    }
                }
            }
        }
    }

    /// Assigns the next handle to the literal `literal`, unless all handles
    /// are in use.
    fn add(&mut self, literal: ExprId) {
        let Ok(index) = u32::try_from(self.literals.len()) else {
            return;
        };
        let handle = TokenSequenceHandle::new(index);
        self.literals.push(literal);
        self.handles.insert(literal, handle);
    }

    /// The handle of the literal `literal`, or `None` if it is not a
    /// token-sequence literal of a function body or a compile-time block.
    pub(crate) fn handle(&self, literal: ExprId) -> Option<TokenSequenceHandle> {
        self.handles.get(&literal).copied()
    }

    /// The literal that `handle` refers to, or `None` if no literal has the
    /// handle.
    pub(crate) fn literal(&self, handle: TokenSequenceHandle) -> Option<ExprId> {
        usize::try_from(handle.index())
            .ok()
            .and_then(|index| self.literals.get(index))
            .copied()
    }
}
