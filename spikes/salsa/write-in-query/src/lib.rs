//! Spike 1 of #501 (decision 0037): a write inside a query.
//!
//! A compile-time block injects code while it runs, and its own run reads the
//! injection (the transactional view of decision 0014 §5). In Salsa, the
//! program is an input, and a running query would have to write it.
//!
//! Salsa's setters take `&mut` of the database, while a query only gets a
//! shared `&dyn Db`, so the direct write does not compile:
//!
//! ```compile_fail,E0308
//! use salsa::Setter;
//! use write_in_query::Program;
//!
//! #[salsa::tracked]
//! fn run_block(db: &dyn salsa::Database, program: Program) -> usize {
//!     // inject(`{ function answer() ~> I32 { 42 } }`)
//!     program.set_names(db).to(vec!["answer".to_string()]);
//!     program.names(db).len()
//! }
//! ```
//!
//! `src/main.rs` tries the only other way: the host writes from outside while
//! the block's query is running on a clone of the database.

use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};

/// The program store: the names declared at the module's root.
#[salsa::input]
pub struct Program {
    /// The declared names.
    #[returns(clone)]
    pub names: Vec<String>,
}

/// State outside Salsa's storage, shared by every handle of the database.
#[derive(Default, Clone)]
pub struct Host {
    /// External actions performed by block runs (like `read_env`).
    pub actions: Arc<Mutex<Vec<String>>>,
    /// Set when a run asks the host to inject `answer`.
    pub inject_requested: Arc<AtomicBool>,
    /// How often the block's query executed.
    pub runs: Arc<AtomicUsize>,
}

/// The database trait of the spike.
#[salsa::db]
pub trait Db: salsa::Database {
    /// The state outside Salsa.
    fn host(&self) -> &Host;
}

/// The database of the spike.
#[salsa::db]
#[derive(Default, Clone)]
pub struct Database {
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
