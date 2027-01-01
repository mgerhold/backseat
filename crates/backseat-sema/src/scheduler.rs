//! The scheduler of the construction (decision
//! 0025-modules-imports-and-the-scheduler, §14): the lifecycle state of
//! each module, the fixed order, the requests into other modules, nested
//! construction and the cycles across modules.
//!
//! # States and the fixed order
//!
//! Each module is [`ModuleState::NotStarted`], [`ModuleState::Processing`]
//! or [`ModuleState::Finalized`]. Constructing a module is the walk of
//! decisions 0014 §3 and 0021 §9 over its own declarations
//! ([`construct::steps`]); when the walk has ended, the module is
//! Finalized. [`construct_all`] takes each module in module-path order and
//! constructs it if it is still `NotStarted`, so every module is constructed,
//! whether any module imports it or not.
//!
//! # Requests
//!
//! The **units** of the construction are the compile-time blocks, while
//! their bodies are checked and while they run, the hook runs (decision
//! 0026-initialization-hooks-and-edit-ownership, §7), while their handler's
//! signature is checked and while they run, and the fixings of field types
//! ([`Unit`]). The unit that the analysis currently works for is the
//! innermost one on the active stack. When the analysis needs more of a
//! declaration of another module than its written name and identity (the
//! table of decision 0025 §15), it **requests** that module ([`request`]):
//!
//! - a Finalized module is served as it stands;
//! - a `NotStarted` module is constructed first, inside the request, while
//!   the requester waits: its blocks run in their own transactions, on top
//!   of the active stack, so that each of its blocks counts as one level of
//!   the nesting limit; then the request is served (or fails, if the
//!   construction doomed the requester), and the requester's operations go
//!   on: the nested construction invalidates nothing of them (decision
//!   0027-dependency-tracking-and-invalidation, §8);
//! - a Processing module closes a cycle ([`Requested::Failed`]).
//!
//! A use of the requester's own module is no request.
//!
//! # Cycles
//!
//! A request into a Processing module closes a cycle: the module waits,
//! directly or through others, on the requester. The requests waiting on
//! nested constructions ([`Waiting`]) from the requested module's waiting
//! unit to the request that closed the cycle are the cycle. Every unit of
//! the cycle fails without a diagnostic of its own: it is **doomed**
//! ([`Scheduler::is_doomed`]), so a block is rolled back and a field gets
//! the error type, also a requester whose request was served by a nested
//! construction that closed the cycle through it. The cycle is reported
//! once, with `E0041` (a circular compile-time dependency) on the request
//! of the unit that comes first in module-path order, then source order.
//!
//! The cycles and the doomed units are not derived results: like the
//! active stack, no event discards them, nor does a cancellation. A canceled analysis repeats the same requests in the
//! same order, so a cycle detected before the cancellation is detected
//! again, and reported once.
//!
//! # Cancellation
//!
//! When the analysis is canceled, every walk that a cancellation
//! interrupts returns to `NotStarted` and keeps its position: the next
//! analysis of the same revision continues it at the canceled step, and a
//! request into such a module continues its walk instead of reporting a
//! cycle.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use backseat_ast::{ComptimeBlockId, FieldId, ModuleId, NodeId, Origin};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;

use crate::construct::{self, block_keyword_span, run_name};
use crate::database::Database;
use crate::evaluation::{Canceled, field_unit_name};
use crate::resolve::{node_span, with_primary};
use crate::tracking::Key;

/// Code of the diagnostic for a compile-time evaluation that depends on
/// its own result, here a cycle of requests across modules.
const EVALUATION_CYCLE: &str = "E0041";

/// The lifecycle state of a module (decision
/// 0025-modules-imports-and-the-scheduler, §14).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum ModuleState {
    /// Its walk has not started, or a cancellation interrupted it.
    #[default]
    NotStarted,
    /// Its walk runs, or waits for a module that it requested.
    Processing,
    /// Its walk has ended.
    Finalized,
}

