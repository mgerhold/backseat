//! Spike 5 of #501, at compile time: Salsa's values must be `Send + Sync`,
//! because a write cancels and waits for handles on other threads. Backseat's
//! database shares its results through `Rc` (decision 0028 §3: it is
//! `!Send`), which a tracked function cannot return:
//!
//! ```compile_fail,E0277
//! use std::rc::Rc;
//!
//! #[salsa::input]
//! struct Site {
//!     #[returns(clone)]
//!     variable: String,
//! }
//!
//! #[salsa::tracked(returns(clone))]
//! fn site_value(db: &dyn salsa::Database, site: Site) -> Rc<str> {
//!     Rc::from(site.variable(db).as_str())
//! }
//! ```
//!
//! The same function returning `Arc<str>` compiles:
//!
//! ```
//! use std::sync::Arc;
//!
//! #[salsa::input]
//! struct Site {
//!     #[returns(clone)]
//!     variable: String,
//! }
//!
//! #[salsa::tracked(returns(clone))]
//! fn site_value(db: &dyn salsa::Database, site: Site) -> Arc<str> {
//!     Arc::from(site.variable(db).as_str())
//! }
//! ```
