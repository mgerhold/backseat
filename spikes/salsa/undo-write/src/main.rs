//! Spike 2 of #501 (decision 0037): undoing a write.
//!
//! Decision 0027 §5 treats a rollback as the reverse edits: undoing an
//! injection is an event on the injected name's slot, which discards the
//! results that read the slot and nothing else, without early cutoff. In Salsa,
//! each edit and each reverse edit is an input write from outside, a new
//! revision. The program below models the keys of decision 0027 §2 as one
//! input per (module, name) slot and the rollback example of decision 0027:
//!
//! ```text
//! function base() ~> I32 { 1 }
//! function uses() ~> I32 { helper() }
//! comptime {
//!     base();
//!     inject(`{ function helper() ~> I32 { base() } }`);
//!     uses();
//!     inject(`{ function helper() ~> I32 { 2 } }`);   // E0004, rollback
//! }
//! ```

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use salsa::Setter;

/// A (module, name) slot of decision 0027 §2: whether the name is declared.
#[salsa::input]
struct Slot {
    /// Whether a declaration fills the slot.
    #[returns(copy)]
    declared: bool,
}

/// Counts executions per query, outside Salsa's storage.
#[derive(Default, Clone)]
struct Counters(Arc<Mutex<BTreeMap<&'static str, usize>>>);

impl Counters {
    /// Counts one execution of `query`.
    fn count(&self, query: &'static str) {
        *self.0.lock().unwrap().entry(query).or_default() += 1;
    }

    /// The executions of `query` so far.
    fn get(&self, query: &'static str) -> usize {
        self.0.lock().unwrap().get(query).copied().unwrap_or(0)
    }
}

/// The database trait of the spike.
#[salsa::db]
trait Db: salsa::Database {
    /// The execution counters.
    fn counters(&self) -> &Counters;
}

/// The database of the spike.
#[salsa::db]
#[derive(Default, Clone)]
struct Database {
    /// Salsa's storage.
    storage: salsa::Storage<Self>,
    /// The execution counters.
    counters: Counters,
}

#[salsa::db]
impl salsa::Database for Database {}

#[salsa::db]
impl Db for Database {
    fn counters(&self) -> &Counters {
        &self.counters
    }
}

/// The BIR of `base`: reads only the slot `base`.
#[salsa::tracked(returns(copy))]
fn bir_base(db: &dyn Db, base: Slot) -> bool {
    db.counters().count("bir_base");
    base.declared(db)
}

/// The check of `uses`: reads the slot `helper`.
#[salsa::tracked(returns(clone))]
fn check_uses(db: &dyn Db, helper: Slot) -> Result<(), String> {
    db.counters().count("check_uses");
    if helper.declared(db) {
        Ok(())
    } else {
        Err("E0005: cannot find `helper`".to_string())
    }
}

/// A result that reads the check of `uses` (the file's error count).
#[salsa::tracked(returns(copy))]
fn error_count(db: &dyn Db, helper: Slot) -> usize {
    db.counters().count("error_count");
    usize::from(check_uses(db, helper).is_err())
}

/// Prints and checks the executions so far.
fn expect(db: &Database, step: &str, bir_base: usize, check_uses: usize, error_count: usize) {
    let counters = db.counters();
    let actual = [
        counters.get("bir_base"),
        counters.get("check_uses"),
        counters.get("error_count"),
    ];
    println!(
        "{step:<58} bir_base {} check_uses {} error_count {}",
        actual[0], actual[1], actual[2]
    );
    assert_eq!(actual, [bir_base, check_uses, error_count], "{step}");
}

fn main() {
    let mut db = Database::default();
    let base = Slot::new(&db, true);
    let helper = Slot::new(&db, false);

    // A. The rollback example of decision 0027.
    assert!(bir_base(&db, base));
    assert_eq!(error_count(&db, helper), 1);
    expect(
        &db,
        "A1 before the block: base built, `uses` checked",
        1,
        1,
        1,
    );

    helper.set_declared(&mut db).to(true); // inject(helper)
    assert!(bir_base(&db, base));
    assert_eq!(error_count(&db, helper), 0);
    expect(
        &db,
        "A2 injection, the run reads `uses`: base reused",
        1,
        2,
        2,
    );

    helper.set_declared(&mut db).to(false); // rollback: the reverse edit
    assert!(bir_base(&db, base));
    assert_eq!(error_count(&db, helper), 1);
    expect(
        &db,
        "A3 rollback: dependents of `helper` again, base kept",
        1,
        3,
        3,
    );

    // B. An edit undone before anything read it (a run that fails early).
    helper.set_declared(&mut db).to(true);
    helper.set_declared(&mut db).to(false);
    assert_eq!(error_count(&db, helper), 1);
    expect(&db, "B  edit and undo, no read between: backdated", 1, 4, 3);

    // C. Writing the value the input already has.
    helper.set_declared(&mut db).to(false);
    assert_eq!(error_count(&db, helper), 1);
    expect(
        &db,
        "C  a write of the same value still re-executes",
        1,
        5,
        3,
    );

    println!("ok: each write is a revision; setters never compare; backdating stops the cascade");
}