/// A unit of the construction, which requests other modules.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Unit {
    /// A compile-time block, while its body is checked or while it runs, or
    /// a hook run, while its handler's signature is checked or while it
    /// runs (decision 0026-initialization-hooks-and-edit-ownership, §7).
    Run(Origin),
    /// The fixing of the type of a field.
    Field(FieldId),
}

impl Unit {
    /// The unit of the compile-time block `block`.
    pub(crate) const fn block(block: ComptimeBlockId) -> Self {
        Self::Run(Origin::Block(block))
    }

    /// The node of the unit: the block, the class of a hook or attribute
    /// run, whose module registered the hook or holds the attribute, or the
    /// field.
    fn node(self) -> NodeId {
        match self {
            Self::Run(Origin::Block(block)) => block.into(),
            Self::Run(Origin::Hook { class, .. } | Origin::Attribute { class, .. }) => class.into(),
            Self::Field(field) => field.into(),
        }
    }

    /// The name of the unit in the note of `E0041`: `a::comptime@5:1` for
    /// a block, `a::Point::hook@6:5` for a hook run,
    /// `a::Point::attribute@1:3` for an attribute run, `a::type@3:8` for
    /// the site of a field's type.
    fn name(self, db: &Database) -> String {
        match self {
            Self::Run(origin) => run_name(db, origin),
            Self::Field(field) => field_unit_name(db, field),
        }
    }

    /// The span of the unit, the label of a request without a span of its
    /// own: the `comptime` keyword of a block, the argument of the
    /// registration of a hook run, the path of the attribute of an
    /// attribute run, the type position of a field.
    fn span(self, db: &Database) -> Option<Span> {
        match self {
            Self::Run(Origin::Block(block)) => block_keyword_span(db, block),
            Self::Run(Origin::Hook { registration, .. }) => {
                crate::hooks::argument_span(db, registration)
            }
            Self::Run(Origin::Attribute { attribute, .. }) => {
                crate::attributes::path_span(db, attribute)
            }
            Self::Field(field) => db
                .program_now()
                .field(field)
                .and_then(|field| node_span(db, field.ty().into())),
        }
    }
}

/// The position of a module's walk.
#[derive(Clone, Copy, Default, Debug)]
struct Walk {
    /// The state of the module.
    state: ModuleState,
    /// The index of the next step of the walk.
    next: usize,
}

/// A request that waits for the nested construction of the module it
/// requested.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Waiting {
    /// The unit that requested.
    unit: Unit,
    /// The module of the unit.
    module: ModuleId,
    /// The module requested.
    target: ModuleId,
    /// The span of the request, if it has one: a call or a path.
    request: Option<Span>,
}

/// A cycle of requests across modules.
#[derive(Clone, Debug)]
struct ModuleCycle {
    /// The units of the cycle, in the order of their requests.
    units: Vec<Unit>,
    /// The diagnostic `E0041` that reports it.
    diagnostic: Diagnostic,
}

/// The result of a request into another module.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Requested {
    /// The module is served as it stands: it is the requester's own, it is
    /// Finalized, or no construction runs.
    Served,
    /// The request fails: it closed a cycle, or its unit is on one.
    Failed,
}

/// The state of the scheduler in one revision; it is not a derived result
/// (see the [module documentation](self)).
#[derive(Default, Debug)]
pub(crate) struct Scheduler {
    /// The walk of each module that has started.
    walks: RefCell<HashMap<ModuleId, Walk>>,
    /// The requests waiting on nested constructions, outermost first.
    waiting: RefCell<Vec<Waiting>>,
    /// The cycles across modules detected so far.
    cycles: RefCell<Vec<ModuleCycle>>,
    /// The units on a cycle across modules, which fail.
    doomed: RefCell<HashSet<Unit>>,
}

impl Scheduler {
    /// The state of the module `module`.
    pub(crate) fn state(&self, module: ModuleId) -> ModuleState {
        self.walks
            .borrow()
            .get(&module)
            .map_or(ModuleState::NotStarted, |walk| walk.state)
    }

