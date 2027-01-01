//! The memo tables of memoized factories (decision
//! 0022-factories-and-identity, §8): the entries of the calls of
//! `Memoize(F)` by key, the log of the calls that used them, the failures
//! they cache, and the diagnostic of a memoized call that re-enters itself
//! (`E0060`).
//!
//! # Entries
//!
//! A key is the factory with the call's arguments, a `Type` compared by
//! identity and an `I32` by value. The first call with a key **misses**: it
//! runs the factory as a nested evaluation, owned by the new **memo entry**,
//! and records the result. Every later call **hits**: it returns the
//! recorded type without running the factory, so it creates nothing and
//! shifts no occurrence of its caller. A miss that fails records a **failed
//! entry**: later calls fail at once, without a diagnostic of their own; the
//! entry keeps the diagnostic of the failure, which the database reports
//! once. A failure through the nesting limit (`E0044`) or a cancellation is
//! not recorded, and neither is a miss that a deferral abandons: a later
//! call misses again.
//!
//! The table belongs to the input revision, like the creation log: it
//! survives the internal revisions, rollbacks and abandoned evaluations, and
//! an entry is never run again within the input revision.
//!
//! # The use log
//!
//! Every memoized call of a unit, hits included, is logged with its unit,
//! the number of the call within the unit's run and the unit's occurrence
//! count at the call. "The first call of a key" means the first in the
//! fixed order of decision 0022, §9 (owner preference 2 on #338), never the
//! first in time, so that the results don't depend on the order of
//! queries: it orders the creations of the entry (numbering rule 3) and
//! carries the label ``first called with `(I32)` here``. Calls in detached
//! code don't count.

use std::cell::RefCell;
use std::collections::HashMap;

use backseat_ast::{FunctionId, NodeId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{FrameInfo, TypeHandle, Value};

use crate::created::Owner;
use crate::database::{Database, qualified_name, type_name};
use crate::evaluation::{Deep, EvaluationSite, with_frame_labels};
use crate::memoize::NOT_MEMOIZABLE;
use crate::resolve::with_primary;

/// The identity of a memo entry: the index of its key in the table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct MemoId(u32);

impl MemoId {
    /// The index of the entry's key.
    pub(crate) const fn index(self) -> u32 {
        self.0
    }
}

/// The key of a memo entry: the factory and the arguments of the call.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct MemoKey {
    /// The memoized factory.
    pub(crate) factory: FunctionId,
    /// The arguments, each a `Type` or an `I32`.
    pub(crate) args: Vec<Value>,
}

/// The state of a memo entry.
#[derive(Clone, Debug)]
pub(crate) enum EntryState {
    /// The miss is running. A re-entry with the same key attaches its
    /// diagnostic here, which the failed entry then keeps.
    Running {
        /// The diagnostics attached so far.
        diagnostics: Vec<Diagnostic>,
    },
    /// The miss returned a type.
    Complete {
        /// The recorded type.
        handle: TypeHandle,
        /// The nesting height of the miss, the miss included.
        height: u32,
        /// The served function or entry with the largest height, if one
        /// has a height above zero.
        deepest: Option<Deep>,
    },
    /// The miss failed.
    Failed {
        /// The diagnostics of the failure, reported once by the database;
        /// empty for a failure through errors that are reported elsewhere.
        diagnostics: Vec<Diagnostic>,
    },
}

/// A memoized call of a unit.
#[derive(Clone, Copy, Debug)]
struct Use {
    /// The entry that the call used.
    memo: MemoId,
    /// The occurrence count of the unit at the call: the number of the
    /// unit's own creations before it.
    position: u32,
    /// The call, if it has a span.
    call: Option<Span>,
}

/// The memo tables of an input revision and the use log.
#[derive(Debug, Default)]
pub(crate) struct Memos {
    /// The keys by identity.
    keys: RefCell<Vec<MemoKey>>,
    /// The identity of each key.
    ids: RefCell<HashMap<MemoKey, MemoId>>,
    /// The state of each entry that has been missed.
    entries: RefCell<HashMap<MemoId, EntryState>>,
    /// The memoized calls by unit and number of the call within the unit's
    /// run. A later analysis of the unit replaces its uses.
    uses: RefCell<HashMap<(Owner, u32), Use>>,
}

