//! The main loop: the lifecycle of a connection, the dispatch of requests
//! and notifications, and the results of the workers.

use std::collections::HashMap;

use backseat_ide::{
    Answer, DocumentError, DocumentId, DocumentVersion, Formatting, Output, Query, RequestToken,
    Requested, Workspace,
};
use gen_lsp_types::{self as lsp, Notification as _, Request as _};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use serde_json::{Value, json};

use crate::position::{PositionEncoding, PositionMapper};
use crate::{ExitStatus, ServerError, convert, uri};

/// Method of the `initialize` request.
const INITIALIZE: &str = lsp::InitializeRequest::METHOD.as_str();
/// Method of the `shutdown` request.
const SHUTDOWN: &str = lsp::ShutdownRequest::METHOD.as_str();
/// Method of the `textDocument/documentSymbol` request.
const DOCUMENT_SYMBOL: &str = lsp::DocumentSymbolRequest::METHOD.as_str();
/// Method of the `textDocument/formatting` request.
const FORMATTING: &str = lsp::DocumentFormattingRequest::METHOD.as_str();
/// Method of the `textDocument/hover` request.
const HOVER: &str = lsp::HoverRequest::METHOD.as_str();
/// Method of the `textDocument/definition` request.
const DEFINITION: &str = lsp::DefinitionRequest::METHOD.as_str();
/// Method of the `textDocument/codeAction` request.
const CODE_ACTION: &str = lsp::CodeActionRequest::METHOD.as_str();
/// Method of the `exit` notification.
const EXIT: &str = lsp::ExitNotification::METHOD.as_str();
/// Method of the `textDocument/didOpen` notification.
const DID_OPEN: &str = lsp::DidOpenTextDocumentNotification::METHOD.as_str();
/// Method of the `textDocument/didChange` notification.
const DID_CHANGE: &str = lsp::DidChangeTextDocumentNotification::METHOD.as_str();
/// Method of the `textDocument/didClose` notification.
const DID_CLOSE: &str = lsp::DidCloseTextDocumentNotification::METHOD.as_str();
/// Method of the `initialized` notification.
const INITIALIZED: &str = lsp::InitializedNotification::METHOD.as_str();
/// Method of the `$/cancelRequest` notification.
const CANCEL_REQUEST: &str = lsp::CancelNotification::METHOD.as_str();
/// Method of the `workspace/didChangeWatchedFiles` notification.
const DID_CHANGE_WATCHED_FILES: &str = lsp::DidChangeWatchedFilesNotification::METHOD.as_str();
/// Method of the `client/registerCapability` request.
const REGISTER_CAPABILITY: &str = lsp::RegistrationRequest::METHOD.as_str();
/// Method of the custom request for the project of a document (decision
/// 0028 §12).
const PROJECT: &str = "backseat/project";
/// Method of the custom request for the text of the read-only virtual
/// document of `core` (decision 0033-core-library-and-prelude, §13).
const CORE_DOCUMENT: &str = "backseat/coreDocument";
/// Method of the test-only request for the module paths of a document's
/// project, answered by its worker.
#[cfg(test)]
pub(crate) const MODULE_PATHS: &str = "backseat/test/modulePaths";

/// The ID of the server's request that registers the file watchers.
const WATCHERS_REQUEST: &str = "backseat/registerWatchers";
/// The ID of the registration of the file watchers.
const WATCHERS_REGISTRATION: &str = "backseat/watchedFiles";
/// The globs of the file watchers (decision 0028 §5, and the folder
/// watcher of the owner's answer on #409).
const WATCHED_GLOBS: [&str; 2] = ["**/*.bs", "**/src/**"];

/// Serves the client at the other end of `connection` until it sends
/// `exit`; see the [crate documentation](crate) for the behavior.
pub(crate) fn serve(connection: &Connection) -> Result<ExitStatus, ServerError> {
    serve_with(connection, Workspace::new())
}

