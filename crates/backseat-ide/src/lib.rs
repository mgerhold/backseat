//! Editor-independent IDE services of the Backseat toolchain.
//!
//! This crate owns the documents that an editor has open and the analysis
//! of them. It knows nothing about a particular editor protocol: the
//! language server (`backseat-lsp`) adapts these services to the Language
//! Server Protocol and converts identifiers and positions at its boundary
//! (decision record 0007, `docs/decisions/0007-lsp-library.md`). The crate
//! depends on `backseat-base`, `backseat-diagnostics`, `backseat-syntax`,
//! `backseat-fmt`, `backseat-ast`, `backseat-project` and `backseat-sema`
//! (decision 0028, §2), and builds without LLVM. It does not depend on the
//! interpreter directly; `backseat-sema` evaluates compile-time code with
//! it. This supersedes the statement of decision 0015, §9, that the
//! language server does not depend on sema; the server still grants
//! nothing (decision 0028, §7 and §13).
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
//! 0018, §4). Since Milestone 4, the services parse each document with its
//! operator set (see [Operator sets](#operator-sets)), and the symbols list
//! operator declarations and precedence groups (decision 0032, §18):
//!
//! - the **document store** ([`DocumentStore`]): open a document with an
//!   identifier, a text and a version, replace its full text with a newer
//!   version, and close it;
//! - **syntax diagnostics** ([`Document::diagnostics`]): the lexical,
//!   structural and expression diagnostics of
//!   [`backseat_syntax::parse_with_environment`] with the document's
//!   [operator set](Document::operators), as structured
//!   [`Diagnostic`](backseat_diagnostics::Diagnostic)s;
//! - **document symbols** ([`Document::symbols`]): the functions, extern
//!   declarations, classes, operator declarations and precedence groups of
//!   the document with their names, full ranges and name ranges, and the
//!   members of each class as its children;
//! - **formatting** ([`Document::format`]): the whole text as `backseat fmt`
//!   formats it with the document's operator set, or
//!   [`Formatting::Unchanged`] if it is already formatted.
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
//! # Operator sets
//!
//! The syntax services parse the bodies of a source file with an operator
//! set (decision 0033-core-library-and-prelude, §11, "The language server",
//! amending decision 0028, §3), built from stage-1 parses without executing
//! code ([`Document::operators`]):
//!
//! - **Single files**: a document that the [`DocumentStore`] opens on its
//!   own, a document outside every project, one without a path and one
//!   inside a project directory but outside `src/` has its own set: the
//!   prelude, its own operators and its imports from `core`
//!   ([`backseat_fmt::single_file_operator_set`]). An operator import from
//!   another module makes its symbol known but unresolved, so a body that
//!   uses it stops silently and is formatted as written.
//! - **Projects**: the [`Workspace`] keeps, on the main loop, the stage-1
//!   parse (`backseat_syntax::parse_structure`) of every module of each
//!   analyzed project directory and the operator sets that the builder of
//!   `backseat-library` makes from them. The modules are read from the open
//!   documents first, then from disk (decision 0028, §2), so an unsaved
//!   module counts. A change of an open document replaces its module's parse;
//!   opening or closing a document of the project and a watched change below
//!   its directory find and read the modules again (decision 0028, §5).
//!   After each refresh, every open document of the project whose set
//!   changed is parsed again with it. A document that is no module of the
//!   project (a `project.bs`, a file with an invalid module name) keeps its
//!   own set.
//!
//! The builder's diagnostics are not syntax diagnostics: the worker's
//! analysis loads the project as the CLI does and publishes them with the
//! semantic diagnostics. A change of another module's operators is shown in
//! a document's diagnostics when the next analysis publishes them.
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
//! `Send + Sync`. Semantic analysis runs on worker threads of the
//! [`Workspace`] (below).
//!
//! # Semantic workspace
//!
//! The [`Workspace`] (decision 0028, §1–§7) keeps the open documents, finds
//! the project of each document and analyzes every project on a worker
//! thread of its own. Its operations return [`Output`]s: publications of
//! diagnostics, answers to requests and log messages. The results of the
//! workers arrive as [`Event`]s on the receiver of [`Workspace::events`],
//! which the caller passes back to [`Workspace::handle`].
//!
//! - **The project rule** ([`Membership`], §1): a document belongs to the
//!   project of the nearest ancestor directory with a `project.bs` on disk
//!   whose `src/` contains it; memberships are found again whenever watched
//!   files change. A document inside a project
//!   directory but outside `src/` gets syntax diagnostics only. A document
//!   outside every project is analyzed as a single file of its own, also a
//!   document without a path (e.g. `untitled:`). A document named
//!   `project.bs` is always the project file of its directory, also inside
//!   the `src/` of another project, where the outer project still reads it
//!   as a module (owner on #409); only the inner project's diagnostics are
//!   published on it.
//! - **Snapshots and cancellation** (§3, §4): every open, change, close or
//!   watched file change that touches a project sets the cancellation flag
//!   of its running analysis and sends the worker a new snapshot: the
//!   project directory and the texts of its open documents, which take the
//!   place of the files on disk ([`backseat_project::Overlay`]). The worker
//!   analyzes only the newest snapshot it has received. Syntax diagnostics
//!   are published at once on the caller's thread.
//! - **Publishing** (§5, §6): a completed analysis publishes the full set
//!   of diagnostics of every file of the project, an empty list included,
//!   with the version of the snapshot for open documents. Related
//!   locations stay in their own files, and diagnostics without a location
//!   (a missing `main`, a project load error) go on `project.bs` at the
//!   start. File names in messages are relative to the project directory
//!   (owner on #409).
//! - **Policy** (§12): the CLI's budgets, no grants and an empty
//!   environment; a denied read (`E0045`, a compile-time read without the
//!   capability) carries the note "the language server grants no
//!   capabilities" ([`backseat_sema::Frontend::LanguageServer`]).
//! - **Requests** ([`Workspace::request`], [`Query`]): a semantic request
//!   about an open document goes to the worker of the document's project and
//!   is answered after its current analysis, from the database that the
//!   analysis keeps; a request whose analysis was canceled or whose worker
//!   stopped is answered with no answer.
//! - **Hover** ([`Query::Hover`], [`Hover`], §8): at a byte offset of the
//!   document, for the name of a declaration, a name that resolves to one
//!   (in a body, a type position, a path or an import, through the import
//!   to the exporting module), a module segment or a built-in name; the
//!   path of a class attribute that names a handler is hovered as a callee
//!   (decision 0036-attributes, §17), and an `intrinsic::` path has no
//!   hover. The
//!   answer is Markdown ([`Hover::markdown`]): the signature as written in a
//!   fenced `backseat` code block; one provenance line with the kind in words
//!   where the signature does not show it (``field of `shapes::Point` ``,
//!   ``static function of `shapes::Point` ``, ``parameter of `derive::add_tag` ``,
//!   ``compile-time binding in `main` ``, `type`), then ``in module `shapes` ``
//!   and a link to the declaration (the link alone in a single file), or
//!   ``injected by `shapes::Point::hook@7:5` (`derive::add_fields`) at `` (or by an
//!   attribute run, ``injected by `shapes::Point::attribute@1:3` (`derive::add_fields`) at ``) and a
//!   link to the `inject` call, or a link to a module's file; a built-in name
//!   has ``in module `core` `` and a link to its declaration, in a single file
//!   too; a link is labeled `src/derive.bs:6:5` and targets the URI that the
//!   caller gives for the file with the fragment `#L6,5`; then the `///`
//!   documentation comments of the declaration (decision
//!   0033-core-library-and-prelude, §13); on a class, the list of
//!   its members with their signatures and origins (``written``,
//!   ``injected by `…` ``). A binding whose value is known per call, such
//!   as `comptime let M = T::Make();` in a compile-time-only function, shows
//!   the type `known per call` (decision 0029-parameter-dependent-paths,
//!   §13). Keywords, literals, punctuation, unresolved names, the name after
//!   the `::` of a dependent path (`Make` in `T::Make()`, whose function is
//!   only known per call) and every position inside a token-sequence
//!   literal have no hover, except the names of a marked path `#helper`,
//!   `#shapes::Point` (decision 0035-hygiene-bound-names, §9), each of
//!   which is hovered as the same name written outside the literal at that
//!   position, also when the path cannot be bound (`E0086`, a marker on
//!   something that cannot be bound); an unresolved one has no hover.
//! - **Go-to-definition** ([`Query::Definition`], [`Location`], §9): one
//!   location or none: the name of a written declaration, member, parameter
//!   or binding; for an injected one its name's tokens in the literal, the
//!   splice that produced the name, or else the `inject` call; the start of
//!   a module's file; for a built-in name its declaration in the read-only
//!   virtual document of `core`, [`CORE_DOCUMENT_URI`]. Modules without a
//!   file, the name after the `::` of a dependent path and positions inside
//!   literals have none, except the names of a marked path, which lead to
//!   what they name. The segments of a class attribute's handler path lead
//!   to the handler and to its modules.
//! - **Operators** (decision 0034-transformers-and-expansion, §12): the
//!   operator token of a use, the symbol of an operator import and the
//!   symbol of an operator declaration are hovered with the declaration as
//!   written, ``in module `digits` `` with its link and its `///`
//!   documentation (an import of a symbol with both fixities shows both),
//!   and lead to the declaration's symbol (into the virtual document of
//!   `core` for its operators). The last name of a declaration's
//!   transformer reference is hovered as the transformer and leads to it.
//!   An inactive operator and an operator token inside a literal have
//!   neither; the names in operands keep their answers through the
//!   expansion.
//! - **Quick fixes** ([`Query::QuickFixes`], [`QuickFix`], §10): the
//!   suggestions of the diagnostics of the last analysis whose primary
//!   label lies in the document and intersects a byte range, one
//!   [`QuickFix`] per distinct title and edits with the diagnostics that
//!   suggest it, and its edits per file ([`FileEdits`]) with the text and
//!   the document version that the analysis read (owner answers on #411).
//! - **Failures** (owner on #409): a panic in an analysis is caught per
//!   analysis and reported as a log message, internal compiler error
//!   `E0034`; nothing is published, and the next change starts a new
//!   analysis. Worker threads are named [`WORKER_THREAD_NAME`].
//! - [`Workspace::project_info`] names the project of a document, its
//!   directory and its executable (`backseat/project`, §7).
//!
//! The feature `test-hooks` adds pause and panic points to the workers for
//! tests of other crates; it is not part of the stable API. The points are
//! after loading, before the analysis and inside a compile-time evaluation
//! (`testing::PausePoint`); the last is sema's hook of its own feature
//! `test-hooks`, which this crate's feature and its own tests enable. No
//! normal build enables either feature.
//!
//! # Document symbols
//!
//! Every function, extern declaration, class, operator declaration and
//! precedence group of the CST with a name becomes a [`DocumentSymbol`], in
//! source order, so the declarations are interleaved as in the file. Functions and extern declarations have the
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
//! - **Attributes** (decision 0036, §17): attributes `[[…]]` are not
//!   symbols, and a declaration's or member's full span leaves them out.
//! - **Operators and groups** (decision 0032, §18): an operator declaration
//!   has the kind [`SymbolKind::Operator`] and the name of its fixity and
//!   symbol, `infix <>` or `prefix -`, whose name span is the symbol; a
//!   precedence group has the kind [`SymbolKind::Operator`], its name and the
//!   [detail](DocumentSymbol::detail) "precedence group", since LSP has no
//!   kind for groups. A `postfix` declaration (not supported yet, `E0023`)
//!   and one with an invalid symbol (`E0076`) declare nothing and are not
//!   symbols. The prelude directive and operator imports are not symbols
//!   (decision 0033, §15).
//! - **`core`** (decision 0033, §15): [`core_document`] is the read-only
//!   virtual document of `core`, whose symbols are `core`'s declarations.
//!
//! The spans of a symbol refer to the document's file:
//!
//! - The **full span** ([`DocumentSymbol::full_span`]) is the range of the
//!   `Function` or `ExternDecl` node without its attributes, which the
//!   node holds first. By the CST trivia attachment rule
//!   (architecture §3.1), such a node starts with its first keyword and
//!   ends with its last token, so the full span **excludes comments above
//!   the declaration** and the whitespace around it, and it starts after
//!   the attributes and the comments between them. A function's range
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
//! [`backseat_fmt::format`] and the document's operator set (a project file
//! with [`backseat_fmt::format_project_file`]), so the result is exactly
//! the output of `backseat fmt` for the same text in its project, or on its
//! own outside one (decision 0008, amended by decision 0025, §18: imports
//! are sorted; decision 0033, §15: the preamble). There is one style and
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
mod library;
mod navigate;
mod project;
mod publish;
mod quick_fix;
mod symbols;
mod syntax;
#[cfg(any(test, feature = "test-hooks"))]
pub mod testing;
mod worker;
mod workspace;

pub use document::{
    Document, DocumentError, DocumentId, DocumentKind, DocumentStore, DocumentVersion,
};
pub use format::Formatting;
pub use library::{CORE_DOCUMENT_URI, core_document, core_document_text, is_core_document};
pub use navigate::{Hover, Location};
pub use project::{Membership, ProjectId, ProjectInfo};
pub use publish::{FileDiagnostic, FileName, Publication, Related};
pub use quick_fix::{FileEdits, QuickFix, TextEdit};
pub use symbols::{DocumentSymbol, SymbolKind};
pub use worker::{Answer, Event, Query, RequestToken, WORKER_THREAD_NAME};
pub use workspace::{Output, Requested, Workspace};
