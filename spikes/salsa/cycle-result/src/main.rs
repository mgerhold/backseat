//! Spike 4 of #501 (decision 0037): `cycle_result` and a cycle diagnostic.
//!
//! Decision 0025 §14: a request into a module that is Processing closes a
//! cycle; every unit of the cycle fails without a diagnostic of its own, and
//! `E0041` (a circular compile-time dependency between modules) is reported
//! once per cycle, with its primary label on the request first in module-path
//! order, then source order, secondary labels on the other requests, and the
//! chain as a note. The program below models the requests of
//! `tests/modules/cross-module-cycle` (`a`'s block requests `b`, whose block
//! requests `a`) as a tracked function per unit.

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use salsa::{Accumulator, Setter};

/// A module with the module that its one block requests.
#[salsa::input]
struct Module {
    /// The module's path.
    #[returns(clone)]
    name: String,
    /// The module requested by its block, if any.
    #[returns(copy)]
    request: Option<Module>,
}

/// A diagnostic, collected with Salsa's accumulators.
#[salsa::accumulator]
struct Diagnostic(String);

/// The outcome of a module's block.
#[derive(Clone, Debug, PartialEq, Eq, Hash, salsa::SalsaValue)]
enum Outcome {
    /// The block ran and committed.
    Committed,
    /// The block failed.
    Failed,
}

/// The database trait of the spike.
#[salsa::db]
trait Db: salsa::Database {
    /// Calls of the cycle fallback, with the module it was called for.
    fn fallbacks(&self) -> &Mutex<Vec<String>>;
}

/// The database of the spike.
#[salsa::db]
#[derive(Default, Clone)]
struct Database {
    /// Salsa's storage.
    storage: salsa::Storage<Self>,
    /// Calls of the cycle fallback.
    fallbacks: Arc<Mutex<Vec<String>>>,
}

#[salsa::db]
impl salsa::Database for Database {}

#[salsa::db]
impl Db for Database {
    fn fallbacks(&self) -> &Mutex<Vec<String>> {
        &self.fallbacks
    }
}

/// Runs a module's block with the default cycle strategy.
#[salsa::tracked(returns(clone))]
fn run_block_default(db: &dyn Db, module: Module) -> Outcome {
    match module.request(db) {
        Some(other) => run_block_default(db, other),
        None => Outcome::Committed,
    }
}

/// Runs a module's block; a cycle makes every query of it return the fallback.
#[salsa::tracked(returns(clone), cycle_result = block_in_cycle)]
fn run_block(db: &dyn Db, module: Module) -> Outcome {
    match module.request(db) {
        Some(other) => run_block(db, other),
        None => Outcome::Committed,
    }
}

/// The fallback: it sees the query's own input, not the cycle.
fn block_in_cycle(db: &dyn Db, _id: salsa::Id, module: Module) -> Outcome {
    db.fallbacks().lock().unwrap().push(module.name(db));
    Outcome::Failed
}

/// As `run_block`, but the request also reports a diagnostic.
#[salsa::tracked(returns(clone), cycle_result = block_in_cycle)]
fn run_block_reporting(db: &dyn Db, module: Module) -> Outcome {
    match module.request(db) {
        Some(other) => {
            Diagnostic(format!(
                "`{}` needs `{}` finalized",
                module.name(db),
                other.name(db)
            ))
            .accumulate(db);
            run_block_reporting(db, other)
        }
        None => Outcome::Committed,
    }
}

fn main() {
    let mut db = Database::default();
    let a = Module::new(&db, "a".to_string(), None);
    let b = Module::new(&db, "b".to_string(), Some(a));
    a.set_request(&mut db).to(Some(b));

    // 1. The default strategy panics on a cycle.
    panic::set_hook(Box::new(|_| {}));
    let default = panic::catch_unwind(AssertUnwindSafe(|| run_block_default(&db, a)));
    let message = default.err().and_then(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string()))
    });
    println!("default strategy: panic: {message:?}");
    assert!(message.is_some(), "a cycle panics by default");

    // 2. cycle_result: every query of the cycle gets the fallback.
    let outcome_a = run_block(&db, a);
    let outcome_b = run_block(&db, b);
    let fallbacks = db.fallbacks().lock().unwrap().clone();
    println!("cycle_result: a {outcome_a:?}, b {outcome_b:?}, fallback called for {fallbacks:?}");
    assert_eq!((outcome_a, outcome_b), (Outcome::Failed, Outcome::Failed));
    assert_eq!(fallbacks, ["a", "b", "a", "b", "a"], "not once per cycle");

    // 3. A diagnostic accumulated inside the cycle.
    let reporting = panic::catch_unwind(AssertUnwindSafe(|| {
        let outcome = run_block_reporting(&db, a);
        let diagnostics: Vec<String> = run_block_reporting::accumulated::<Diagnostic>(&db, a)
            .into_iter()
            .map(|diagnostic| diagnostic.0.clone())
            .collect();
        (outcome, diagnostics)
    }));
    let _ = panic::take_hook();
    let message = reporting.err().and_then(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string()))
    });
    println!("accumulated in a cycle: panic: {message:?}");
    assert!(
        message.is_some_and(|text| text.contains("doesn't support accumulated values")),
        "accumulators are rejected in cycles"
    );
    println!("ok");
}