/// Serves the client with `workspace`, waiting on the connection and the
/// workers' results together.
pub(crate) fn serve_with(
    connection: &Connection,
    workspace: Workspace,
) -> Result<ExitStatus, ServerError> {
    let mut server = Server::new(connection, workspace);
    let events = server.workspace.events();
    loop {
        crossbeam_channel::select! {
            recv(connection.receiver) -> message => {
                let Ok(message) = message else {
                    return Err(ServerError::Disconnected);
                };
                if let Some(status) = server.handle(message)? {
                    return Ok(status);
                }
            }
            recv(events) -> event => {
                // The workspace holds a sender, so the channel stays open.
                if let Ok(event) = event {
                    let outputs = server.workspace.handle(event);
                    server.emit(outputs)?;
                }
            }
        }
    }
}

/// The phase of the connection's lifecycle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Waiting for the `initialize` request.
    Uninitialized,
    /// `initialize` was answered; documents are synchronized and requests
    /// are served.
    Running,
    /// `shutdown` was answered; only `exit` is expected.
    ShutDown,
}

/// The state of one connection.
struct Server<'a> {
    /// The connection to the client.
    connection: &'a Connection,
    /// The phase of the lifecycle.
    phase: Phase,
    /// The negotiated position encoding, used for every position sent to
    /// the client. UTF-16 until `initialize` negotiates it.
    encoding: PositionEncoding,
    /// The open documents, their projects and the workers.
    workspace: Workspace,
    /// Whether the client registers file watchers dynamically.
    watches_files: bool,
    /// The requests that a worker answers, by their tokens.
    pending: HashMap<RequestToken, RequestId>,
}

impl<'a> Server<'a> {
    /// Creates the state of a new `connection` with `workspace`.
    fn new(connection: &'a Connection, workspace: Workspace) -> Self {
        Self {
            connection,
            phase: Phase::Uninitialized,
            encoding: PositionEncoding::Utf16,
            workspace,
            watches_files: false,
            pending: HashMap::new(),
        }
    }

    /// Handles one message from the client. Returns the exit status if the
    /// message was `exit`.
    fn handle(&mut self, message: Message) -> Result<Option<ExitStatus>, ServerError> {
        match message {
            Message::Request(request) => self.handle_request(request).map(|()| None),
            Message::Notification(notification) => self.handle_notification(notification),
            Message::Response(response) => self.handle_response(response).map(|()| None),
        }
    }

    /// Handles the response to a request of the server: the registration of
    /// the file watchers is accepted, and its failure logged. Other
    /// responses are ignored.
    fn handle_response(&self, response: Response) -> Result<(), ServerError> {
        if response.id != RequestId::from(WATCHERS_REQUEST.to_owned()) {
            return Ok(());
        }
        match response.response_result {
            Err(error) => self.log_message(format!(
                "the client did not register the file watchers: {}",
                error.message
            )),
            Ok(_) => Ok(()),
        }
    }

    /// Carries out the outputs of the workspace: publishes diagnostics,
    /// answers requests of the workers and logs problems.
    fn emit(&mut self, outputs: Vec<Output>) -> Result<(), ServerError> {
        for output in outputs {
            match output {
                Output::Publish(publication) => self
                    .notify::<lsp::PublishDiagnosticsNotification>(convert::publication(
                        &publication,
                        self.encoding,
                    ))?,
                Output::Answer { request, answer } => {
                    // A request that the client canceled is already answered.
                    if let Some(id) = self.pending.remove(&request) {
                        let value = answer_value(answer.as_ref(), self.encoding);
                        self.respond(Response::new_ok(id, value))?;
                    }
                }
                Output::Log(message) => self.log_message(message)?,
            }
        }
        Ok(())
    }

