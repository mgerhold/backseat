//! Spike 5 of #501 (decision 0037): cancellation by unwinding, and external
//! actions when Salsa executes a query again.
//!
//! Backseat cancels through `Result<_, Canceled>` (decision 0011 §3), and a
//! granted external read (`read_env`) happens once per input revision: the
//! read log records the answer, and every later read, also of a rerun, takes
//! it (decision 0015 §6). Architecture §9: a replay of externally observable
//! actions must follow the execution policy, not incidental cache behavior.

use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use salsa::{Cancelled, Database as _};

/// A `comptime` site that reads an environment variable.
#[salsa::input]
struct Site {
    /// The variable it reads.
    #[returns(clone)]
    variable: String,
}

/// State outside Salsa's storage: the environment and the read log.
#[derive(Default, Clone)]
struct Host {
    /// Calls of the environment provider: the external action.
    provider_calls: Arc<AtomicUsize>,
    /// The read log of decision 0015 §6: the first answer per name.
    read_log: Arc<Mutex<BTreeMap<String, String>>>,
    /// Set once a run has started.
    started: Arc<AtomicBool>,
    /// Executions of the long evaluation.
    evaluations: Arc<AtomicUsize>,
}

impl Host {
    /// Reads a variable from the environment, without the read log.
    fn provider(&self, name: &str) -> String {
        self.provider_calls.fetch_add(1, Ordering::SeqCst);
        format!("{name}=8080")
    }

    /// `read_env` with the read log: the provider is called once per name.
    fn read_env(&self, name: &str) -> String {
        let mut log = self.read_log.lock().unwrap();
        if let Some(answer) = log.get(name) {
            return answer.clone();
        }
        let answer = self.provider(name);
        log.insert(name.to_string(), answer.clone());
        answer
    }
}

/// The database trait of the spike.
#[salsa::db]
trait Db: salsa::Database {
    /// The state outside Salsa.
    fn host(&self) -> &Host;
}

/// The database of the spike.
#[salsa::db]
#[derive(Default, Clone)]
struct Database {
    /// Salsa's storage.
    storage: salsa::Storage<Self>,
    /// The state outside Salsa.
    host: Host,
}

#[salsa::db]
impl salsa::Database for Database {}

#[salsa::db]
impl Db for Database {
    fn host(&self) -> &Host {
        &self.host
    }
}

/// A long evaluation: reads the variable, then keeps running.
#[salsa::tracked(returns(clone))]
fn long_evaluation(db: &dyn Db, site: Site) -> String {
    db.host().evaluations.fetch_add(1, Ordering::SeqCst);
    let answer = db.host().read_env(&site.variable(db));
    db.host().started.store(true, Ordering::SeqCst);
    for _ in 0..5_000 {
        db.unwind_if_revision_cancelled();
        thread::sleep(Duration::from_millis(1));
        if !db.host().started.load(Ordering::SeqCst) {
            break;
        }
    }
    answer
}

/// A site value that calls the provider directly, evicted after one entry.
#[salsa::tracked(returns(clone), lru = 1)]
fn site_value_direct(db: &dyn Db, site: Site) -> String {
    db.host().provider(&site.variable(db))
}

/// The same site value through the read log.
#[salsa::tracked(returns(clone), lru = 1)]
fn site_value_logged(db: &dyn Db, site: Site) -> String {
    db.host().read_env(&site.variable(db))
}

fn main() {
    let mut db = Database::default();
    let port = Site::new(&db, "PORT".to_string());
    let home = Site::new(&db, "HOME".to_string());

    // 1. Cancellation is a panic payload that unwinds the running query.
    let handle = db.clone();
    let token = handle.cancellation_token();
    let worker = thread::spawn(move || {
        Cancelled::catch(AssertUnwindSafe(|| long_evaluation(&handle, port)))
            .map_err(|cancelled| format!("{cancelled:?}"))
    });
    while !db.host().started.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(1));
    }
    token.cancel();
    let canceled = worker.join().unwrap();
    println!("canceled run: {canceled:?}");
    assert_eq!(canceled, Err("Local".to_string()));

    // 2. The canceled query stored no result and runs again; the read log,
    //    kept outside Salsa, survives, so the provider is not called again.
    db.host().started.store(false, Ordering::SeqCst);
    let thread_db = db.clone();
    let stopper = thread::spawn(move || {
        while !thread_db.host().started.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }
        thread_db.host().started.store(false, Ordering::SeqCst);
    });
    let rerun = long_evaluation(&db, port);
    stopper.join().unwrap();
    let calls = db.host().provider_calls.load(Ordering::SeqCst);
    let evaluations = db.host().evaluations.load(Ordering::SeqCst);
    println!("rerun: {rerun:?}, executions {evaluations}, provider calls {calls}");
    assert_eq!(evaluations, 2, "the canceled execution stored no result");
    assert_eq!(calls, 1);

    // 3. Eviction executes a query again: a direct external action repeats,
    //    a read through the log does not.
    let before = db.host().provider_calls.load(Ordering::SeqCst);
    site_value_direct(&db, home);
    site_value_direct(&db, port);
    db.trigger_lru_eviction();
    site_value_direct(&db, home);
    site_value_direct(&db, port);
    db.trigger_lru_eviction();
    site_value_direct(&db, home);
    let direct = db.host().provider_calls.load(Ordering::SeqCst) - before;

    let before = db.host().provider_calls.load(Ordering::SeqCst);
    site_value_logged(&db, home);
    site_value_logged(&db, port);
    db.trigger_lru_eviction();
    site_value_logged(&db, home);
    site_value_logged(&db, port);
    db.trigger_lru_eviction();
    site_value_logged(&db, home);
    let logged = db.host().provider_calls.load(Ordering::SeqCst) - before;
    println!(
        "five reads with eviction: provider calls direct {direct}, through the read log {logged}"
    );
    assert_eq!(direct, 4, "eviction repeats the external action");
    assert_eq!(logged, 1, "HOME only: PORT is already in the log");
    println!("ok");
}