    /// Sets the state of the module `module`.
    pub(crate) fn set_state(&self, module: ModuleId, state: ModuleState) {
        self.walks.borrow_mut().entry(module).or_default().state = state;
    }

    /// The index of the next step of the walk of `module`.
    fn next(&self, module: ModuleId) -> usize {
        self.walks.borrow().get(&module).map_or(0, |walk| walk.next)
    }

    /// Moves the walk of `module` past its step at `index`.
    fn pass(&self, module: ModuleId, index: usize) {
        self.walks.borrow_mut().entry(module).or_default().next = index.saturating_add(1);
    }

    /// Whether the unit `unit` is on a cycle across modules, so that it
    /// fails without a diagnostic of its own.
    pub(crate) fn is_doomed(&self, unit: Unit) -> bool {
        self.doomed.borrow().contains(&unit)
    }

    /// The diagnostics `E0041` of the cycles across modules, in the order
    /// they were detected.
    pub(crate) fn diagnostics(&self) -> Vec<Diagnostic> {
        self.cycles
            .borrow()
            .iter()
            .map(|cycle| cycle.diagnostic.clone())
            .collect()
    }
}

/// Checks the initializations of all modules, once, and then constructs
/// every module that is not Finalized, in module-path order (see the
/// [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if a step is canceled; the interrupted walks stay
/// resumable.
pub(crate) fn construct_all(db: &Database) -> Result<(), Canceled> {
    construct::check_initializations(db);
    let modules: Vec<ModuleId> = db.ast().modules().collect();
    for module in modules {
        if db.construction().scheduler().state(module) != ModuleState::Finalized {
            construct_module(db, module)?;
        }
    }
    Ok(())
}

/// Constructs the module `module`: walks its steps from the one it stands
/// at, then marks it Finalized.
///
/// # Errors
///
/// Returns [`Canceled`] if a step is canceled; the module returns to
/// `NotStarted` at that step.
fn construct_module(db: &Database, module: ModuleId) -> Result<(), Canceled> {
    let scheduler = db.construction().scheduler();
    scheduler.set_state(module, ModuleState::Processing);
    let steps = construct::steps(db.ast(), module);
    loop {
        let index = scheduler.next(module);
        let Some(&step) = steps.get(index) else {
            break;
        };
        if construct::run_step(db, step).is_err() {
            scheduler.set_state(module, ModuleState::NotStarted);
            return Err(Canceled);
        }
        scheduler.pass(module, index);
    }
    scheduler.set_state(module, ModuleState::Finalized);
    db.tracker().finalize(module);
    Ok(())
}

/// The module of the unit `unit`, as the program stands now.
fn unit_module(db: &Database, unit: Unit) -> Option<ModuleId> {
    db.program_now().module_of(unit.node())
}

/// Requests the module `target` for the unit that the analysis works for
/// now, with the span `request` of the call or path that needs it, if
/// there is one (see the [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if the nested construction of `target` is
/// canceled.
pub(crate) fn request(
    db: &Database,
    target: ModuleId,
    request: Option<Span>,
) -> Result<Requested, Canceled> {
    let construction = db.construction();
    if !construction.is_running() {
        return Ok(Requested::Served);
    }
    let Some(unit) = db.evaluation_state().current_unit() else {
        return Ok(Requested::Served);
    };
    let Some(module) = unit_module(db, unit).filter(|&module| module != target) else {
        return Ok(Requested::Served);
    };
    let scheduler = construction.scheduler();
    match scheduler.state(target) {
        ModuleState::Finalized => {}
        ModuleState::NotStarted => {
            scheduler.waiting.borrow_mut().push(Waiting {
                unit,
                module,
                target,
                request,
            });
            // The requester's operations go on afterwards: the events of
            // the nested construction change keys of `target` only, which
            // they have not read (decision
            // 0027-dependency-tracking-and-invalidation, §8).
            let suspended = construction.suspend();
            let constructed = construct_module(db, target);
            construction.resume(suspended);
            scheduler.waiting.borrow_mut().pop();
            constructed?;
        }
        ModuleState::Processing => {
            let waiting = Waiting {
                unit,
                module,
                target,
                request,
            };
            if close_cycle(db, waiting) {
                // The failure depends on the module being Processing, and on
                // the context of the run (§6, §8).
                let tracker = db.tracker();
                tracker.read(Key::Lifecycle(target), None);
                tracker.mark_context();
                return Ok(Requested::Failed);
            }
        }
    }
    Ok(if scheduler.is_doomed(unit) {
        // A unit on a cycle fails in its own context only.
        db.tracker().mark_context();
        Requested::Failed
    } else {
        Requested::Served
    })
}