    /// Sends `query` for the document `id` to its project's worker, which
    /// answers the request `request` later; without a project, answers
    /// `null` at once.
    fn semantic_request(
        &mut self,
        request: RequestId,
        id: &DocumentId,
        query: Query,
    ) -> Result<(), ServerError> {
        match self.workspace.request(id, query) {
            Requested::Pending(token) => {
                self.pending.insert(token, request);
                Ok(())
            }
            Requested::Unanswerable => self.respond(Response::new_ok(request, Value::Null)),
        }
    }

    /// Handles a request according to the phase of the lifecycle.
    fn handle_request(&mut self, request: Request) -> Result<(), ServerError> {
        match (self.phase, request.method.as_str()) {
            (Phase::Uninitialized, INITIALIZE) => self.initialize(request),
            (Phase::Uninitialized, _) => self.respond_error(
                request.id,
                ErrorCode::ServerNotInitialized,
                format!(
                    "the server is not initialized yet, so `{}` cannot be served",
                    request.method
                ),
            ),
            (Phase::Running, INITIALIZE) => self.respond_error(
                request.id,
                ErrorCode::InvalidRequest,
                "the server is already initialized".to_owned(),
            ),
            (Phase::Running, SHUTDOWN) => {
                self.phase = Phase::ShutDown;
                self.respond(Response::new_ok(request.id, ()))
            }
            (Phase::Running, DOCUMENT_SYMBOL) => self.document_symbol(request),
            (Phase::Running, FORMATTING) => self.formatting(request),
            (Phase::Running, PROJECT) => self.project(request),
            (Phase::Running, CORE_DOCUMENT) => self.core_document(request),
            (Phase::Running, HOVER) => self.hover(request),
            (Phase::Running, DEFINITION) => self.definition(request),
            (Phase::Running, CODE_ACTION) => self.code_action(request),
            #[cfg(test)]
            (Phase::Running, MODULE_PATHS) => {
                let id = DocumentId::new(document_uri(&request.params).unwrap_or_default());
                self.semantic_request(request.id, &id, Query::ModulePaths)
            }
            (Phase::Running, _) => self.respond_error(
                request.id,
                ErrorCode::MethodNotFound,
                format!("unknown request `{}`", request.method),
            ),
            (Phase::ShutDown, _) => self.respond_error(
                request.id,
                ErrorCode::InvalidRequest,
                format!(
                    "the server is shut down, so `{}` cannot be served",
                    request.method
                ),
            ),
        }
    }

    /// Handles a notification according to the phase of the lifecycle.
    /// Notifications other than `exit` are dropped unless the server is
    /// running, and unknown notifications are ignored.
    fn handle_notification(
        &mut self,
        notification: Notification,
    ) -> Result<Option<ExitStatus>, ServerError> {
        if notification.method == EXIT {
            return Ok(Some(if self.phase == Phase::ShutDown {
                ExitStatus::Success
            } else {
                ExitStatus::Failure
            }));
        }
        if self.phase != Phase::Running {
            return Ok(None);
        }
        match notification.method.as_str() {
            DID_OPEN => self.did_open(notification)?,
            DID_CHANGE => self.did_change(notification)?,
            DID_CLOSE => self.did_close(notification)?,
            INITIALIZED => self.register_watchers()?,
            CANCEL_REQUEST => self.cancel_request(&notification)?,
            DID_CHANGE_WATCHED_FILES => self.did_change_watched_files(notification)?,
            // Unknown notifications.
            _ => {}
        }
        Ok(None)
    }

    /// Registers the file watchers with `client/registerCapability` if the
    /// client registers them dynamically (decision 0028 §5).
    fn register_watchers(&self) -> Result<(), ServerError> {
        if !self.watches_files {
            return Ok(());
        }
        let watchers: Vec<Value> = WATCHED_GLOBS
            .iter()
            .map(|glob| json!({ "globPattern": glob }))
            .collect();
        let params = json!({
            "registrations": [{
                "id": WATCHERS_REGISTRATION,
                "method": DID_CHANGE_WATCHED_FILES,
                "registerOptions": { "watchers": watchers },
            }],
        });
        self.send(
            Request::new(
                RequestId::from(WATCHERS_REQUEST.to_owned()),
                REGISTER_CAPABILITY.to_owned(),
                params,
            )
            .into(),
        )
    }

