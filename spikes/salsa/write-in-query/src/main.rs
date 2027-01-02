//! Spike 1 of #501, at run time: the host injects while a block's query runs.
//!
//! The block performs an external action, asks the host to inject `answer`,
//! and waits to read it. The host can only write through `&mut Database`,
//! which cancels every other handle and waits until they are dropped: the
//! block's query unwinds with `Cancelled::PendingWrite`, and the next query
//! runs the block again from the start, repeating its external action.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use salsa::{Cancelled, Setter};
use write_in_query::{Database, Db, Program};

/// The block `comptime { read_env("PORT"); inject(answer); answer(); }`.
#[salsa::tracked(returns(copy))]
fn run_block(db: &dyn Db, program: Program) -> usize {
    let host = db.host();
    let run = host.runs.fetch_add(1, Ordering::SeqCst) + 1;
    host.actions
        .lock()
        .unwrap()
        .push(format!("run {run}: read_env(\"PORT\")"));
    if !program.names(db).contains(&"answer".to_string()) {
        // inject(answer): only the host can write, so ask it and wait for the
        // injection to become visible to this run.
        host.inject_requested.store(true, Ordering::SeqCst);
        for _ in 0..5_000 {
            // Every Salsa read checks for cancellation; this is the explicit form.
            db.unwind_if_revision_cancelled();
            if program.names(db).contains(&"answer".to_string()) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
    // answer(): the run reads the injected name.
    program.names(db).len()
}

fn main() {
    let mut db = Database::default();
    let program = Program::new(&db, vec!["main".to_string()]);

    // The block runs on a clone (a second handle) of the database.
    let handle = db.clone();
    let block = thread::spawn(move || {
        let db = handle;
        let outcome = Cancelled::catch(AssertUnwindSafe(|| run_block(&db, program)));
        outcome.map_err(|cancelled| format!("{cancelled:?}"))
    });

    while !db.host().inject_requested.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(1));
    }
    // The host performs the injection. This call blocks until the block's
    // handle is dropped, which happens only after its query unwound.
    program
        .set_names(&mut db)
        .to(vec!["main".to_string(), "answer".to_string()]);

    let first = block.join().unwrap();
    println!("first run of the block: {first:?}");
    assert_eq!(first, Err("PendingWrite".to_string()));

    // The next query runs the block again, from the start, in the new revision.
    let second = run_block(&db, program);
    println!("second run of the block: Ok({second})");
    assert_eq!(second, 2);

    let runs = db.host().runs.load(Ordering::SeqCst);
    let actions = db.host().actions.lock().unwrap().clone();
    println!("block executions: {runs}");
    println!("external actions: {actions:?}");
    assert_eq!(runs, 2);
    assert_eq!(
        actions.len(),
        2,
        "the action before the injection ran twice"
    );
    println!("ok: the write cancelled the running block, which never read its own injection");
}
