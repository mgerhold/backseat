//! The main loop: the lifecycle of a connection and the dispatch of
//! requests and notifications.

use backseat_ide::{DocumentError, DocumentId, DocumentStore, DocumentVersion, Formatting};
use gen_lsp_types::{self as lsp, Notification as _, Request as _};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};

use crate::position::PositionEncoding;
use crate::{ExitStatus, ServerError, convert, kind};

/// Method of the `initialize` request.
const INITIALIZE: &str = lsp::InitializeRequest::METHOD.as_str();
/// Method of the `shutdown` request.
const SHUTDOWN: &str = lsp::ShutdownRequest::METHOD.as_str();
/// Method of the `textDocument/documentSymbol` request.
const DOCUMENT_SYMBOL: &str = lsp::DocumentSymbolRequest::METHOD.as_str();
/// Method of the `textDocument/formatting` request.
const FORMATTING: &str = lsp::DocumentFormattingRequest::METHOD.as_str();
/// Method of the `exit` notification.
const EXIT: &str = lsp::ExitNotification::METHOD.as_str();
/// Method of the `textDocument/didOpen` notification.
const DID_OPEN: &str = lsp::DidOpenTextDocumentNotification::METHOD.as_str();
/// Method of the `textDocument/didChange` notification.
const DID_CHANGE: &str = lsp::DidChangeTextDocumentNotification::METHOD.as_str();
/// Method of the `textDocument/didClose` notification.
const DID_CLOSE: &str = lsp::DidCloseTextDocumentNotification::METHOD.as_str();

/// Serves the client at the other end of `connection` until it sends
/// `exit`; see the [crate documentation](crate) for the behavior.
pub(crate) fn serve(connection: &Connection) -> Result<ExitStatus, ServerError> {
    let mut server = Server::new(connection);
    for message in &connection.receiver {
        if let Some(status) = server.handle(message)? {
            return Ok(status);
        }
    }
    Err(ServerError::Disconnected)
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
    /// The open documents.
    documents: DocumentStore,
}

impl<'a> Server<'a> {
    /// Creates the state of a new `connection`.
    fn new(connection: &'a Connection) -> Self {
        Self {
            connection,
            phase: Phase::Uninitialized,
            encoding: PositionEncoding::Utf16,
            documents: DocumentStore::new(),
        }
    }

    /// Handles one message from the client. Returns the exit status if the
    /// message was `exit`.
    fn handle(&mut self, message: Message) -> Result<Option<ExitStatus>, ServerError> {
        match message {
            Message::Request(request) => self.handle_request(request).map(|()| None),
            Message::Notification(notification) => self.handle_notification(notification),
            // The server sends no requests, so it expects no responses.
            Message::Response(_) => Ok(None),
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
            // `initialized`, `$/cancelRequest` (every request is answered
            // before the next message is read) and unknown notifications.
            _ => {}
        }
        Ok(None)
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
    /// document, and with an empty list for a document that is not open.
    fn document_symbol(&self, request: Request) -> Result<(), ServerError> {
        let Some(params) = self.request_params::<lsp::DocumentSymbolRequest>(&request)? else {
            return Ok(());
        };
        let id = DocumentId::new(params.text_document.uri.0);
        // The store's only error for a query is `NotOpen`.
        let symbols = self.documents.document(&id).map_or_else(
            |_| Vec::new(),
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
        let Ok(document) = self.documents.document(&id) else {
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

    /// Opens a document and publishes its diagnostics.
    fn did_open(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidOpenTextDocumentNotification>(notification)?
        else {
            return Ok(());
        };
        let item = params.text_document;
        let id = DocumentId::new(item.uri.0.clone());
        let kind = kind::document_kind(&item.uri.0);
        let opened = self
            .documents
            .open_as(id, kind, &item.text, DocumentVersion::new(item.version))
            .map(|document| {
                let diagnostics = convert::diagnostics(document, &item.uri, self.encoding);
                (diagnostics, document.version())
            });
        match opened {
            Ok((diagnostics, version)) => self.publish(item.uri, Some(version), diagnostics),
            Err(error) => self.log_error(&error),
        }
    }

    /// Replaces the text of a document and publishes its diagnostics.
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
        let id = DocumentId::new(uri.0.clone());
        let version = DocumentVersion::new(params.text_document.version);
        let changed = self
            .documents
            .change(&id, &change.text, version)
            .map(|document| convert::diagnostics(document, &uri, self.encoding));
        match changed {
            Ok(diagnostics) => self.publish(uri, Some(version), diagnostics),
            Err(error) => self.log_error(&error),
        }
    }

    /// Closes a document and clears its diagnostics.
    fn did_close(&mut self, notification: Notification) -> Result<(), ServerError> {
        let Some(params) =
            self.notification_params::<lsp::DidCloseTextDocumentNotification>(notification)?
        else {
            return Ok(());
        };
        let uri = params.text_document.uri;
        match self.documents.close(&DocumentId::new(uri.0.clone())) {
            Ok(()) => self.publish(uri, None, Vec::new()),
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

    /// Publishes `diagnostics` for the document `uri` at `version`.
    fn publish(
        &self,
        uri: lsp::Uri,
        version: Option<DocumentVersion>,
        diagnostics: Vec<lsp::Diagnostic>,
    ) -> Result<(), ServerError> {
        let params = lsp::PublishDiagnosticsParams {
            uri,
            version: version.map(DocumentVersion::get),
            diagnostics,
        };
        self.notify::<lsp::PublishDiagnosticsNotification>(params)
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