    /// Answers a request that a worker has not answered yet with
    /// `RequestCanceled` (decision 0028 §4); the analysis goes on. A
    /// request that is answered already, or unknown, is ignored.
    fn cancel_request(&mut self, notification: &Notification) -> Result<(), ServerError> {
        let id = notification.params.get("id").cloned().unwrap_or_default();
        let Ok(id) = serde_json::from_value::<RequestId>(id) else {
            return self.log_message(format!(
                "ignoring `{CANCEL_REQUEST}` with invalid parameters"
            ));
        };
        let Some(token) = self
            .pending
            .iter()
            .find_map(|(token, pending)| (*pending == id).then_some(*token))
        else {
            return Ok(());
        };
        self.pending.remove(&token);
        self.respond_error(
            id,
            ErrorCode::RequestCanceled,
            "the request was canceled".to_owned(),
        )
    }

    /// Passes watched changes of files and directories to the workspace
    /// (decision 0028 §5).
    fn did_change_watched_files(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidChangeWatchedFilesNotification>(notification)?
        else {
            return Ok(());
        };
        let paths: Vec<_> = params
            .changes
            .iter()
            .filter_map(|change| uri::file_path(&change.uri.0))
            .collect();
        let outputs = self.workspace.files_changed(paths);
        self.emit(outputs)
    }

    /// Answers `backseat/project` (decision 0028 §12) with the directory,
    /// the name and the executable of the document's project, or `null` for
    /// a document in no project.
    fn project(&self, request: Request) -> Result<(), ServerError> {
        let Some(document) = document_uri(&request.params) else {
            return self.respond_error(
                request.id,
                ErrorCode::InvalidParams,
                format!("invalid parameters of `{PROJECT}`: expected `textDocument.uri`"),
            );
        };
        let info = uri::file_path(document).and_then(|path| self.workspace.project_info(&path));
        let result = info.map_or(Value::Null, |info| {
            json!({
                "directory": uri::file_uri(info.directory()),
                "name": info.name(),
                "executable": info.executable().map(|path| uri::file_uri(&path)),
            })
        });
        self.respond(Response::new_ok(request.id, result))
    }

    /// Answers `backseat/coreDocument` (decision 0033 §13), whose parameters
    /// are `{ "uri": … }`, with `{ "text": … }`, the embedded source of
    /// `core` for its virtual document `backseat-core:/core.bs`, or `null`
    /// for another URI.
    fn core_document(&self, request: Request) -> Result<(), ServerError> {
        let Some(uri) = request.params.get("uri").and_then(Value::as_str) else {
            return self.respond_error(
                request.id,
                ErrorCode::InvalidParams,
                format!("invalid parameters of `{CORE_DOCUMENT}`: expected `uri`"),
            );
        };
        let result = backseat_ide::core_document_text(uri)
            .map_or(Value::Null, |text| json!({ "text": text }));
        self.respond(Response::new_ok(request.id, result))
    }

    /// Answers `textDocument/hover` (decision 0028 §8) from the analysis of
    /// the document's project; `null` for a document that is not open or
    /// belongs to no analyzed project.
    fn hover(&mut self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::HoverRequest>(&request)? else {
            return Ok(());
        };
        let position = params.text_document_position_params;
        self.position_request(request.id, position, Query::Hover)
    }

    /// Answers `textDocument/definition` (decision 0028 §9) with one
    /// location or `null`, from the analysis of the document's project.
    fn definition(&mut self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::DefinitionRequest>(&request)? else {
            return Ok(());
        };
        let position = params.text_document_position_params;
        self.position_request(request.id, position, Query::Definition)
    }

