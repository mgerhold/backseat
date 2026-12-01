//! Semantic analysis of Backseat programs: the revision-aware semantic
//! database, its queries and name resolution.
//!
//! This crate implements the Milestone 1 skeleton of Decision 4
//! (architecture document §6) for a single source file. Type checking
//! (#73) and BIR construction (#75) build on the same database as further
//! queries.
//!
//! # Database
//!
//! A [`Database`] owns its **input**, the [`Ast`](backseat_ast::Ast) of one
//! file (produced by [`backseat_ast::lower`]), together with a
//! [`Revision`]. Semantic information is never stored in the AST
//! (architecture document §3.2); the database derives it from the input and
//! keeps it separately, keyed by node IDs.
//!
//! - **Input changes:** [`Database::set_ast`] replaces the input, increments
//!   the revision and discards *all* derived results. This is the
//!   conservative invalidation that the first implementation may use
//!   (architecture document §6, §9): there is no dependency tracking yet,
//!   and no result survives an input change.
//! - **Memoization:** within a revision, the scope of the file (its
//!   declared functions) and the diagnostics are computed on first use and
//!   memoized; the other queries are cheap lookups on top of the scope and
//!   are recomputed on each call. Queries take `&self`; only input changes
//!   need `&mut self`. How results are stored is private to the database, so
//!   it can change (finer invalidation, Salsa, architecture document §9)
//!   without changing the query interface.
//! - **Queries vs. actions:** all queries are pure functions of the input.
//!   Replacing the input is the only state-changing operation; there are no
//!   compile-time actions in Milestone 1.
//!
//! # Queries
//!
//! - [`Database::declared_functions`]: the functions the file declares.
//! - [`Database::lookup`]: what a name denotes in the file's single
//!   namespace.
//! - [`Database::resolve_name`]: the value a name expression refers to.
//! - [`Database::resolve_type`]: the [`Type`] a type expression denotes.
//! - [`Database::function_signature`]: a function's [`FunctionSignature`].
//! - [`Database::diagnostics`]: all semantic diagnostics of the file.
//!
//! # Name resolution
//!
//! Milestone 1 has a single namespace (decision 0005-milestone-1-grammar,
//! §5). A name is looked up first among the functions of the file, then in
//! the built-in scope. The functions are collected before any name is
//! resolved, so a call may precede the callee's definition. There is no
//! overloading: the first declaration of a name declares it, later ones are
//! duplicates, and a name always resolves to the first declaration (whose
//! duplicates' return types and bodies are still resolved). A
//! function without a name (from erroneous source) declares nothing, but
//! its return type and body are still resolved.
//!
//! # Built-in scope
//!
//! The type `I32` comes from a **provisional built-in scope**, a bootstrap
//! mechanism (architecture document §13) isolated in a private module: it
//! contains only `I32` and will be replaced by the `core` library and the
//! prelude. Since the file's functions are looked up first, a function
//! named `I32` shadows the built-in type, and `~> I32` then reports that
//! `I32` is not a type.
//!
//! # Types
//!
//! [`Type`] is the semantic type representation: [`Type::I32`] and the
//! error type [`Type::Error`], which stands for anything whose type could
//! not be determined because of an already reported error and suppresses
//! follow-up diagnostics.
//!
//! # Diagnostics
//!
//! [`Database::diagnostics`] returns every semantic diagnostic of the file,
//! memoized per revision, in AST order (functions in source order; per
//! function its name, return type and body, callees before arguments),
//! which for a lowered file is source order. Name resolution reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0004` | Duplicate function | ``function `f` is defined more than once`` | the duplicate's name | the first definition's name |
//! | `E0005` | Unresolved name in an expression | ``cannot find `f` in this file`` | the name | |
//! | `E0006` | Unknown type name | ``unknown type `i32` `` | the type name | |
//! | `E0007` | Type name that denotes a function | `` `f` is not a type`` | the type name | the function's name |
//! | `E0008` | Name in an expression that denotes a type | `` `I32` is a type, not a value`` | the name | |
//!
//! The codes continue the entry-point codes `E0001`–`E0003` of decision
//! 0006-entry-point-and-linking and follow its format; development guide
//! §6 lists all assigned codes.
//!
//! Each problem is reported once, where it occurs: every use of an
//! unresolved name or of a type as a value is one diagnostic, and nothing
//! else is reported because of it ([`Database::resolve_name`] returns no
//! value for it, so type checking gives it the error type). Error nodes of the AST and missing function names have been
//! reported by the lexer or parser and produce no semantic diagnostic.
//! Syntax diagnostics are not included; tools report them together with
//! these.
//!
//! # Example
//!
//! ```
//! use backseat_ast::lower;
//! use backseat_base::SourceMap;
//! use backseat_sema::{Database, Definition, Type};
//!
//! let text = "function main() ~> I32 { answer() }\nfunction answer() ~> I32 { missing }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let parse = backseat_syntax::parse(file, text)?;
//! let db = Database::new(lower(&parse)?);
//!
//! let [main, answer] = db.declared_functions() else { unreachable!() };
//! assert_eq!(db.lookup("answer"), Some(Definition::Function(*answer)));
//! assert_eq!(db.lookup("I32"), Some(Definition::BuiltinType(Type::I32)));
//! assert_eq!(db.function_signature(*main).unwrap().return_type(), &Type::I32);
//!
//! let [diagnostic] = db.diagnostics() else { unreachable!() };
//! assert_eq!(diagnostic.message(), "cannot find `missing` in this file");
//! assert_eq!(diagnostic.code().map(|code| code.as_str()), Some("E0005"));
//! assert_eq!(sources.resolve(diagnostic.primary_label().unwrap().span())?, "missing");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod builtins;
mod database;
mod resolve;
mod scope;
mod ty;

pub use database::{Database, Definition, FunctionSignature, Revision};
pub use ty::Type;