impl Memos {
    /// The identity of the entry with the key `key`, allocated on first
    /// use; `None` if the table is full.
    pub(crate) fn intern(&self, key: MemoKey) -> Option<MemoId> {
        if let Some(&id) = self.ids.borrow().get(&key) {
            return Some(id);
        }
        let mut keys = self.keys.borrow_mut();
        let id = MemoId(u32::try_from(keys.len()).ok()?);
        keys.push(key.clone());
        self.ids.borrow_mut().insert(key, id);
        Some(id)
    }

    /// The key of the entry `id`.
    pub(crate) fn key(&self, id: MemoId) -> Option<MemoKey> {
        let index = usize::try_from(id.0).ok()?;
        self.keys.borrow().get(index).cloned()
    }

    /// The state of the entry `id`, or `None` if it has not been missed or
    /// its miss recorded nothing.
    pub(crate) fn state(&self, id: MemoId) -> Option<EntryState> {
        self.entries.borrow().get(&id).cloned()
    }

    /// Marks the miss of the entry `id` as running.
    pub(crate) fn start(&self, id: MemoId) {
        self.entries.borrow_mut().insert(
            id,
            EntryState::Running {
                diagnostics: Vec::new(),
            },
        );
    }

    /// Records the type `handle` that the miss of the entry `id` returned,
    /// with the miss's nesting height and deepest served function or
    /// entry.
    pub(crate) fn complete(
        &self,
        id: MemoId,
        handle: TypeHandle,
        height: u32,
        deepest: Option<Deep>,
    ) {
        self.entries.borrow_mut().insert(
            id,
            EntryState::Complete {
                handle,
                height,
                deepest,
            },
        );
    }

    /// Records the failure of the entry `id` with `diagnostics`, after the
    /// diagnostics attached while it ran.
    pub(crate) fn fail(&self, id: MemoId, diagnostics: Vec<Diagnostic>) {
        let mut entries = self.entries.borrow_mut();
        let mut kept = match entries.remove(&id) {
            Some(
                EntryState::Running { diagnostics: kept }
                | EntryState::Failed { diagnostics: kept },
            ) => kept,
            Some(EntryState::Complete { .. }) | None => Vec::new(),
        };
        kept.extend(diagnostics);
        entries.insert(id, EntryState::Failed { diagnostics: kept });
    }

    /// Removes the entry `id` whose miss records nothing: it was abandoned,
    /// canceled or failed through the nesting limit. A diagnostic attached
    /// while it ran is kept in a failed entry, since its failure is cached.
    pub(crate) fn discard(&self, id: MemoId) {
        let mut entries = self.entries.borrow_mut();
        match entries.remove(&id) {
            Some(EntryState::Running { diagnostics }) if !diagnostics.is_empty() => {
                entries.insert(id, EntryState::Failed { diagnostics });
            }
            Some(_) | None => {}
        }
    }

    /// Attaches the diagnostic `diagnostic` to the entry `id`.
    fn attach(&self, id: MemoId, diagnostic: Diagnostic) {
        let mut entries = self.entries.borrow_mut();
        match entries.get_mut(&id) {
            Some(EntryState::Running { diagnostics } | EntryState::Failed { diagnostics }) => {
                diagnostics.push(diagnostic);
            }
            Some(EntryState::Complete { .. }) | None => {
                entries.insert(
                    id,
                    EntryState::Failed {
                        diagnostics: vec![diagnostic],
                    },
                );
            }
        }
    }

    /// Logs the memoized call `call_index` of the run of `owner`, which used
    /// the entry `memo` at the occurrence count `position`.
    pub(crate) fn record_use(
        &self,
        (owner, call_index): (Owner, u32),
        memo: MemoId,
        position: u32,
        call: Option<Span>,
    ) {
        self.uses.borrow_mut().insert(
            (owner, call_index),
            Use {
                memo,
                position,
                call,
            },
        );
    }

    /// The number of entries whose miss recorded a type.
    #[cfg(test)]
    pub(crate) fn complete_count(&self) -> usize {
        self.entries
            .borrow()
            .values()
            .filter(|state| matches!(state, EntryState::Complete { .. }))
            .count()
    }

    /// The nesting height and the deepest served function or entry of the
    /// complete entry `id`.
    pub(crate) fn height(&self, id: MemoId) -> Option<(u32, Option<Deep>)> {
        match self.entries.borrow().get(&id)? {
            EntryState::Complete {
                height, deepest, ..
            } => Some((*height, *deepest)),
            EntryState::Running { .. } | EntryState::Failed { .. } => None,
        }
    }