    /// Sends the query `query` at `position` to the worker of the document's
    /// project. The position is converted with the document's current text;
    /// a document that is not open is answered with `null` at once.
    fn position_request(
        &mut self,
        request: RequestId,
        position: lsp::TextDocumentPositionParams,
        query: fn(backseat_base::TextSize) -> Query,
    ) -> Result<(), ServerError> {
        let id = DocumentId::new(position.text_document.uri.0);
        let Ok(document) = self.workspace.document(&id) else {
            return self.respond(Response::new_ok(request, Value::Null));
        };
        let offset = PositionMapper::new(document.text(), self.encoding).offset(position.position);
        self.semantic_request(request, &id, query(offset))
    }

    /// Answers `initialize`: negotiates the position encoding and announces
    /// the capabilities.
    fn initialize(&mut self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::InitializeRequest>(&request)? else {
            return Ok(());
        };
        self.encoding = PositionEncoding::negotiate(
            params
                .capabilities
                .general
                .as_ref()
                .and_then(|general| general.position_encodings.as_deref()),
        );
        self.watches_files = params
            .capabilities
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.did_change_watched_files)
            .and_then(|watched| watched.dynamic_registration)
            == Some(true);
        self.phase = Phase::Running;
        let result = lsp::InitializeResult {
            capabilities: lsp::ServerCapabilities {
                position_encoding: Some(self.encoding.kind()),
                text_document_sync: Some(
                    lsp::TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(lsp::TextDocumentSyncKind::Full),
                        ..lsp::TextDocumentSyncOptions::default()
                    }
                    .into(),
                ),
                document_symbol_provider: Some(true.into()),
                document_formatting_provider: Some(true.into()),
                hover_provider: Some(true.into()),
                definition_provider: Some(true.into()),
                code_action_provider: Some(
                    lsp::CodeActionOptions {
                        code_action_kinds: Some(vec![lsp::CodeActionKind::QuickFix]),
                        ..lsp::CodeActionOptions::default()
                    }
                    .into(),
                ),
                ..lsp::ServerCapabilities::default()
            },
            server_info: Some(lsp::ServerInfo {
                name: "backseat".to_owned(),
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            }),
        };
        self.respond(Response::new_ok(request.id, result))
    }

    /// Answers `textDocument/documentSymbol` with the symbols of an open
    /// document, with `core`'s declarations for its virtual document
    /// (decision 0033 §13, §15), and with an empty list for a document that
    /// is not open.
    fn document_symbol(&self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::DocumentSymbolRequest>(&request)? else {
            return Ok(());
        };
        let uri = params.text_document.uri.0;
        let id = DocumentId::new(uri.as_str());
        // The store's only error for a query is `NotOpen`.
        let symbols = self.workspace.document(&id).map_or_else(
            |_| {
                backseat_ide::core_document(&uri).map_or_else(Vec::new, |document| {
                    convert::document_symbols(&document, self.encoding)
                })
            },
            |document| convert::document_symbols(document, self.encoding),
        );
        let result: <lsp::DocumentSymbolRequest as lsp::Request>::Result = Some(symbols.into());
        self.respond(Response::new_ok(request.id, result))
    }

    /// Answers `textDocument/formatting` for an open document with one edit
    /// that replaces the whole text by the formatted text, or with an empty
    /// list if the document is already formatted or not open. The
    /// formatting options of the request are ignored (decision 0018, §4).
    /// If the document cannot be formatted, the request fails and nothing
    /// changes.
    fn formatting(&self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::DocumentFormattingRequest>(&request)? else {
            return Ok(());
        };
        let id = DocumentId::new(params.text_document.uri.0);
        // The store's only error for a query is `NotOpen`.
        let Ok(document) = self.workspace.document(&id) else {
            return self.respond(Response::new_ok(request.id, Vec::<lsp::TextEdit>::new()));
        };
        let edits = match document.format() {
            Ok(Formatting::Changed(text)) => {
                vec![convert::whole_document_edit(document, text, self.encoding)]
            }
            Ok(Formatting::Unchanged) => Vec::new(),
            Err(error) => {
                return self.respond_error(
                    request.id,
                    ErrorCode::RequestFailed,
                    convert::error_message(&error),
                );
            }
        };
        let result: <lsp::DocumentFormattingRequest as lsp::Request>::Result = Some(edits);
        self.respond(Response::new_ok(request.id, result))
    }

    /// Answers `textDocument/codeAction` (decision 0028 §10, §12) from the
    /// worker of the document's project: one quick fix per distinct
    /// suggestion of the diagnostics whose primary range intersects the
    /// requested range (owner answers 2 and 3 on #411). The range is
    /// converted with the document's current text, which the analysis that
    /// answers has read. The answer is an empty list if `context.only`
    /// excludes `quickfix` or the document is not open, and `null` if it
    /// belongs to no analyzed project.
    fn code_action(&mut self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::CodeActionRequest>(&request)? else {
            return Ok(());
        };
        let id = DocumentId::new(params.text_document.uri.0);
        let wanted = params.context.only.as_deref().is_none_or(|only| {
            only.iter().any(|kind| {
                let kind = String::from(kind.clone());
                kind.is_empty() || kind == "quickfix"
            })
        });
        // The store's only error for a query is `NotOpen`.
        let range = match self.workspace.document(&id) {
            Ok(document) if wanted => {
                PositionMapper::new(document.text(), self.encoding).text_range(params.range)
            }
            _ => return self.respond(Response::new_ok(request.id, Vec::<Value>::new())),
        };
        let query = Query::QuickFixes {
            document: id.clone(),
            range,
        };
        self.semantic_request(request.id, &id, query)
    }

    /// Opens a document, publishes its syntax diagnostics and starts the
    /// analysis of its project.
    fn did_open(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidOpenTextDocumentNotification>(notification)?
        else {
            return Ok(());
        };
        let item = params.text_document;
        // The read-only virtual document of `core` is not analyzed (decision 0033 §13).
        if backseat_ide::is_core_document(&item.uri.0) {
            return Ok(());
        }
        let path = uri::file_path(&item.uri.0);
        let opened = self.workspace.open(
            &DocumentId::new(item.uri.0),
            path,
            &item.text,
            DocumentVersion::new(item.version),
        );
        match opened {
            Ok(outputs) => self.emit(outputs),
            Err(error) => self.log_error(&error),
        }
    }

    /// Replaces the text of a document, publishes its syntax diagnostics and
    /// analyzes its project again.
    ///
    /// With full synchronization, the last content change carries the whole
    /// new text; a change with a range (incremental synchronization) is
    /// rejected.
    fn did_change(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidChangeTextDocumentNotification>(notification)?
        else {
            return Ok(());
        };
        let uri = params.text_document.text_document_identifier.uri;
        if backseat_ide::is_core_document(&uri.0) {
            return Ok(());
        }
        let Some(lsp::TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
            change,
        )) = params.content_changes.into_iter().next_back()
        else {
            return self.log_message(format!(
                "ignoring a change of document `{}` without the full text: the server \
                 supports only full document synchronization",
                uri.0
            ));
        };
        let changed = self.workspace.change(
            &DocumentId::new(uri.0),
            &change.text,
            DocumentVersion::new(params.text_document.version),
        );
        match changed {
            Ok(outputs) => self.emit(outputs),
            Err(error) => self.log_error(&error),
        }
    }

    /// Closes a document; clears its diagnostics, and those of its project
    /// if it was the project's last open document.
    fn did_close(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidCloseTextDocumentNotification>(notification)?
        else {
            return Ok(());
        };
        if backseat_ide::is_core_document(&params.text_document.uri.0) {
            return Ok(());
        }
        match self
            .workspace
            .close(&DocumentId::new(params.text_document.uri.0))
        {
            Ok(outputs) => self.emit(outputs),
            Err(error) => self.log_error(&error),
        }
    }

    /// Deserializes the parameters of `request`. If they are invalid,
    /// answers with `InvalidParams` and returns `None`.
    fn request_params<R: lsp::Request>(
        &self,
        request: &Request,
    ) -> Result<Option<R::Params>, ServerError> {
        match serde_json::from_value::<R::Params>(request.params.clone()) {
            Ok(params) => Ok(Some(params)),
            Err(error) => self
                .respond_error(
                    request.id.clone(),
                    ErrorCode::InvalidParams,
                    format!("invalid parameters of `{}`: {error}", request.method),
                )
                .map(|()| None),
        }
    }

    /// Deserializes the parameters of `notification`. If they are invalid,
    /// logs the error to the client and returns `None`.
    fn notification_params<N: lsp::Notification>(
        &self,
        notification: Notification,
    ) -> Result<Option<N::Params>, ServerError> {
        match serde_json::from_value::<N::Params>(notification.params) {
            Ok(params) => Ok(Some(params)),
            Err(error) => self
                .log_message(format!(
                    "ignoring `{}` with invalid parameters: {error}",
                    notification.method
                ))
                .map(|()| None),
        }
    }

    /// Reports a rejected document operation (e.g. opening a document that
    /// is already open) to the client.
    fn log_error(&self, error: &DocumentError) -> Result<(), ServerError> {
        self.log_message(format!("ignoring a document notification: {error}"))
    }

    /// Sends `message` to the client's log (`window/logMessage`, type
    /// error). Nothing is written to stdout or stderr.
    fn log_message(&self, message: String) -> Result<(), ServerError> {
        self.notify::<lsp::LogMessageNotification>(lsp::LogMessageParams {
            kind: lsp::MessageType::Error,
            message,
        })
    }

    /// Sends the notification `N` with `params`.
    fn notify<N: lsp::Notification>(&self, params: N::Params) -> Result<(), ServerError> {
        self.send(Notification::new(N::METHOD.as_str().to_owned(), params).into())
    }

    /// Answers the request `id` with an error.
    fn respond_error(
        &self,
        id: RequestId,
        code: ErrorCode,
        message: String,
    ) -> Result<(), ServerError> {
        self.respond(Response::new_err(id, code as i32, message))
    }

    /// Sends `response`.
    fn respond(&self, response: Response) -> Result<(), ServerError> {
        self.send(response.into())
    }

    /// Sends `message` to the client.
    fn send(&self, message: Message) -> Result<(), ServerError> {
        self.connection
            .sender
            .send(message)
            .map_err(|_| ServerError::Disconnected)
    }
}

/// The URI of `textDocument.uri` in the parameters `params`, if any.
fn document_uri(params: &Value) -> Option<&str> {
    params.get("textDocument")?.get("uri")?.as_str()
}

/// The result of a semantic request, with positions in `encoding`: the
/// answer, or `null` without one.
fn answer_value(answer: Option<&Answer>, encoding: PositionEncoding) -> Value {
    let value = match answer {
        Some(Answer::Hover(hover)) => serde_json::to_value(convert::hover(hover, encoding)),
        Some(Answer::Definition(location)) => {
            serde_json::to_value(convert::location(location, encoding))
        }
        Some(Answer::QuickFixes(fixes)) => {
            serde_json::to_value(convert::code_actions(fixes, encoding))
        }
        #[cfg(test)]
        Some(Answer::ModulePaths(paths)) => Ok(json!(paths)),
        // `Answer` is non-exhaustive.
        _ => Ok(Value::Null),
    };
    // The protocol types always serialize.
    value.unwrap_or(Value::Null)
}
