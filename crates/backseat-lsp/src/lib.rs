//! Language Server Protocol adapter of the Backseat toolchain.
//!
//! The server adapts the editor-independent IDE services of `backseat-ide`
//! to the Language Server Protocol: it reads protocol messages, converts
//! their parameters, calls the document store and converts the results. It
//! owns no language model (development guide §2.2) and builds without LLVM.
//! The transport is [`lsp_server`], the protocol types come from
//! [`gen_lsp_types`] (decision record 0007,
//! `docs/decisions/0007-lsp-library.md`). The `backseat lsp` command runs
//! [`run_stdio`].
//!
//! # Lifecycle
//!
//! The server writes its own main loop and handles every message on it, in
//! the order of arrival:
//!
//! - **`initialize`** negotiates the position encoding and announces the
//!   capabilities: the negotiated `positionEncoding`, full document
//!   synchronization (`openClose: true`, `change: Full`), document symbols
//!   and document formatting. Before it, requests are answered with `ServerNotInitialized`
//!   and notifications other than `exit` are dropped; a second
//!   `initialize` is answered with `InvalidRequest`.
//! - **`initialized`** is accepted and needs no action.
//! - **`shutdown`** is answered with `null`; afterwards, requests are
//!   answered with `InvalidRequest` and notifications other than `exit` are
//!   dropped.
//! - **`exit`** ends the main loop with [`ExitStatus::Success`] after
//!   `shutdown` and with [`ExitStatus::Failure`] otherwise, as the protocol
//!   specifies.
//! - **Unknown requests** are answered with `MethodNotFound`; unknown
//!   notifications, `$/cancelRequest` included, are ignored (every request
//!   is answered before the next message is read).
//!
//! If the client closes the connection without `exit`, the server stops
//! with [`ServerError::Disconnected`].
//!
//! # Documents and diagnostics
//!
//! Documents are identified by their URI string, unchanged
//! ([`DocumentId`](backseat_ide::DocumentId)), and their LSP versions are
//! the document versions.
//!
//! - `textDocument/didOpen` opens the document, analyzes it and publishes
//!   its syntax diagnostics with the document version.
//! - `textDocument/didChange` replaces the text with the last content
//!   change, which carries the full text, and publishes the new
//!   diagnostics. A change with a range (incremental synchronization) is
//!   ignored.
//! - `textDocument/didClose` closes the document and publishes an empty
//!   list, which clears its diagnostics in the editor.
//!
//! **Project files** (decision 0025, §19): a document whose URI is a
//! `file:` URI of a file named `project.bs` is opened as a project file
//! ([`DocumentKind::ProjectFile`](backseat_ide::DocumentKind)): it is parsed
//! with the project-file entry, so its syntax diagnostics are those of
//! `backseat check`, it has no document symbols, and it is formatted with
//! the project-file entry of the formatter. A `project.bs` below the `src/`
//! directory of a project (a directory `src` among its ancestors whose
//! parent holds a `project.bs` on disk) is the module `project` of that
//! project instead (record 0028, Q3), and is opened as a source file like
//! every other document, including those of other schemes such as
//! `untitled:`. The kind is decided when the document is opened. How the
//! server finds the project of a document and semantic diagnostics across
//! files are record 0028's (Milestone 3c.3).
//!
//! A notification that the document store rejects (opening a document that
//! is already open, changing or closing one that is not open, a change
//! whose version is not greater than the current one), or whose parameters
//! are invalid, changes nothing; the server reports it to the client with a
//! `window/logMessage` of type error. Nothing is written to stdout except
//! protocol messages, and nothing to stderr.
//!
//! Each diagnostic is converted as follows:
//!
//! - the **range** is the range of the primary label (the start of the
//!   document if there is none);
//! - the **message** is the main message followed by one line each for the
//!   primary label's message, every help text (`help: …`) and every note
//!   (`note: …`), because help texts and notes have no location;
//! - each **secondary label** becomes a `relatedInformation` entry in the
//!   same document;
//! - the **severity** maps error, warning and note to error, warning and
//!   information; the **code** is passed on as a string; the **source** is
//!   `backseat`.
//!
//! # Document symbols
//!
//! `textDocument/documentSymbol` answers with the symbols of the open
//! document as hierarchical `DocumentSymbol`s, in source order: functions
//! and extern declarations of kind `Function` (decision 0017, §10) and
//! classes of kind `Class` (decision 0020, §14), whose `children` are their
//! fields (kind `Field`) and static functions (kind `Function`) in member
//! order. A symbol without children (a function, a field, or a class
//! without fields and static functions) has no `children` property.
//! Imports and the `project` declaration are not symbols; an exported
//! declaration is a symbol without a marker, whose range starts at
//! `export`.
//! Compile-time blocks, anonymous classes and injected members are not
//! symbols; see `backseat-ide`. The full span of a declaration becomes its
//! `range` (for an extern declaration from `unsafe` to `;`, for a class
//! from `class` to its `}`) and its name span the `selectionRange`, both in
//! the negotiated position encoding. Like the full span, the range excludes
//! comments above the declaration. A request for a document that is not
//! open is answered with an empty list (owner decision in the review of #112): the result
//! type also allows `null`, but an empty list states unambiguously that
//! there are no symbols, and every client handles it like a document
//! without functions.
//!
//! # Formatting
//!
//! `textDocument/formatting` (decision 0018, §4) formats the open document
//! with the formatting service of `backseat-ide`, which gives exactly the
//! result of `backseat fmt` for the same text (decision 0008, with the
//! sorted imports of decision 0025, §18), also for a
//! document with syntax errors, whose erroneous parts stay verbatim. The
//! answer is one `TextEdit` that replaces the whole document, from the
//! start to the end of its current text (with the end position in the
//! negotiated encoding), by the formatted text, or an empty list if the
//! document is already formatted. The request's `FormattingOptions` (tab
//! size, spaces and the rest) are ignored: there is one style, as for
//! `backseat fmt`. Formatting does not change the stored document; the
//! editor applies the edit and sends the new text as a change. A request
//! for a document that is not open is answered with an empty list, like
//! document symbols (owner decision on #289). A document the formatter
//! cannot format (`TextTooLargeError`) is answered with a `RequestFailed`
//! error whose message names the reason; the store already rejects such
//! texts, so this does not happen in practice. Range and on-type
//! formatting are not offered.
//!
//! # Positions
//!
//! During `initialize`, the server chooses the position encoding from the
//! client's `capabilities.general.positionEncodings`: UTF-8 if offered,
//! else UTF-32 if offered, else UTF-16, regardless of the order of the
//! client's list. The encoding is stored per connection and used for every
//! position, those of formatting edits included. Positions are computed from the byte offsets of
//! `backseat-base` in this crate; the IDE services never see LSP positions.
//! Lines end at `\n`, `\r\n` and, as in LSP, at a lone `\r`, which
//! `backseat-base` does not count as a line break. A lone `\r` is a lexical
//! error in Backseat, but counting it keeps the positions of all
//! diagnostics correct in the editor.
//!
//! # Example
//!
//! A client and the server connected in memory:
//!
//! ```
//! use backseat_lsp::{ExitStatus, run};
//! use lsp_server::{Connection, Message, Notification, Request, RequestId};
//! use serde_json::json;
//!
//! let (server, client) = Connection::memory();
//! let server = std::thread::spawn(move || run(&server));
//!
//! let initialize = Request::new(RequestId::from(1), "initialize".to_owned(), json!({ "capabilities": {} }));
//! client.sender.send(initialize.into())?;
//! let Message::Response(response) = client.receiver.recv()? else {
//!     return Err("expected a response".into());
//! };
//! let result = response.response_result.map_err(|error| error.message)?;
//! assert_eq!(result["capabilities"]["positionEncoding"], "utf-16");
//!
//! let shutdown = Request::new(RequestId::from(2), "shutdown".to_owned(), json!(null));
//! client.sender.send(shutdown.into())?;
//! client.receiver.recv()?;
//! client.sender.send(Notification::new("exit".to_owned(), json!(null)).into())?;
//! assert_eq!(server.join().unwrap()?, ExitStatus::Success);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod convert;
mod position;
mod server;
#[cfg(test)]
mod tests;
mod uri;

