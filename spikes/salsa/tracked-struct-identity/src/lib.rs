//! Spike 3 of #501, at compile time: a created type cannot be held across a
//! write. Backseat's frames hold a type's handle across events (decision 0020
//! §6); a Salsa tracked struct borrows the database for `'db`, so holding it
//! across `&mut db` does not compile:
//!
//! ```compile_fail,E0502
//! use salsa::Setter;
//!
//! #[salsa::input]
//! struct Site {
//!     #[returns(clone)]
//!     member_types: Vec<String>,
//! }
//!
//! #[salsa::tracked]
//! struct CreatedType<'db> {
//!     #[tracked]
//!     #[returns(clone)]
//!     members: Vec<String>,
//! }
//!
//! #[salsa::tracked]
//! fn evaluate_site(db: &dyn salsa::Database, site: Site) -> CreatedType<'_> {
//!     CreatedType::new(db, site.member_types(db))
//! }
//!
//! let mut db = salsa::DatabaseImpl::default();
//! let site = Site::new(&db, vec!["I32".to_string()]);
//! let held = evaluate_site(&db, site);          // a frame holds the type
//! site.set_member_types(&mut db).to(vec![]);   // an event
//! let _ = held.members(&db);                   // the frame reads it again
//! ```