/// Records the cycle that the request `closing` into a Processing module
/// closes, dooms its units and reports it once; returns whether the
/// requested module waits on a request, which it always does when the
/// scheduler is consistent.
fn close_cycle(db: &Database, closing: Waiting) -> bool {
    let scheduler = db.construction().scheduler();
    let mut entries: Vec<Waiting> = {
        let waiting = scheduler.waiting.borrow();
        let Some(start) = waiting
            .iter()
            .position(|entry| entry.module == closing.target)
        else {
            return false;
        };
        waiting.get(start..).unwrap_or_default().to_vec()
    };
    entries.push(closing);
    let units: Vec<Unit> = entries.iter().map(|entry| entry.unit).collect();
    scheduler.doomed.borrow_mut().extend(units.iter().copied());
    if scheduler
        .cycles
        .borrow()
        .iter()
        .any(|cycle| cycle.units == units)
    {
        return true;
    }
    let diagnostic = cycle_diagnostic(db, entries);
    scheduler
        .cycles
        .borrow_mut()
        .push(ModuleCycle { units, diagnostic });
    true
}

/// The diagnostic `E0041` of the cycle of the requests `entries` across
/// modules (decision 0025-modules-imports-and-the-scheduler, §14,
/// "Cycles"): the message names the modules, the primary label is on the
/// request of the unit that comes first in module-path order, then source
/// order, a secondary label on each other request, and the note alternates
/// the units and the modules they wait for, starting at that unit.
fn cycle_diagnostic(db: &Database, mut entries: Vec<Waiting>) -> Diagnostic {
    let ast = db.ast();
    let rank = |module: ModuleId| ast.modules().position(|known| known == module);
    let first = entries
        .iter()
        .enumerate()
        .min_by_key(|(_, entry)| {
            (
                rank(entry.module),
                entry.unit.span(db).map(|span| span.range().start()),
            )
        })
        .map_or(0, |(index, _)| index);
    entries.rotate_left(first);
    let path = |module: ModuleId| {
        db.program_now()
            .module_path(module)
            .map_or_else(|| "?".to_owned(), ToString::to_string)
    };
    let modules: Vec<String> = entries
        .iter()
        .map(|entry| format!("`{}`", path(entry.module)))
        .collect();
    let listed = match modules.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => modules.concat(),
    };
    let label = |entry: &Waiting| {
        (
            entry.request.or_else(|| entry.unit.span(db)),
            format!("needs module `{}` finalized", path(entry.target)),
        )
    };
    let (span, text) = entries.first().map_or((None, String::new()), label);
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "circular compile-time dependency between modules {listed}"
        ))
        .with_code(EVALUATION_CYCLE),
        span,
        &text,
    );
    for entry in entries.iter().skip(1) {
        if let (Some(span), text) = label(entry) {
            diagnostic = diagnostic.with_secondary_label(span, text);
        }
    }
    let chain: Vec<String> = entries
        .iter()
        .flat_map(|entry| {
            [
                entry.unit.name(db),
                format!("module {}", path(entry.target)),
            ]
        })
        .collect();
    diagnostic.with_note(format!("cycle: {}", chain.join(" → ")))
}
