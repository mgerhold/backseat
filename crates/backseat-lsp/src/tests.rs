//! Tests of the semantic server over an in-memory connection
//! (`Connection::memory()`, decision 0028-ide-semantic-services, §16):
//! projects in temporary directories, their workers with the test-only pause
//! points of `backseat-ide`, the dynamic registration of the file watchers,
//! watched changes, publishing across files, `$/cancelRequest`,
//! `backseat/project` and the client's log. They are unit tests because the
//! test-only request for the module paths of a project exists only in the
//! crate's test build.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Duration;

use backseat_ide::Workspace;
use backseat_ide::testing::{Hooks, PausePoint};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::server::{MODULE_PATHS, serve_with};
use crate::uri::file_uri;
use crate::{ExitStatus, ServerError};

/// The longest time the client waits for a message from the server.
const TIMEOUT: Duration = Duration::from_secs(20);

/// The project file of the demo project.
const PROJECT: &str = "project shapes_demo;\n";

/// A valid entry module.
const MAIN: &str = "function main() ~> I32 {\n    0\n}\n";

/// The client side of a connection to a server running on its own thread.
struct Client {
    /// The client's end of the connection.
    connection: Connection,
    /// The server's main loop.
    server: JoinHandle<Result<ExitStatus, ServerError>>,
    /// The ID of the next request.
    next_id: i32,
    /// Messages received but not yet taken, in arrival order.
    stash: VecDeque<Message>,
    /// The hooks of the server's workers.
    hooks: Hooks,
}

impl Client {
    /// Starts a server and initializes it with the client capabilities
    /// `capabilities`.
    fn initialized(capabilities: &Value) -> Self {
        let (server, connection) = Connection::memory();
        let hooks = Hooks::new();
        let workspace = Workspace::with_hooks(hooks.clone());
        let mut client = Self {
            connection,
            server: std::thread::spawn(move || serve_with(&server, workspace)),
            next_id: 1,
            stash: VecDeque::new(),
            hooks,
        };
        let response = client.request("initialize", json!({ "capabilities": capabilities }));
        assert!(response.response_result.is_ok());
        client.notify("initialized", json!({}));
        client
    }

    /// Sends a request and returns its ID without waiting for the answer.
    fn send_request(&mut self, method: &str, params: Value) -> RequestId {
        let id = RequestId::from(self.next_id);
        self.next_id += 1;
        self.send(Request::new(id.clone(), method.to_owned(), params).into());
        id
    }

    /// Sends a request and returns the server's response to it.
    fn request(&mut self, method: &str, params: Value) -> Response {
        let id = self.send_request(method, params);
        self.response(&id)
    }

    /// Waits for the response to the request `id`.
    fn response(&mut self, id: &RequestId) -> Response {
        let message = self
            .take(|message| matches!(message, Message::Response(response) if response.id == *id));
        let Message::Response(response) = message else {
            panic!("taken by its kind");
        };
        response
    }

    /// Sends a notification.
    fn notify(&self, method: &str, params: Value) {
        self.send(Notification::new(method.to_owned(), params).into());
    }

    /// Sends a message.
    fn send(&self, message: Message) {
        self.connection.sender.send(message).unwrap();
    }

    /// Takes the first message, stashed or new, that `wanted` accepts;
    /// stashes the others.
    fn take(&mut self, wanted: impl Fn(&Message) -> bool) -> Message {
        if let Some(index) = self.stash.iter().position(&wanted) {
            return self.stash.remove(index).unwrap();
        }
        loop {
            let message = self
                .connection
                .receiver
                .recv_timeout(TIMEOUT)
                .expect("the server should send a message");
            if wanted(&message) {
                return message;
            }
            self.stash.push_back(message);
        }
    }