use lsp_server::Connection;

/// How the server ended, which determines the exit status of the process.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ExitStatus {
    /// The client sent `shutdown` and then `exit` (process exit status 0).
    Success,
    /// The client sent `exit` without `shutdown` (process exit status 1).
    Failure,
}

/// Error that stops the server before the client sent `exit`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ServerError {
    /// The connection to the client was closed before `exit`.
    #[error("the connection to the client was closed without an `exit` notification")]
    Disconnected,
    /// Reading from stdin or writing to stdout failed.
    #[error("the language server's stdio transport failed")]
    Io(#[source] std::io::Error),
}

/// Serves the client at the other end of `connection` until it sends
/// `exit`, and returns how the server ended.
///
/// # Errors
///
/// Returns [`ServerError::Disconnected`] if the connection is closed before
/// `exit`.
pub fn run(connection: &Connection) -> Result<ExitStatus, ServerError> {
    server::serve(connection)
}

/// Serves a client over stdin and stdout until it sends `exit`, and returns
/// how the server ended. Only protocol messages are written to stdout.
///
/// # Errors
///
/// Returns [`ServerError::Disconnected`] if stdin is closed before `exit`
/// (or stdout cannot be written), and [`ServerError::Io`] if reading or
/// writing failed.
pub fn run_stdio() -> Result<ExitStatus, ServerError> {
    std::panic::set_hook(quiet_workers(std::panic::take_hook()));
    let (connection, io_threads) = Connection::stdio();
    let status = run(&connection)?;
    // Dropping the connection lets the writer thread finish once it has
    // written every message.
    drop(connection);
    io_threads.join().map_err(ServerError::Io)?;
    Ok(status)
}

/// A panic hook.
type PanicHook = Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync + 'static>;

/// The panic hook that passes the panics of every thread but the workers'
/// to `previous`. A worker's panic is caught and logged to the client as an
/// internal compiler error (`E0034`, decision 0028 §12, owner on #409); the
/// default hook would print it to stderr, which the server keeps empty
/// (decision 0007, §4).
fn quiet_workers(previous: PanicHook) -> PanicHook {
    Box::new(move |info| {
        if std::thread::current().name() != Some(backseat_ide::WORKER_THREAD_NAME) {
            previous(info);
        }
    })
}

#[cfg(test)]
mod hook_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// The name of the thread whose panics the test counts.
    const PROBE: &str = "panic-probe";

    #[test]
    fn panics_of_workers_are_not_passed_to_the_previous_hook() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let previous = std::panic::take_hook();
        // The panics of other tests still reach the previous hook.
        std::panic::set_hook(quiet_workers(Box::new(move |info| {
            if std::thread::current().name() == Some(PROBE) {
                counted.fetch_add(1, Ordering::Relaxed);
            } else {
                previous(info);
            }
        })));
        for name in [backseat_ide::WORKER_THREAD_NAME, PROBE] {
            let thread = std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(|| std::panic::panic_any("probe"))
                .unwrap();
            assert!(thread.join().is_err());
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
