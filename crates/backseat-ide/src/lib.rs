//! Editor-independent IDE services of the Backseat toolchain.
//!
//! This crate owns the documents that an editor has open and the analysis
//! of them. It knows nothing about a particular editor protocol: the
//! language server (`backseat-lsp`) adapts these services to the Language
//! Server Protocol and converts identifiers and positions at its boundary
//! (decision record 0007, `docs/decisions/0007-lsp-library.md`). The crate
//! depends only on `backseat-base`, `backseat-diagnostics`,
//! `backseat-syntax` and `backseat-fmt`, and builds without LLVM and
//! without the interpreter.
//!
//! It offers four services for an open document. The first three behave as
//! in Milestone 1; the syntax diagnostics now include those of the
//! compile-time syntax of Milestones 2 and 3a, of the parameters, extern
//! declarations and unsafe blocks of Milestone 3a.1 (decision 0017) and of
//! the classes, paths and splices of Milestone 3b (decision 0020) and of the
//! imports, `export` and project files of Milestone 3c.1 (decision 0025),
//! and the document symbols list functions, extern declarations and classes
//! with their fields and static functions as children, not compile-time
//! blocks and not imports. Formatting was added in Milestone 3a.2 (decision
//! 0018, §4):
//!
//! - the **document store** ([`DocumentStore`]): open a document with an
//!   identifier, a text and a version, replace its full text with a newer
//!   version, and close it;
//! - **syntax diagnostics** ([`Document::diagnostics`]): the lexical,
//!   structural and expression diagnostics of [`backseat_syntax::parse`], as
//!   structured [`Diagnostic`](backseat_diagnostics::Diagnostic)s;
//! - **document symbols** ([`Document::symbols`]): the functions, extern
//!   declarations and classes of the document with their names, full ranges
//!   and name ranges, and the members of each class as its children;
//! - **formatting** ([`Document::format`]): the whole text as `backseat fmt`
//!   formats it, or [`Formatting::Unchanged`] if it is already formatted.
//!
//! # Documents
//!
//! - **Identifiers** ([`DocumentId`]) are opaque strings chosen by the
//!   caller, e.g. the URI of an editor buffer. The store only compares them;
//!   it neither parses nor normalizes them, so the language server maps
//!   protocol URIs to identifiers (and back) by using the URI string itself.
//!   The identifier is also the display name of the document's source file.
//! - **Versions** ([`DocumentVersion`]) are `i32` values chosen by the
//!   caller, as in LSP. Every change must carry a strictly greater version
//!   than the current one; a change with an equal or smaller version is
//!   rejected with [`DocumentError::VersionNotIncreasing`] and leaves the
//!   document unchanged.
//! - **Synchronization** is full: a change replaces the whole text. There
//!   are no incremental edits, because there is no incremental reparsing
//!   (decision record 0007, §3).
//! - **Kinds** ([`DocumentKind`]): a document is a source file (a module or
//!   a single file) or a project file, `project.bs` (decision 0025, §1 and
//!   §19). The caller chooses the kind when it opens the document
//!   ([`DocumentStore::open_as`]; [`DocumentStore::open`] opens a source
//!   file), and every change keeps it. A project file is parsed with
//!   [`backseat_syntax::parse_project_file`], so its syntax diagnostics are
//!   those of `backseat check`, it has no document symbols, and it is
//!   formatted with [`backseat_fmt::format_project_file`]. Which documents
//!   are project files is the caller's decision: the language server
//!   decides it by the document's path.
//! - **Errors** are returned, never panics: opening a document that is
//!   already open ([`DocumentError::AlreadyOpen`]), changing, closing or
//!   querying a document that is not open ([`DocumentError::NotOpen`]), a
//!   non-increasing version, and a text longer than `u32::MAX` bytes, the
//!   maximum size of a source file. A failed operation leaves the store
//!   unchanged.
//!
//! # Source maps
//!
//! Every [`Document`] owns its own [`SourceMap`](backseat_base::SourceMap)
//! with exactly one file, the current text, and a change replaces the
//! document together with its source map. A source map never removes
//! files, so one map shared by all documents would grow with every change;
//! a map per document version is dropped with that version, so memory stays
//! proportional to the open texts. The spans of the diagnostics and symbols
//! of a document refer to [`Document::file`] in [`Document::source_map`],
//! which also converts them to line/column positions
//! ([`SourceMap::line_col_range`](backseat_base::SourceMap::line_col_range)).
//! File IDs are therefore only meaningful together with the document (and
//! the version) they come from. Cross-file analysis, which needs one source
//! map for several files, is not part of Milestone 1.
//!
//! # Analysis
//!
//! Syntax analysis is **eager**: opening or changing a document parses the
//! new text on the caller's thread, and queries only read the result
//! (document symbols are collected from the stored CST on request). Parsing
//! one file is fast and cannot be canceled, which matches decision record
//! 0007: Milestone 1 handles every message on the language server's main
//! loop. A [`Document`] is an immutable snapshot of one version, and it is
//! `Send + Sync`, so later semantic analysis can run on a cloned snapshot on
//! a worker thread with a cancellation flag owned by this crate; that API is
//! decided with the first semantic feature.
//!
//! # Document symbols
//!
//! Every function, extern declaration and class of the CST with a name
//! becomes a [`DocumentSymbol`], in source order, so the declarations are
//! interleaved as in the file. Functions and extern declarations have the
//! kind [`SymbolKind::Function`] (decision 0017, §10) and no children:
//! parameters are not symbols. Symbols are **nested** (decision 0020, §14):
//!
//! - A class has the kind [`SymbolKind::Class`]. Its **children**
//!   ([`DocumentSymbol::children`]) are its fields (kind
//!   [`SymbolKind::Field`]) and its static functions (kind
//!   [`SymbolKind::Function`]), in member order. Fields and static
//!   functions have no children themselves.
//! - **Not symbols** are compile-time blocks (at the top level and in a
//!   class), anonymous classes and their members (in a type position or a
//!   body), and the members that a compile-time block injects: symbols come
//!   from the CST, which has no injected members. The kind *Method* is left
//!   for methods with receivers, which do not exist yet.
//! - **Unsupported members** with a name, a nested class and an extern
//!   declaration in a class (both "not supported yet", `E0023`), are not
//!   symbols (owner preference on #340); a class's children are exactly its
//!   fields and static functions. Whether nested classes become symbols is
//!   decided with them (#343).
//! - **Imports and `export`** (decision 0025, §19): imports are not
//!   symbols, and neither is the `project` declaration of a project file.
//! - **Initializations** (decision 0026, §15): `init { … }` is not a
//!   symbol, and neither are the registrations in it; the declarations
//!   after it are symbols as usual.
//!   An exported declaration is a symbol like any other, without a marker;
//!   its full span starts at `export`.
//!
//! The spans of a symbol refer to the document's file:
//!
//! - The **full span** ([`DocumentSymbol::full_span`]) is the range of the
//!   `Function` or `ExternDecl` node. By the CST trivia attachment rule
//!   (architecture §3.1), such a node starts with its first keyword and
//!   ends with its last token, so the full span **excludes comments above
//!   the declaration** and the whitespace around it. A function's range
//!   runs from `function` (or from `export` or a rejected `unsafe` before
//!   it) to the `}` of its body; if the body is not closed, the function
//!   extends to the end of the file. An extern declaration's range runs
//!   from `export` or `unsafe` (or from `extern` if `unsafe` is missing) to
//!   the `;`, or to its last token if the `;` is missing. A class's range
//!   runs from `class` (or from `export` before it) to the `}` that closes
//!   its body; an unclosed class ends with its last token before the
//!   next `class` keyword at its member level, or at the end of the file
//!   (decision 0020, §2). A field's range runs from its name (or an access
//!   keyword before it) to its `;`, a static function's like a function's.
//!   The children's ranges lie within their class's range.
//! - The **name span** ([`DocumentSymbol::name_span`]) is the range of the
//!   name token; it lies within the full span. An editor selects it when the
//!   symbol is chosen.
//!
//! A declaration without a name (e.g. `function () ~> I32 { 0 }`,
//! `unsafe extern function (c: I32) ~> I32;` or `class { x: I32; }`) has no
//! symbol, and the members of a class without a name have none either: an
//! editor needs a non-empty name, and a placeholder would show a name that
//! is not in the source. The syntax diagnostics report the missing name. An
//! erroneous declaration or member that has a name, such as an extern
//! declaration without `unsafe`, a field after an access keyword
//! (`public x: I32;`) or a field without its `;`, is a symbol like a
//! correct one.
//!
//! # Formatting
//!
//! [`Document::format`] formats the current text of a document with
//! [`backseat_fmt::format`] (a project file with
//! [`backseat_fmt::format_project_file`]), so the result is exactly the
//! output of `backseat fmt` for the same text (decision 0008, amended by
//! decision 0025, §18: imports are sorted). There is one style and
//! nothing to configure. A document with syntax errors is formatted as well:
//! the parts with errors are kept verbatim (decision 0008, §7). The result
//! is either the whole new text ([`Formatting::Changed`]) or
//! [`Formatting::Unchanged`] if formatting would not change the text; the
//! formatter works on whole files, so there is no partial result and no
//! range formatting. Formatting does not change the document: the editor
//! applies the new text and sends it back as a change. A text too large for
//! the formatter is an error ([`DocumentError::Format`]); the store rejects
//! such texts when they are opened or changed, so this does not happen for
//! a document of the store.
//!
//! # Example
//!
//! ```
//! use backseat_ide::{DocumentId, DocumentStore, DocumentVersion, Formatting};
//!
//! let mut store = DocumentStore::new();
//! let id = DocumentId::new("file:///answer.bs");
//!
//! let document = store.open(id.clone(), "function answer() ~> I32 { 42 ", DocumentVersion::new(1))?;
//! let messages: Vec<_> = document.diagnostics().iter().map(|d| d.message()).collect();
//! assert_eq!(messages, ["unclosed `{`"]);
//!
//! let document = store.change(&id, "function answer() ~> I32 { 42 }", DocumentVersion::new(2))?;
//! assert!(document.diagnostics().is_empty());
//!
//! let symbols = document.symbols();
//! assert_eq!(symbols.len(), 1);
//! assert_eq!(symbols[0].name(), "answer");
//! assert_eq!(document.source_map().resolve(symbols[0].name_span())?, "answer");
//!
//! let document = store.change(&id, "function answer()~>I32{42}", DocumentVersion::new(3))?;
//! assert_eq!(
//!     document.format()?,
//!     Formatting::Changed("function answer() ~> I32 {\n    42\n}\n".to_owned()),
//! );
//!
//! store.close(&id)?;
//! assert!(store.document(&id).is_err());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod document;
mod format;
mod project;
mod publish;
mod symbols;
#[cfg(any(test, feature = "test-hooks"))]
pub mod testing;
mod worker;
mod workspace;

pub use document::{
    Document, DocumentError, DocumentId, DocumentKind, DocumentStore, DocumentVersion,
};
pub use format::Formatting;
pub use project::{Membership, ProjectId, ProjectInfo};
pub use publish::{FileDiagnostic, FileName, Publication, Related};
pub use symbols::{DocumentSymbol, SymbolKind};
pub use worker::{Answer, Event, Query, RequestToken, WORKER_THREAD_NAME};
pub use workspace::{Output, Requested, Workspace};