    /// The first call of the entry `id` in the fixed order of decision
    /// 0022-factories-and-identity, §9: its order key and its span. Only
    /// calls in attached code count; `None` if there is none. The entries
    /// in `visiting` are being ordered already, so a call in their runs is
    /// left out.
    pub(crate) fn first_use(
        &self,
        db: &Database,
        id: MemoId,
        visiting: &mut Vec<MemoId>,
    ) -> Option<(Vec<u64>, Option<Span>)> {
        if visiting.contains(&id) {
            return None;
        }
        visiting.push(id);
        // The uses are collected first, so that no borrow of the log is held
        // while the owners are ordered.
        #[expect(
            clippy::needless_collect,
            reason = "ordering an owner can read the use log again"
        )]
        let uses: Vec<((Owner, u32), Use)> = self
            .uses
            .borrow()
            .iter()
            .filter(|(_, used)| used.memo == id)
            .map(|(&key, &used)| (key, used))
            .collect();
        let first = uses
            .into_iter()
            .filter_map(|((owner, call_index), used)| {
                let mut key = owner_key(db, owner, visiting)?;
                key.extend([
                    u64::from(used.position).saturating_mul(2),
                    u64::from(call_index),
                ]);
                Some((key, used.call))
            })
            .min_by(|(left, _), (right, _)| left.cmp(right));
        visiting.pop();
        first
    }

    /// The diagnostics of the failed entries, each once, with the label on
    /// the entry's first call (see [`with_first_call`]).
    pub(crate) fn diagnostics(&self, db: &Database) -> Vec<Diagnostic> {
        let mut failed: Vec<(MemoId, Vec<Diagnostic>)> = self
            .entries
            .borrow()
            .iter()
            .filter_map(|(&id, state)| match state {
                EntryState::Failed { diagnostics } if !diagnostics.is_empty() => {
                    Some((id, diagnostics.clone()))
                }
                EntryState::Failed { .. }
                | EntryState::Running { .. }
                | EntryState::Complete { .. } => None,
            })
            .collect();
        failed.sort_by_key(|&(id, _)| id);
        failed
            .into_iter()
            .flat_map(|(id, diagnostics)| {
                let first = self
                    .first_use(db, id, &mut Vec::new())
                    .and_then(|(_, call)| call);
                let arguments = arguments(db, id);
                diagnostics
                    .into_iter()
                    .map(move |diagnostic| with_first_call(diagnostic, first, &arguments))
            })
            .collect()
    }
}

/// `diagnostic` of a failed entry with the label on the entry's first call
/// `first`, ``first called with `(I32)` here`` for the arguments
/// `arguments`: the primary label if the diagnostic has none, otherwise a
/// secondary one, unless the primary label is on that call already.
fn with_first_call(diagnostic: Diagnostic, first: Option<Span>, arguments: &str) -> Diagnostic {
    let Some(first) = first else {
        return diagnostic;
    };
    let label = format!("first called with `{arguments}` here");
    match diagnostic.primary_label() {
        None => diagnostic.with_primary_label_message(first, label),
        Some(primary) if primary.span() == first => diagnostic,
        Some(_) => diagnostic.with_secondary_label(first, label),
    }
}

/// The order key of the unit `owner` in the fixed order of decision
/// 0022-factories-and-identity, §9, without an occurrence, or `None` if the
/// unit is in detached code: a memo entry is ordered at its first call
/// ([`Memos::first_use`]).
pub(crate) fn owner_key(
    db: &Database,
    owner: Owner,
    visiting: &mut Vec<MemoId>,
) -> Option<Vec<u64>> {
    let attached = match owner {
        Owner::Site(site) | Owner::Instance(_, site) => is_attached(db, site_node(site)),
        Owner::Block(block) => is_attached(db, block.into()),
        Owner::Hook(_, class) | Owner::Attribute(_, class) => is_attached(db, class.into()),
        Owner::Expansion(use_) => is_attached(db, use_.into()),
        Owner::Memo(id) => {
            return db.memos().first_use(db, id, visiting).map(|(key, _)| key);
        }
    };
    attached.then(|| db.creations().unit_key(db, owner, visiting))
}

/// The node of the site `site`.
pub(crate) fn site_node(site: EvaluationSite) -> NodeId {
    match site {
        EvaluationSite::Transfer(expr) => expr.into(),
        EvaluationSite::Binding(stmt) => stmt.into(),
        EvaluationSite::Type(type_expr) => type_expr.into(),
    }
}

/// Whether `node` is part of the program, not of a detached subtree.
pub(crate) fn is_attached(db: &Database, node: NodeId) -> bool {
    let ast = db.program_now();
    let mut node = node;
    while let Some(parent) = ast.parent(node) {
        node = parent;
    }
    matches!(node, NodeId::Module(_))
}