    /// The parameters of the next notification `method`.
    fn notification(&mut self, method: &str) -> Value {
        let message = self.take(|message| {
            matches!(message, Message::Notification(notification) if notification.method == method)
        });
        let Message::Notification(notification) = message else {
            panic!("taken by its kind");
        };
        notification.params
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&mut self, uri: &str) -> Value {
        let message = self.take(|message| {
            matches!(message, Message::Notification(notification)
                if notification.method == "textDocument/publishDiagnostics"
                    && notification.params["uri"] == uri)
        });
        let Message::Notification(notification) = message else {
            panic!("taken by its kind");
        };
        notification.params
    }

    /// The next message of the client's log.
    fn log_message(&mut self) -> String {
        let params = self.notification("window/logMessage");
        params["message"].as_str().unwrap().to_owned()
    }

    /// Opens the file `path` with `text` at `version`.
    fn open(&self, path: &Path, text: &str, version: i32) {
        self.open_uri(&file_uri(path), text, version);
    }

    /// Opens the document `uri` with `text` at `version`.
    fn open_uri(&self, uri: &str, text: &str, version: i32) {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": { "uri": uri, "languageId": "backseat", "version": version, "text": text }
            }),
        );
    }

    /// Replaces the full text of the file `path` with `text` at `version`.
    fn change(&self, path: &Path, text: &str, version: i32) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": file_uri(path), "version": version },
                "contentChanges": [{ "text": text }]
            }),
        );
    }

    /// Closes the file `path`.
    fn close(&self, path: &Path) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": file_uri(path) } }),
        );
    }

    /// Whether no message arrives within a short time; nothing may be
    /// stashed either.
    fn quiet(&self) -> bool {
        self.stash.is_empty()
            && self
                .connection
                .receiver
                .recv_timeout(Duration::from_millis(300))
                .is_err()
    }

    /// Sends `shutdown` and `exit` and returns how the server ended.
    fn shutdown_and_exit(mut self) -> ExitStatus {
        let response = self.request("shutdown", Value::Null);
        assert_eq!(response.response_result.unwrap(), Value::Null);
        self.notify("exit", Value::Null);
        self.server.join().unwrap().unwrap()
    }
}

/// A temporary directory with the project `demo` (`project.bs`,
/// `src/main.bs`).
fn demo() -> TempDir {
    let root = TempDir::new().unwrap();
    write(&root, "demo/project.bs", PROJECT);
    write(&root, "demo/src/main.bs", MAIN);
    root
}

/// Writes `text` to the file `relative` below `root`.
fn write(root: &TempDir, relative: &str, text: &str) -> PathBuf {
    let path = root.path().join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

/// The JSON of an LSP range.
fn range(start: (u32, u32), end: (u32, u32)) -> Value {
    json!({
        "start": { "line": start.0, "character": start.1 },
        "end": { "line": end.0, "character": end.1 },
    })
}

/// The capabilities of a client that registers file watchers dynamically.
fn watching() -> Value {
    json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } })
}

