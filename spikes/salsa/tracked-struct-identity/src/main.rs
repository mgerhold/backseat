//! Spike 3 of #501 (decision 0037): a tracked struct created again with
//! different fields.
//!
//! Decision 0022 §7: when the owner of a creation runs again, its k-th creation
//! reuses the logged type only if the re-evaluated member types are equal;
//! otherwise it creates a new type, and the logged type keeps its members for
//! every frame that still holds it. A created type would be a Salsa tracked
//! struct, created by the query of its owner (a site or a block's run).
//!
//! ```text
//! comptime let Pair = class { first: T; second: T; };   // T changes between runs
//! ```

use std::sync::{Arc, Mutex};

use salsa::Setter;
use salsa::plumbing::AsId;

/// The site that creates the type: the member types it evaluates to.
#[salsa::input]
struct Site {
    /// The evaluated member types, in member order.
    #[returns(clone)]
    member_types: Vec<String>,
}

/// A created type whose members are tracked fields (`#[tracked]`): not part
/// of its identity.
#[salsa::tracked]
struct CreatedType<'db> {
    /// The member types.
    #[tracked]
    #[returns(clone)]
    members: Vec<String>,
}

/// A created type whose members are untracked fields, Salsa's default: part
/// of its identity.
#[salsa::tracked]
struct CreatedTypeById<'db> {
    /// The member types, hashed into the identity.
    #[returns(clone)]
    members: Vec<String>,
}

/// The database of the spike.
#[salsa::db]
#[derive(Clone)]
struct Database {
    /// Salsa's storage.
    storage: salsa::Storage<Self>,
    /// The `DidDiscard` events, as their debug output.
    discarded: Arc<Mutex<Vec<String>>>,
}

impl Default for Database {
    fn default() -> Self {
        let discarded = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&discarded);
        let callback = move |event: salsa::Event| {
            if let salsa::EventKind::DidDiscard { key } = event.kind {
                log.lock().unwrap().push(format!("{key:?}"));
            }
        };
        Self {
            storage: salsa::Storage::new(Some(Box::new(callback))),
            discarded,
        }
    }
}

#[salsa::db]
impl salsa::Database for Database {}

/// The site's evaluation: creates one type from its members.
#[salsa::tracked]
fn evaluate_site(db: &dyn salsa::Database, site: Site) -> CreatedType<'_> {
    CreatedType::new(db, site.member_types(db))
}

/// The same with the members in the identity.
#[salsa::tracked]
fn evaluate_site_by_id(db: &dyn salsa::Database, site: Site) -> CreatedTypeById<'_> {
    CreatedTypeById::new(db, site.member_types(db))
}

/// A block's run: creates a type, calls a memoized factory, creates another.
#[salsa::tracked(returns(clone))]
fn run_block(db: &dyn salsa::Database, site: Site) -> Vec<salsa::Id> {
    let first = CreatedType::new(db, vec!["I32".to_string()]).as_id();
    let memoized = memoize_box(db, site).as_id();
    let second = CreatedType::new(db, vec!["I32".to_string()]).as_id();
    vec![first, memoized, second]
}

/// `Memoize(Box)`: a nested unit that owns its own creations.
#[salsa::tracked]
fn memoize_box(db: &dyn salsa::Database, site: Site) -> CreatedType<'_> {
    CreatedType::new(db, site.member_types(db))
}

fn main() {
    let mut db = Database::default();
    let site = Site::new(&db, vec!["I32".to_string(), "I32".to_string()]);

    // 1. Members as tracked fields: the identity survives, the members change.
    let created = evaluate_site(&db, site);
    let id_1 = created.as_id();
    println!("run 1: {id_1:?} members {:?}", created.members(&db));
    site.set_member_types(&mut db)
        .to(vec!["Bool".to_string(), "Bool".to_string()]);
    let created = evaluate_site(&db, site);
    let id_2 = created.as_id();
    println!("run 2: {id_2:?} members {:?}", created.members(&db));
    assert_eq!(id_1, id_2, "same identity");
    assert_eq!(created.members(&db), ["Bool", "Bool"]);
    println!("-> same ID, members updated in place: no old type keeps (I32, I32)");

    // 2. Members in the identity (untracked fields): a new type.
    let created = evaluate_site_by_id(&db, site);
    let id_3 = created.as_id();
    site.set_member_types(&mut db)
        .to(vec!["I32".to_string(), "I32".to_string()]);
    let created = evaluate_site_by_id(&db, site);
    let id_4 = created.as_id();
    println!("members in the identity: run 1 {id_3:?}, run 2 {id_4:?}");
    assert_ne!(id_3, id_4, "different members give a new identity");
    let discarded = db.discarded.lock().unwrap().clone();
    println!("discarded: {discarded:?}");
    assert!(
        discarded
            .iter()
            .any(|key| key.starts_with("CreatedTypeById"))
    );
    println!("-> a new ID: the struct of run 1 is gone, nothing can read its (Bool, Bool) again");

    // 3. Occurrences: equal fields are told apart by creation order, and the
    //    creations of a nested query (a memo entry) do not shift them.
    let ids_1 = run_block(&db, site);
    site.set_member_types(&mut db).to(vec!["Bool".to_string()]);
    let ids_2 = run_block(&db, site);
    println!("block run 1: {ids_1:?}");
    println!("block run 2: {ids_2:?}");
    assert_ne!(ids_1[0], ids_1[2], "two equal creations are distinct");
    assert_eq!(ids_1[0], ids_2[0]);
    assert_eq!(ids_1[2], ids_2[2]);
    println!("-> the block's creations keep their IDs across the nested unit's changes");
    println!("ok");
}