/// The memoized factory of the entry `id` as diagnostics print it,
/// `Memoize(Box)`.
pub(crate) fn factory_name(db: &Database, id: MemoId) -> String {
    let name = db
        .memos()
        .key(id)
        .and_then(|key| qualified_name(db.program_now(), key.factory));
    format!("Memoize({})", name.as_deref().unwrap_or("?"))
}

/// The arguments of the entry `id` as diagnostics print them, `(I32, 3)`.
pub(crate) fn arguments(db: &Database, id: MemoId) -> String {
    let args: Vec<String> = db.memos().key(id).map_or_else(Vec::new, |key| {
        key.args
            .iter()
            .map(|arg| match arg {
                Value::Type(handle) => db
                    .type_for_handle(*handle)
                    .and_then(|ty| type_name(db, &ty))
                    .unwrap_or_else(|| "?".to_owned()),
                Value::I32(value) => value.to_string(),
                other @ (Value::Unit
                | Value::TokenSequence(_)
                | Value::Function(_)
                | Value::Memoized(_)) => backseat_ir::Constant::from(*other).to_string(),
            })
            .collect()
    });
    format!("({})", args.join(", "))
}

/// A memoized call whose key's miss is still running, propagated from the
/// run that made it out through the misses in between (decision
/// 0022-factories-and-identity, §8, "Re-entry with the same key").
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Reentry {
    /// The entry whose miss is running and was called again.
    pub(crate) start: MemoId,
    /// The memoized calls of the cycle, innermost first: the call that
    /// re-entered `start`, then for each miss in between the call that
    /// missed it.
    pub(crate) calls: Vec<(MemoId, Option<Span>)>,
    /// The frames of the run that re-entered, once known.
    pub(crate) stack: Option<Vec<FrameInfo>>,
}

impl Reentry {
    /// Records `stack` as the frames of the run that re-entered, unless
    /// they are known already.
    pub(crate) fn record_stack(&mut self, stack: &[FrameInfo]) {
        if self.stack.is_none() {
            self.stack = Some(stack.to_vec());
        }
    }

    /// Reports this re-entry ([`report_reentry`]) with `stack` as the
    /// frames of the run that re-entered, unless they are known already.
    pub(crate) fn report(mut self, db: &Database, stack: &[FrameInfo]) {
        self.record_stack(stack);
        report_reentry(db, &self);
    }
}

/// Attaches the diagnostic `E0060` of the re-entry `reentry` to the entry
/// on its cycle whose call comes first in source order, so that it is
/// reported once, with that entry's failure (owner preference 2 on #338).
///
/// The primary label is on that call, "called again with the same key"; a
/// cycle through several entries labels its other calls and names the
/// cycle in a note. The frames of the run that re-entered are the
/// call-stack labels.
pub(crate) fn report_reentry(db: &Database, reentry: &Reentry) {
    let mut calls = reentry.calls.clone();
    calls.reverse();
    let order =
        |call: &Option<Span>| call.map_or((true, None), |span| (false, Some(span.range().start())));
    let Some(index) = calls
        .iter()
        .enumerate()
        .min_by_key(|(_, (_, call))| order(call))
        .map(|(index, _)| index)
    else {
        return;
    };
    calls.rotate_left(index);
    let Some(&(holder, call)) = calls.first() else {
        return;
    };
    let message = format!(
        "the call of `{}` with `{}` depends on its own result",
        factory_name(db, holder),
        arguments(db, holder)
    );
    let mut diagnostic = with_primary(
        Diagnostic::error(message).with_code(NOT_MEMOIZABLE),
        call,
        "called again with the same key",
    );
    if calls.len() > 1 {
        for &(memo, call) in calls.iter().skip(1) {
            if let Some(span) = call {
                diagnostic = diagnostic.with_secondary_label(
                    span,
                    format!(
                        "calls `{}` with `{}`",
                        factory_name(db, memo),
                        arguments(db, memo)
                    ),
                );
            }
        }
        let names: Vec<String> = calls
            .iter()
            .chain(calls.first())
            .map(|&(memo, _)| format!("{}{}", factory_name(db, memo), arguments(db, memo)))
            .collect();
        diagnostic = diagnostic.with_note(format!("cycle: {}", names.join(" → ")));
    }
    let stack = reentry.stack.as_deref().unwrap_or_default();
    diagnostic = with_frame_labels(db, diagnostic, stack);
    db.memos().attach(holder, diagnostic);
}