#[test]
fn the_file_watchers_are_registered_dynamically_after_initialized() {
    let mut client = Client::initialized(&watching());
    let message = client.take(|message| matches!(message, Message::Request(_)));
    let Message::Request(request) = message else {
        panic!("taken by its kind");
    };
    assert_eq!(request.method, "client/registerCapability");
    assert_eq!(
        request.params,
        json!({
            "registrations": [{
                "id": "backseat/watchedFiles",
                "method": "workspace/didChangeWatchedFiles",
                "registerOptions": { "watchers": [
                    { "globPattern": "**/*.bs" },
                    { "globPattern": "**/src/**" },
                ] },
            }],
        })
    );
    // The response is accepted; a failure is logged.
    client.send(Response::new_ok(request.id.clone(), Value::Null).into());
    client.send(
        Response::new_err(
            request.id,
            ErrorCode::InternalError as i32,
            "no watching".to_owned(),
        )
        .into(),
    );
    assert_eq!(
        client.log_message(),
        "the client did not register the file watchers: no watching"
    );
    // Responses to other IDs are ignored.
    client.send(Response::new_ok(RequestId::from(99), Value::Null).into());
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);

    // Without dynamic registration, nothing is registered.
    let client = Client::initialized(&json!({}));
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn diagnostics_are_published_across_files_with_related_information_in_other_files() {
    let root = demo();
    let census = write(
        &root,
        "demo/src/census.bs",
        "function helper() ~> I32 { 1 }\n",
    );
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    let text = "import census::helper;\n\nfunction main() ~> I32 {\n    helper()\n}\n";
    client.open(&main, text, 1);
    // The syntax diagnostics at once, then the full set for every file.
    let main_uri = file_uri(&main);
    assert_eq!(
        client.diagnostics(&main_uri),
        json!({ "uri": main_uri, "version": 1, "diagnostics": [] })
    );
    let published = client.diagnostics(&main_uri);
    assert_eq!(published["version"], 1);
    let diagnostic = &published["diagnostics"][0];
    assert_eq!(diagnostic["code"], "E0067");
    assert_eq!(
        diagnostic["range"]["start"],
        json!({ "line": 0, "character": 15 })
    );
    assert_eq!(
        diagnostic["relatedInformation"],
        json!([{
            "location": { "uri": file_uri(&census), "range": range((0, 9), (0, 15)) },
            "message": "declared here without `export`",
        }])
    );
    // Nothing on `census.bs`, which is not open: no version.
    assert_eq!(
        client.diagnostics(&file_uri(&census)),
        json!({ "uri": file_uri(&census), "diagnostics": [] })
    );
    let project_uri = file_uri(&root.path().join("demo/project.bs"));
    assert_eq!(client.diagnostics(&project_uri)["diagnostics"], json!([]));
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn a_watched_change_analyzes_the_project_again() {
    let root = demo();
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&watching());
    let registration = client.take(|message| matches!(message, Message::Request(_)));
    let Message::Request(registration) = registration else {
        panic!("taken by its kind");
    };
    client.send(Response::new_ok(registration.id, Value::Null).into());
    client.open(&main, MAIN, 1);
    let main_uri = file_uri(&main);
    client.diagnostics(&main_uri);
    client.diagnostics(&main_uri);
    // A new file with an error appears on disk.
    let census = write(
        &root,
        "demo/src/census.bs",
        "function f() ~> I32 {\n    x\n}\n",
    );
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": file_uri(&census), "type": 1 }] }),
    );
    let published = client.diagnostics(&file_uri(&census));
    assert_eq!(published["diagnostics"][0]["code"], "E0005");
    // A folder event below `src/` (the second watcher) analyzes it again too.
    std::fs::remove_file(&census).unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": file_uri(&root.path().join("demo/src")), "type": 2 }] }),
    );
    assert_eq!(
        client.diagnostics(&file_uri(&census)),
        json!({ "uri": file_uri(&census), "diagnostics": [] })
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn a_canceled_request_is_answered_with_request_canceled_and_the_analysis_goes_on() {
    let root = demo();
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    client.hooks.pause_at(PausePoint::AfterLoading);
    client.open(&main, MAIN, 1);
    assert!(client.hooks.wait_until_paused(TIMEOUT));
    let main_uri = file_uri(&main);
    let id = client.send_request(MODULE_PATHS, json!({ "textDocument": { "uri": main_uri } }));
    client.notify("$/cancelRequest", json!({ "id": 1000 }));
    client.notify("$/cancelRequest", json!({ "id": id }));
    let response = client.response(&id);
    assert_eq!(
        response.response_result.unwrap_err().code,
        ErrorCode::RequestCanceled as i32
    );
    // The analysis completes and publishes; no second answer follows.
    client.hooks.resume();
    client.diagnostics(&main_uri);
    assert_eq!(client.diagnostics(&main_uri)["version"], 1);
    client.diagnostics(&file_uri(&root.path().join("demo/project.bs")));
    // A request after the analysis is answered from its database.
    let response = client.request(MODULE_PATHS, json!({ "textDocument": { "uri": main_uri } }));
    assert_eq!(response.response_result.unwrap(), json!(["main"]));
    // Invalid parameters of a cancellation are logged.
    client.notify("$/cancelRequest", json!({}));
    assert!(client.log_message().contains("$/cancelRequest"));
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn a_request_waiting_when_its_worker_stops_is_answered_with_null() {
    let root = demo();
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    client.hooks.pause_at(PausePoint::AfterLoading);
    client.open(&main, MAIN, 1);
    assert!(client.hooks.wait_until_paused(TIMEOUT));
    let main_uri = file_uri(&main);
    let id = client.send_request(MODULE_PATHS, json!({ "textDocument": { "uri": main_uri } }));
    client.close(&main);
    // The main loop handles messages in order: once it has answered a later request, it has
    // closed the document and stopped the worker. Resuming earlier would race with the close
    // and let the analysis complete and answer.
    let barrier = client.request(
        "backseat/project",
        json!({ "textDocument": { "uri": main_uri } }),
    );
    assert!(barrier.response_result.is_ok());
    client.hooks.resume();
    assert_eq!(client.response(&id).response_result.unwrap(), Value::Null);
    // A document in no analyzed project gets `null` at once.
    let response = client.request(MODULE_PATHS, json!({ "textDocument": { "uri": main_uri } }));
    assert_eq!(response.response_result.unwrap(), Value::Null);
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn syntax_services_are_answered_during_a_paused_analysis() {
    let root = demo();
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    client.hooks.pause_at(PausePoint::BeforeAnalysis);
    client.open(&main, "function main()~>I32{0}", 1);
    assert!(client.hooks.wait_until_paused(TIMEOUT));
    let main_uri = file_uri(&main);
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": main_uri } }),
    );
    assert_eq!(symbols.response_result.unwrap()[0]["name"], "main");
    let formatting = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": main_uri }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(
        formatting.response_result.unwrap()[0]["newText"],
        "function main() ~> I32 {\n    0\n}\n"
    );
    // An edit during the pause cancels the analysis: nothing is published for version 1
    // but its syntax diagnostics.
    client.change(&main, "function main() ~> I32 {\n    y\n}\n", 2);
    // Resume only once the main loop has handled the change (it answers in order).
    let barrier = client.request(
        "backseat/project",
        json!({ "textDocument": { "uri": main_uri } }),
    );
    assert!(barrier.response_result.is_ok());
    client.hooks.resume();
    assert_eq!(client.diagnostics(&main_uri)["version"], 1);
    assert_eq!(client.diagnostics(&main_uri)["version"], 2);
    let full = client.diagnostics(&main_uri);
    assert_eq!(full["version"], 2);
    assert_eq!(full["diagnostics"][0]["code"], "E0005");
    client.diagnostics(&file_uri(&root.path().join("demo/project.bs")));
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn syntax_services_use_the_operator_sets_of_the_project() {
    let root = demo();
    let digits = write(
        &root,
        "demo/src/digits.bs",
        "export precedence Joining;\n\nexport infix operator <> (Joining, left) = join;\n\n\
         export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
         lhs\n}\n",
    );
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    client.open(
        &main,
        "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1<>2\n}\n",
        1,
    );
    // The module is formatted with the project's set, read from disk.
    let formatting = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": file_uri(&main) }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(
        formatting.response_result.unwrap()[0]["newText"],
        "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1 <> 2\n}\n"
    );
    // Operators and groups are symbols of kind `Operator` (25); a group has a detail.
    client.open(&digits, &std::fs::read_to_string(&digits).unwrap(), 1);
    let symbols = client
        .request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": file_uri(&digits) } }),
        )
        .response_result
        .unwrap();
    let listed: Vec<(Value, Value, Value)> = symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|symbol| {
            (
                symbol["name"].clone(),
                symbol["kind"].clone(),
                symbol.get("detail").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (json!("Joining"), json!(25), json!("precedence group")),
            (json!("infix <>"), json!(25), Value::Null),
            (json!("join"), json!(12), Value::Null),
        ]
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn backseat_project_answers_the_project_of_a_document() {
    let root = demo();
    let mut client = Client::initialized(&json!({}));
    let project = |client: &mut Client, uri: &str| {
        client
            .request(
                "backseat/project",
                json!({ "textDocument": { "uri": uri } }),
            )
            .response_result
            .unwrap()
    };
    let directory = root.path().join("demo");
    assert_eq!(
        project(&mut client, &file_uri(&directory.join("src/main.bs"))),
        json!({
            "directory": file_uri(&directory),
            "name": "shapes_demo",
            "executable": file_uri(&directory.join("build/shapes_demo")),
        })
    );
    // `project.bs` belongs to its own directory.
    assert_eq!(
        project(&mut client, &file_uri(&directory.join("project.bs")))["name"],
        "shapes_demo"
    );
    // Inside the project directory but outside `src/`, outside every project, and without a
    // path: no project.
    for uri in [
        file_uri(&directory.join("tests/a.bs")),
        file_uri(&root.path().join("scratch.bs")),
        "untitled:Untitled-1".to_owned(),
    ] {
        assert_eq!(project(&mut client, &uri), Value::Null, "{uri}");
    }
    // Without a valid declaration, no name and no executable.
    client.open(&directory.join("project.bs"), "project ;\n", 1);
    assert_eq!(
        project(&mut client, &file_uri(&directory.join("src/main.bs"))),
        json!({ "directory": file_uri(&directory), "name": null, "executable": null })
    );
    let response = client.request("backseat/project", json!({}));
    assert_eq!(
        response.response_result.unwrap_err().code,
        ErrorCode::InvalidParams as i32
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn a_project_that_cannot_be_loaded_and_a_panicking_analysis_are_logged() {
    let root = demo();
    let bad = write(&root, "demo/src/bad.bs", "");
    std::fs::write(&bad, [0xFF]).unwrap();
    let main = root.path().join("demo/src/main.bs");
    let mut client = Client::initialized(&json!({}));
    client.open(&main, MAIN, 1);
    client.diagnostics(&file_uri(&main));
    let project_uri = file_uri(&root.path().join("demo/project.bs"));
    let published = client.diagnostics(&project_uri);
    assert_eq!(published["diagnostics"][0]["code"], "E0028");
    assert_eq!(published["diagnostics"][0]["range"], range((0, 0), (0, 0)));
    let message = client.log_message();
    assert!(
        message.contains("[E0028] the source file src/bad.bs is not valid UTF-8"),
        "{message}"
    );
    // A panic is an internal compiler error in the log; nothing is published.
    std::fs::remove_file(&bad).unwrap();
    client.hooks.panic_at(PausePoint::BeforeAnalysis);
    client.change(&main, MAIN, 2);
    let message = client.log_message();
    assert!(
        message.starts_with("internal compiler error (E0034) in the analysis of the project in"),
        "{message}"
    );
    client.diagnostics(&file_uri(&main));
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn project_files_are_parsed_as_project_files_also_when_nested() {
    let root = demo();
    write(&root, "demo/src/vendor/project.bs", "project vendor;\n");
    write(&root, "demo/src/vendor/src/main.bs", MAIN);
    let mut client =
        Client::initialized(&json!({ "general": { "positionEncodings": ["utf-16"] } }));
    for relative in ["demo/project.bs", "demo/src/vendor/project.bs"] {
        let path = root.path().join(relative);
        let uri = file_uri(&path);
        client.open(&path, "// A project.\nproject  shapes_demo ;\n", 1);
        // The syntax diagnostics are those of the project-file entry: none.
        assert_eq!(client.diagnostics(&uri)["diagnostics"], json!([]));
        // The `project` declaration is not a symbol.
        let response = client.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
        );
        assert_eq!(response.response_result.unwrap(), json!([]));
        // It is formatted with the project-file entry.
        let response = client.request(
            "textDocument/formatting",
            json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": true } }),
        );
        assert_eq!(
            response.response_result.unwrap(),
            json!([{
                "range": range((0, 0), (2, 0)),
                "newText": "// A project.\nproject shapes_demo;\n",
            }])
        );
        // A function is `E0063` in a project file.
        client.change(
            &path,
            "project shapes_demo;\nfunction main() ~> I32 { 0 }\n",
            2,
        );
        let published = loop {
            let published = client.diagnostics(&uri);
            if published["version"] == 2 {
                break published;
            }
        };
        let diagnostics = &published["diagnostics"];
        assert_eq!(diagnostics[0]["code"], "E0063");
        assert_eq!(
            diagnostics[0]["message"],
            "the project file contains only the `project` declaration\n\
             not part of the `project` declaration"
        );
        assert_eq!(diagnostics[0]["range"], range((1, 0), (1, 8)));
    }
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn an_untitled_document_is_analyzed_as_a_single_file() {
    let mut client = Client::initialized(&json!({}));
    let uri = "untitled:Untitled-1";
    client.open_uri(
        uri,
        "import shapes::Point;\n\nfunction main() ~> I32 {\n    0\n}\n",
        1,
    );
    assert_eq!(client.diagnostics(uri)["diagnostics"], json!([]));
    let published = client.diagnostics(uri);
    assert_eq!(published["version"], 1);
    assert_eq!(published["diagnostics"][0]["code"], "E0065");
    client.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": uri } }),
    );
    assert_eq!(
        client.diagnostics(uri),
        json!({ "uri": uri, "diagnostics": [] })
    );
    assert!(client.quiet());
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

/// The demo project of decision 0028 (`examples/shapes_demo`) below `root`, on disk.
fn shapes_demo(root: &TempDir) -> PathBuf {
    write(root, "demo/project.bs", PROJECT);
    write(
        root,
        "demo/src/census.bs",
        "import shapes::Point;\n\nexport function count() ~> I32 {\n    Point::fields()\n}\n",
    );
    write(
        root,
        "demo/src/derive.bs",
        "export function add_tag(T: Type) ~> Unit {\n    inject(`{ tag: I32; }`);\n}\n\n\
         export function add_fields(T: Type) ~> Unit {\n    \
         inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);\n}\n",
    );
    write(
        root,
        "demo/src/shapes.bs",
        "import census::count;\nimport derive::add_fields;\nimport derive::add_tag;\n\n\
         init {\n    on_class_complete(add_tag);\n    on_class_complete(add_fields);\n}\n\n\
         export class Point {\n    x: I32;\n    y: I32;\n}\n",
    );
    write(
        root,
        "demo/src/main.bs",
        "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::fields()\n}\n",
    )
}

/// The parameters of a request at `line` and `character` of the document `uri`.
fn at(uri: &str, line: u32, character: u32) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
    })
}

#[test]
fn hover_and_definition_answer_across_files_and_into_injected_code() {
    let root = TempDir::new().unwrap();
    let main = shapes_demo(&root);
    let main_uri = file_uri(&main);
    let derive_uri = file_uri(&root.path().join("demo/src/derive.bs"));
    let shapes_uri = file_uri(&root.path().join("demo/src/shapes.bs"));
    let mut client = Client::initialized(&json!({}));
    client.open(&main, &std::fs::read_to_string(&main).unwrap(), 1);

    // `fields` in `Point::fields()`, injected by a hook.
    let hover = client.request("textDocument/hover", at(&main_uri, 3, 12));
    assert_eq!(
        hover.response_result.unwrap(),
        json!({
            "contents": {
                "kind": "markdown",
                "value": format!(
                    "```backseat\nfunction fields() ~> I32\n```\nstatic function of \
                     `shapes::Point`, injected by `shapes::Point::hook@7:5` \
                     (`derive::add_fields`) at [src/derive.bs:6:5]({derive_uri}#L6,5)\n"
                ),
            },
            "range": range((3, 11), (3, 17)),
        })
    );
    let definition = client.request("textDocument/definition", at(&main_uri, 3, 12));
    assert_eq!(
        definition.response_result.unwrap(),
        json!({ "uri": derive_uri, "range": range((5, 23), (5, 29)) })
    );
    // `Point` leads through the import to the class; `shapes` to the start of its file.
    let definition = client.request("textDocument/definition", at(&main_uri, 3, 5));
    assert_eq!(
        definition.response_result.unwrap(),
        json!({ "uri": shapes_uri, "range": range((9, 13), (9, 18)) })
    );
    let definition = client.request("textDocument/definition", at(&main_uri, 0, 8));
    assert_eq!(
        definition.response_result.unwrap(),
        json!({ "uri": shapes_uri, "range": range((0, 0), (0, 0)) })
    );
    // A keyword has neither.
    let hover = client.request("textDocument/hover", at(&main_uri, 2, 2));
    assert_eq!(hover.response_result.unwrap(), Value::Null);
    let definition = client.request("textDocument/definition", at(&main_uri, 2, 2));
    assert_eq!(definition.response_result.unwrap(), Value::Null);
    // A document that is not open, and invalid parameters.
    let hover = client.request("textDocument/hover", at(&derive_uri, 0, 0));
    assert_eq!(hover.response_result.unwrap(), Value::Null);
    let invalid = client.request("textDocument/definition", json!({ "position": 1 }));
    assert_eq!(
        invalid.response_result.unwrap_err().code,
        ErrorCode::InvalidParams as i32
    );
    let invalid = client.request("textDocument/hover", json!({ "position": 1 }));
    assert_eq!(
        invalid.response_result.unwrap_err().code,
        ErrorCode::InvalidParams as i32
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn a_hover_during_an_analysis_is_answered_after_it_from_the_new_version() {
    let root = TempDir::new().unwrap();
    let main = shapes_demo(&root);
    let main_uri = file_uri(&main);
    let mut client = Client::initialized(&json!({}));
    client.hooks.pause_at(PausePoint::BeforeAnalysis);
    client.open(&main, &std::fs::read_to_string(&main).unwrap(), 1);
    assert!(client.hooks.wait_until_paused(TIMEOUT));
    // The request waits for the paused analysis; an edit cancels it, and the next analysis
    // answers from the new text.
    let id = client.send_request("textDocument/hover", at(&main_uri, 3, 5));
    client.change(
        &main,
        "import shapes::Point;\n\nfunction main() ~> I32 {\n    census::count()\n}\n",
        2,
    );
    client.hooks.pause_at(PausePoint::BeforeAnalysis);
    client.hooks.resume();
    assert!(client.hooks.wait_until_paused(TIMEOUT));
    // While the new analysis is paused, the request is not answered.
    while let Ok(message) = client
        .connection
        .receiver
        .recv_timeout(Duration::from_millis(300))
    {
        assert!(!matches!(&message, Message::Response(response) if response.id == id));
        client.stash.push_back(message);
    }
    client.hooks.resume();
    let hover = client.response(&id).response_result.unwrap();
    assert_eq!(
        hover["contents"]["value"],
        "```backseat\nmodule census\n```\n[src/census.bs](".to_owned()
            + &file_uri(&root.path().join("demo/src/census.bs"))
            + ")\n"
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

#[test]
fn an_untitled_document_answers_with_its_own_uri() {
    let mut client = Client::initialized(&json!({}));
    let uri = "untitled:Untitled-1";
    client.open_uri(
        uri,
        "function main() ~> I32 {\n    helper()\n}\n\nfunction helper() ~> I32 { 1 }\n",
        1,
    );
    let hover = client.request("textDocument/hover", at(uri, 1, 6));
    assert_eq!(
        hover.response_result.unwrap()["contents"]["value"],
        "```backseat\nfunction helper() ~> I32\n```\n\
         [untitled:Untitled-1:5:10](untitled:Untitled-1#L5,10)\n"
    );
    let definition = client.request("textDocument/definition", at(uri, 1, 6));
    assert_eq!(
        definition.response_result.unwrap(),
        json!({ "uri": uri, "range": range((4, 9), (4, 15)) })
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}

/// Requests the code actions of `path` at `range` with the kinds `only`, if given.
fn code_actions(client: &mut Client, path: &Path, range: &Value, only: Option<&[&str]>) -> Value {
    let mut context = json!({ "diagnostics": [] });
    if let Some(only) = only {
        context["only"] = json!(only);
    }
    let response = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": file_uri(path) },
            "range": range,
            "context": context,
        }),
    );
    response.response_result.unwrap()
}

#[test]
fn code_actions_offer_the_quick_fixes_that_add_imports() {
    let root = demo();
    let point = "export class Point {\n    x: I32;\n}\n";
    write(&root, "demo/src/shapes.bs", point);
    let census_text = "export function count() ~> I32 {\n    Point::fields()\n}\n\nfunction \
                       twice() ~> I32 {\n    Point::fields()\n}\n";
    let census = write(&root, "demo/src/census.bs", census_text);
    let census_uri = file_uri(&census);
    let mut client = Client::initialized(&json!({}));
    client.open(&census, census_text, 4);
    // The syntax diagnostics, then the full set with both `E0006` (unknown type `Point`).
    client.diagnostics(&census_uri);
    let published = client.diagnostics(&census_uri);
    let first = published["diagnostics"][0].clone();
    assert_eq!(first["code"], "E0006");
    let fix = |diagnostics: Value, version: i32| {
        json!([{
            "title": "import `Point` from `shapes`",
            "kind": "quickfix",
            "diagnostics": diagnostics,
            "isPreferred": false,
            "edit": { "documentChanges": [{
                "textDocument": { "uri": census_uri, "version": version },
                "edits": [{ "range": range((0, 0), (0, 0)), "newText": "import shapes::Point;\n\n" }],
            }] },
        }])
    };

    // At the cursor on `Point` (2:5), with the published diagnostic.
    let at = range((1, 6), (1, 6));
    assert_eq!(
        code_actions(&mut client, &census, &at, None),
        fix(json!([first]), 4)
    );
    assert_eq!(
        code_actions(&mut client, &census, &at, Some(&["quickfix"])),
        fix(json!([first]), 4)
    );
    // Over the whole file: one action for both diagnostics (owner answer 2 on #411).
    assert_eq!(
        code_actions(&mut client, &census, &range((0, 0), (7, 0)), None),
        fix(published["diagnostics"].clone(), 4)
    );
    // Not at a diagnostic, or not the kind asked for.
    assert_eq!(
        code_actions(&mut client, &census, &range((0, 0), (0, 3)), None),
        json!([])
    );
    assert_eq!(
        code_actions(&mut client, &census, &at, Some(&["refactor"])),
        json!([])
    );

    // After a change, the answer comes from the new analysis, with its version.
    let changed = format!("\n{census_text}");
    client.change(&census, &changed, 5);
    let actions = code_actions(&mut client, &census, &range((2, 6), (2, 6)), None);
    assert_eq!(
        actions[0]["edit"]["documentChanges"][0]["textDocument"]["version"],
        5
    );
    assert_eq!(
        actions[0]["diagnostics"][0]["range"]["start"],
        json!({ "line": 2, "character": 4 })
    );

    // A document that is not open has no actions; one without an analyzed project gets `null`.
    let main = root.path().join("demo/src/main.bs");
    assert_eq!(
        code_actions(&mut client, &main, &range((0, 0), (0, 0)), None),
        json!([])
    );
    let notes = write(&root, "demo/notes.bs", "function f() {}\n");
    client.open(&notes, "function f() {}\n", 1);
    assert_eq!(
        code_actions(&mut client, &notes, &range((0, 0), (0, 0)), None),
        Value::Null
    );
    // Invalid parameters.
    let response = client.request("textDocument/codeAction", json!({ "range": 1 }));
    assert_eq!(
        response.response_result.err().map(|error| error.code),
        Some(ErrorCode::InvalidParams as i32)
    );
    assert_eq!(client.shutdown_and_exit(), ExitStatus::Success);
}
