//! In-process tests of the language server: a client talks to the server
//! over an in-memory connection (`Connection::memory()`), with the server's
//! main loop on its own thread.
#![cfg(test)]

use std::thread::JoinHandle;
use std::time::Duration;

use backseat_lsp::{ExitStatus, ServerError, run};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use serde_json::{Value, json};

/// The longest time the client waits for a message from the server.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The URI of the document used by most tests.
const URI: &str = "file:///project/answer.bs";

/// A valid document with two functions: the reference program `examples/answer.bs`.
const VALID: &str = include_str!("../../../examples/answer.bs");

/// The reference program of Milestone 3a.1, `examples/hi.bs` (decision
/// 0017, #244): an extern declaration and a function with an unsafe block.
const FIRST_OUTPUT: &str = "unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
";

/// A document whose function body is not closed.
const UNCLOSED: &str = "function answer() ~> I32 {\n    42\n";

/// The client side of a connection to a server running on its own thread.
struct Client {
    /// The client's end of the connection.
    connection: Connection,
    /// The server's main loop.
    server: JoinHandle<Result<ExitStatus, ServerError>>,
    /// The ID of the next request.
    next_id: i32,
}

impl Client {
    /// Starts a server without initializing it.
    fn start() -> Self {
        let (server, client) = Connection::memory();
        Self {
            connection: client,
            server: std::thread::spawn(move || run(&server)),
            next_id: 1,
        }
    }

    /// Starts a server and initializes it with the client capabilities
    /// `capabilities`; returns the client and the `initialize` result.
    fn initialized_with(capabilities: &Value) -> (Self, Value) {
        let mut client = Self::start();
        let response = client.request("initialize", json!({ "capabilities": capabilities }));
        let result = response.response_result.expect("initialize should succeed");
        client.notify("initialized", json!({}));
        (client, result)
    }

    /// Starts a server and initializes it with the position encodings
    /// `encodings` (or none if `None`).
    fn initialized(encodings: Option<&[&str]>) -> Self {
        let capabilities = encodings.map_or_else(
            || json!({}),
            |encodings| json!({ "general": { "positionEncodings": encodings } }),
        );
        Self::initialized_with(&capabilities).0
    }

    /// Sends a request and returns the server's response to it.
    fn request(&mut self, method: &str, params: Value) -> Response {
        let id = RequestId::from(self.next_id);
        self.next_id += 1;
        self.send(Request::new(id.clone(), method.to_owned(), params).into());
        let message = self.recv();
        let Message::Response(response) = message else {
            panic!("expected a response to `{method}`, got {message:?}");
        };
        assert_eq!(response.id, id, "response to another request");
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

    /// Receives the next message from the server.
    fn recv(&self) -> Message {
        self.connection
            .receiver
            .recv_timeout(TIMEOUT)
            .expect("the server should send a message")
    }

    /// Receives the next message, which must be the notification `method`,
    /// and returns its parameters.
    fn recv_notification(&self, method: &str) -> Value {
        let message = self.recv();
        match message {
            Message::Notification(notification) if notification.method == method => {
                notification.params
            }
            Message::Request(_) | Message::Response(_) | Message::Notification(_) => {
                panic!("expected `{method}`, got {message:?}")
            }
        }
    }

    /// Receives the next published diagnostics.
    fn diagnostics(&self) -> Value {
        self.recv_notification("textDocument/publishDiagnostics")
    }

    /// Receives the next `window/logMessage` and returns its message.
    fn log_message(&self) -> String {
        let params = self.recv_notification("window/logMessage");
        assert_eq!(params["type"], 1, "log messages have type error");
        params["message"].as_str().unwrap().to_owned()
    }

    /// Opens the document `uri` with `text` at `version`.
    fn open(&self, uri: &str, text: &str, version: i32) {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": { "uri": uri, "languageId": "backseat", "version": version, "text": text }
            }),
        );
    }

    /// Replaces the full text of the document `uri` with `text` at `version`.
    fn change(&self, uri: &str, text: &str, version: i32) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }]
            }),
        );
    }

    /// Closes the document `uri`.
    fn close(&self, uri: &str) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        );
    }

    /// Requests the document symbols of `uri`.
    fn document_symbols(&mut self, uri: &str) -> Response {
        self.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
        )
    }

    /// Requests the formatting of `uri` with the formatting options
    /// `options`.
    fn format_with(&mut self, uri: &str, options: &Value) -> Response {
        self.request(
            "textDocument/formatting",
            json!({ "textDocument": { "uri": uri }, "options": options }),
        )
    }

    /// Requests the formatting of `uri` with VS Code's default options.
    fn format(&mut self, uri: &str) -> Response {
        self.format_with(uri, &json!({ "tabSize": 4, "insertSpaces": true }))
    }

    /// Sends `exit` and returns how the server ended. No message may be
    /// left unread.
    fn exit(self) -> Result<ExitStatus, ServerError> {
        self.notify("exit", Value::Null);
        let result = self.server.join().unwrap();
        assert!(
            self.connection.receiver.try_recv().is_err(),
            "unread message from the server"
        );
        result
    }

    /// Sends `shutdown` and `exit` and returns how the server ended.
    fn shutdown_and_exit(mut self) -> Result<ExitStatus, ServerError> {
        let response = self.request("shutdown", Value::Null);
        assert_eq!(response.response_result.unwrap(), Value::Null);
        self.exit()
    }
}

/// The JSON of an LSP range.
fn range(start: (u32, u32), end: (u32, u32)) -> Value {
    json!({
        "start": { "line": start.0, "character": start.1 },
        "end": { "line": end.0, "character": end.1 },
    })
}

/// The error code of `response`, which must be an error.
fn error_code(response: &Response) -> i32 {
    response
        .response_result
        .as_ref()
        .expect_err("an error response")
        .code
}

#[test]
fn initialize_announces_the_capabilities() {
    let (client, result) = Client::initialized_with(&json!({}));
    assert_eq!(
        result,
        json!({
            "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1 },
                "documentSymbolProvider": true,
                "documentFormattingProvider": true,
            },
            "serverInfo": { "name": "backseat", "version": env!("CARGO_PKG_VERSION") },
        })
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn position_encoding_is_negotiated_in_the_order_utf8_utf32_utf16() {
    let cases: [(&[&str], &str); 7] = [
        (&[], "utf-16"),
        (&["utf-16"], "utf-16"),
        (&["utf-16", "utf-32"], "utf-32"),
        (&["utf-32", "utf-16"], "utf-32"),
        (&["utf-16", "utf-32", "utf-8"], "utf-8"),
        (&["utf-8", "utf-16"], "utf-8"),
        (&["utf-7"], "utf-16"),
    ];
    for (offered, expected) in cases {
        let capabilities = json!({ "general": { "positionEncodings": offered } });
        let (client, result) = Client::initialized_with(&capabilities);
        assert_eq!(
            result["capabilities"]["positionEncoding"], expected,
            "offered: {offered:?}"
        );
        assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
    }
}

#[test]
fn syntax_error_is_published_and_cleared_by_a_fixing_edit_and_on_close() {
    let client = Client::initialized(None);
    client.open(URI, UNCLOSED, 1);
    let published = client.diagnostics();
    assert_eq!(published["uri"], URI);
    assert_eq!(published["version"], 1);
    assert_eq!(
        published["diagnostics"],
        json!([{
            "range": range((0, 25), (0, 26)),
            "severity": 1,
            "code": "E0022",
            "source": "backseat",
            "message": "unclosed `{`\nthis `{` is never closed\nhelp: add a `}` that closes the body",
        }])
    );

    client.change(URI, VALID, 2);
    assert_eq!(
        client.diagnostics(),
        json!({ "uri": URI, "version": 2, "diagnostics": [] })
    );

    client.change(URI, UNCLOSED, 3);
    let published = client.diagnostics();
    assert_eq!(published["version"], 3);
    assert_eq!(published["diagnostics"].as_array().unwrap().len(), 1);

    client.close(URI);
    assert_eq!(
        client.diagnostics(),
        json!({ "uri": URI, "diagnostics": [] })
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn positions_count_multi_byte_characters_in_the_negotiated_encoding() {
    // `ä` is 2 UTF-8 bytes and 1 UTF-16 unit, `😀` is 4 UTF-8 bytes and 2
    // UTF-16 units; each is one UTF-32 unit. The unclosed `{` follows the
    // comment on the same line, at byte 33, UTF-16 unit 30 and UTF-32
    // unit 29.
    let text = "/* ä😀 */ function f() ~> I32 { 42 ";
    let cases: [(&[&str], u32); 3] = [(&["utf-8"], 33), (&["utf-32"], 29), (&["utf-16"], 30)];
    for (offered, column) in cases {
        let client = Client::initialized(Some(offered));
        client.open(URI, text, 1);
        let published = client.diagnostics();
        assert_eq!(
            published["diagnostics"][0]["range"],
            range((0, column), (0, column + 1)),
            "offered: {offered:?}"
        );
        assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
    }
}

#[test]
fn a_lone_carriage_return_ends_a_line_as_in_lsp() {
    // The lone `\r` is a lexical error; the editor shows the text after it
    // on line 1, so the unclosed `{` there is reported on line 1.
    let text = "function\rf() ~> I32 { 42 ";
    let client = Client::initialized(Some(&["utf-8"]));
    client.open(URI, text, 1);
    let diagnostics = client.diagnostics()["diagnostics"].clone();
    let ranges: Vec<&Value> = diagnostics
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| &diagnostic["range"])
        .collect();
    assert_eq!(ranges, [&range((0, 8), (1, 0)), &range((1, 11), (1, 12))]);
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn document_symbols_are_the_functions_with_full_and_name_ranges() {
    let mut client = Client::initialized(Some(&["utf-16"]));
    // The comment is not part of the symbol's range.
    let text = format!("// The answer.\n{VALID}");
    client.open(URI, &text, 1);
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));

    let response = client.document_symbols(URI);
    assert_eq!(
        response.response_result.unwrap(),
        json!([
            {
                "name": "answer",
                "kind": 12,
                "range": range((1, 0), (3, 1)),
                "selectionRange": range((1, 9), (1, 15)),
            },
            {
                "name": "main",
                "kind": 12,
                "range": range((5, 0), (7, 1)),
                "selectionRange": range((5, 9), (5, 13)),
            },
        ])
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn extern_declarations_are_function_symbols_and_their_errors_are_published() {
    let mut client = Client::initialized(Some(&["utf-16"]));
    // Without `unsafe`, the extern declaration is a syntax error (`E0052`).
    let without_unsafe = FIRST_OUTPUT.strip_prefix("unsafe ").unwrap();
    client.open(URI, without_unsafe, 1);
    assert_eq!(
        client.diagnostics()["diagnostics"],
        json!([{
            "range": range((0, 0), (0, 6)),
            "severity": 1,
            "code": "E0052",
            "source": "backseat",
            "message": "extern functions must be declared `unsafe`\n\
                        not marked `unsafe`\n\
                        help: write `unsafe extern function putchar(…)`",
        }])
    );

    client.change(URI, FIRST_OUTPUT, 2);
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));
    let response = client.document_symbols(URI);
    // The extern declaration is a function from `unsafe` to `;`, without
    // child symbols for its parameter.
    assert_eq!(
        response.response_result.unwrap(),
        json!([
            {
                "name": "putchar",
                "kind": 12,
                "range": range((0, 0), (0, 46)),
                "selectionRange": range((0, 23), (0, 30)),
            },
            {
                "name": "main",
                "kind": 12,
                "range": range((2, 0), (9, 1)),
                "selectionRange": range((2, 9), (2, 13)),
            },
        ])
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn imports_are_not_symbols_and_exported_declarations_are() {
    let mut client = Client::initialized(Some(&["utf-16"]));
    let text = "import shapes::Point;\n\nexport function count() ~> I32 {\n    0\n}\n\n\
                export class Box {\n    p: shapes::Point;\n}\n";
    client.open("file:///demo/src/census.bs", text, 1);
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));
    let response = client.document_symbols("file:///demo/src/census.bs");
    // The ranges start at `export`; there is no marker for `export`.
    assert_eq!(
        response.response_result.unwrap(),
        json!([
            {
                "name": "count",
                "kind": 12,
                "range": range((2, 0), (4, 1)),
                "selectionRange": range((2, 16), (2, 21)),
            },
            {
                "name": "Box",
                "kind": 5,
                "range": range((6, 0), (8, 1)),
                "selectionRange": range((6, 13), (6, 16)),
                "children": [{
                    "name": "p",
                    "kind": 8,
                    "range": range((7, 4), (7, 21)),
                    "selectionRange": range((7, 4), (7, 5)),
                }],
            },
        ])
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn a_document_named_project_bs_is_a_project_file() {
    let mut client = Client::initialized(Some(&["utf-16"]));
    let uri = "file:///demo/project.bs";
    client.open(uri, "// The demo.\nproject  shapes_demo ;\n", 1);
    // The diagnostics are those of the project-file entry: none.
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));
    // The `project` declaration is not a symbol.
    let response = client.document_symbols(uri);
    assert_eq!(response.response_result.unwrap(), json!([]));
    // It is formatted with the project-file entry.
    let response = client.format(uri);
    assert_eq!(
        response.response_result.unwrap(),
        json!([{
            "range": range((0, 0), (2, 0)),
            "newText": "// The demo.\nproject shapes_demo;\n",
        }])
    );
    // A function is `E0063` in a project file.
    client.change(
        uri,
        "project shapes_demo;\nfunction main() ~> I32 { 0 }\n",
        2,
    );
    let diagnostics = client.diagnostics()["diagnostics"].clone();
    assert_eq!(diagnostics.as_array().unwrap().len(), 1, "{diagnostics}");
    assert_eq!(diagnostics[0]["code"], "E0063");
    assert_eq!(
        diagnostics[0]["message"],
        "the project file contains only the `project` declaration\n\
         not part of the `project` declaration"
    );
    assert_eq!(diagnostics[0]["range"], range((1, 0), (1, 8)));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn a_project_bs_below_the_sources_of_a_project_is_a_module() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("project.bs"), "project root;\n").unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let uri = format!("file://{}/src/project.bs", root.display());
    let mut client = Client::initialized(Some(&["utf-16"]));
    // As a module, the `project` declaration is `E0063` and a function is
    // a symbol (record 0028, Q3).
    let text = "project root;\n\nfunction helper() ~> I32 {\n    0\n}\n";
    client.open(&uri, text, 1);
    let diagnostics = client.diagnostics()["diagnostics"].clone();
    assert_eq!(diagnostics.as_array().unwrap().len(), 1, "{diagnostics}");
    assert_eq!(diagnostics[0]["code"], "E0063");
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("a `project` declaration is only allowed in `project.bs`"),
        "{diagnostics}"
    );
    let response = client.document_symbols(&uri);
    let symbols = response.response_result.unwrap();
    assert_eq!(symbols[0]["name"], "helper", "{symbols}");
    // The project's own file is a project file.
    let project_uri = format!("file://{}/project.bs", root.display());
    client.open(&project_uri, "project root;\n", 1);
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

/// The reference program of Milestone 3b, `examples/reflect.bs`: a class
/// with two fields and a compile-time block that injects a static function.
const REFLECT: &str = include_str!("../../../examples/reflect.bs");

#[test]
fn classes_are_hierarchical_symbols_with_their_members_as_children() {
    let mut client = Client::initialized(Some(&["utf-16"]));
    client.open(URI, REFLECT, 1);
    assert_eq!(client.diagnostics()["diagnostics"], json!([]));

    // `Point` (Class, 5) has the fields `x` and `y` (Field, 8) as children;
    // the compile-time block and the injected `seen` are not symbols.
    let response = client.document_symbols(URI);
    assert_eq!(
        response.response_result.unwrap(),
        json!([
            {
                "name": "Point",
                "kind": 5,
                "range": range((0, 0), (12, 1)),
                "selectionRange": range((0, 6), (0, 11)),
                "children": [
                    {
                        "name": "x",
                        "kind": 8,
                        "range": range((1, 4), (1, 11)),
                        "selectionRange": range((1, 4), (1, 5)),
                    },
                    {
                        "name": "y",
                        "kind": 8,
                        "range": range((11, 4), (11, 11)),
                        "selectionRange": range((11, 4), (11, 5)),
                    },
                ],
            },
            {
                "name": "main",
                "kind": 12,
                "range": range((14, 0), (16, 1)),
                "selectionRange": range((14, 9), (14, 13)),
            },
        ])
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn class_symbols_have_positions_in_the_negotiated_encoding() {
    // `ö` and `ß` take one UTF-16 code unit and two UTF-8 bytes each; `ä`
    // too. A static function is a child of kind Function (12).
    let text = "class Größe {\n    /* ä */ höhe: I32;\n    function f() ~> I32 { 0 }\n}\n";
    for (encoding, name_end, field_start, field_name_end, field_end) in
        [("utf-16", 11, 12, 16, 22), ("utf-8", 13, 13, 18, 24)]
    {
        let mut client = Client::initialized(Some(&[encoding]));
        client.open(URI, text, 1);
        assert_eq!(client.diagnostics()["diagnostics"], json!([]));
        let response = client.document_symbols(URI);
        assert_eq!(
            response.response_result.unwrap(),
            json!([{
                "name": "Größe",
                "kind": 5,
                "range": range((0, 0), (3, 1)),
                "selectionRange": range((0, 6), (0, name_end)),
                "children": [
                    {
                        "name": "höhe",
                        "kind": 8,
                        "range": range((1, field_start), (1, field_end)),
                        "selectionRange": range((1, field_start), (1, field_name_end)),
                    },
                    {
                        "name": "f",
                        "kind": 12,
                        "range": range((2, 4), (2, 29)),
                        "selectionRange": range((2, 13), (2, 14)),
                    },
                ],
            }]),
            "{encoding}"
        );
        assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
    }
}

#[test]
fn document_symbols_of_a_document_that_is_not_open_are_empty() {
    let mut client = Client::initialized(None);
    let response = client.document_symbols(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    // Also after the document was closed.
    client.open(URI, VALID, 1);
    client.diagnostics();
    client.close(URI);
    client.diagnostics();
    let response = client.document_symbols(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn formatting_replaces_the_whole_document_with_ranges_in_the_negotiated_encoding() {
    // The last line ends with `ä😀`: 6 UTF-8 bytes, 3 UTF-16 units and 2
    // UTF-32 units, so the end of the document differs per encoding.
    let text = "function answer()~>I32{42}\n// ä😀";
    let formatted = "function answer() ~> I32 {\n    42\n}\n// ä😀\n";
    let cases: [(&[&str], u32); 3] = [(&["utf-8"], 9), (&["utf-16"], 6), (&["utf-32"], 5)];
    for (offered, end) in cases {
        let mut client = Client::initialized(Some(offered));
        client.open(URI, text, 1);
        client.diagnostics();
        let response = client.format(URI);
        assert_eq!(
            response.response_result.unwrap(),
            json!([{ "range": range((0, 0), (1, end)), "newText": formatted }]),
            "offered: {offered:?}"
        );
        assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
    }
}

#[test]
fn formatting_the_compressed_first_output_program_yields_the_reference_program() {
    let mut client = Client::initialized(None);
    let compressed = "unsafe extern function putchar(c:I32)~>I32;function main()~>I32{\
                      unsafe{putchar(72);putchar(105);putchar(10);0}}";
    client.open(URI, compressed, 1);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(
        response.response_result.unwrap(),
        json!([{ "range": range((0, 0), (0, 111)), "newText": FIRST_OUTPUT }])
    );
    // Formatting does not change the document: the editor sends the new
    // text as a change, after which the document is formatted.
    let response = client.format(URI);
    assert_eq!(
        response.response_result.unwrap().as_array().unwrap().len(),
        1
    );
    client.change(URI, FIRST_OUTPUT, 2);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn formatting_a_formatted_document_yields_no_edit() {
    let mut client = Client::initialized(None);
    client.open(URI, VALID, 1);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn formatting_keeps_the_verbatim_regions_of_a_document_with_syntax_errors() {
    let mut client = Client::initialized(None);
    // The unclosed function is kept as written up to the end of the file.
    client.open(URI, UNCLOSED, 1);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));

    // The erroneous first function is kept, the second one is formatted.
    let text = "function   broken( ) {  1 }\nfunction answer()~>I32{42}";
    client.change(URI, text, 2);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(
        response.response_result.unwrap(),
        json!([{
            "range": range((0, 0), (1, 26)),
            "newText": "function   broken( ) {  1 }\nfunction answer() ~> I32 {\n    42\n}\n",
        }])
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn formatting_options_are_ignored() {
    let mut client = Client::initialized(None);
    client.open(URI, "function answer()~>I32{42}", 1);
    client.diagnostics();
    let options = json!({
        "tabSize": 2,
        "insertSpaces": false,
        "trimTrailingWhitespace": false,
        "insertFinalNewline": false,
    });
    let response = client.format_with(URI, &options);
    assert_eq!(
        response.response_result.unwrap()[0]["newText"],
        "function answer() ~> I32 {\n    42\n}\n"
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn formatting_a_document_that_is_not_open_yields_no_edit() {
    let mut client = Client::initialized(None);
    let response = client.format(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    // Also after the document was closed.
    client.open(URI, "function answer()~>I32{42}", 1);
    client.diagnostics();
    client.close(URI);
    client.diagnostics();
    let response = client.format(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn rejected_document_notifications_are_logged_to_the_client() {
    let client = Client::initialized(None);
    client.open(URI, VALID, 5);
    client.diagnostics();

    client.open(URI, UNCLOSED, 6);
    assert!(client.log_message().contains("is already open"));

    client.change(URI, UNCLOSED, 5);
    assert!(client.log_message().contains("cannot change to version 5"));

    let other = "file:///project/other.bs";
    client.change(other, VALID, 1);
    assert!(client.log_message().contains("is not open"));
    client.close(other);
    assert!(client.log_message().contains("is not open"));

    // The document is unchanged: a valid change is still accepted.
    client.change(URI, UNCLOSED, 6);
    assert_eq!(client.diagnostics()["version"], 6);
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn incremental_changes_and_invalid_parameters_are_logged_and_ignored() {
    let mut client = Client::initialized(None);
    client.open(URI, VALID, 1);
    client.diagnostics();

    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": URI, "version": 2 },
            "contentChanges": [{ "range": range((0, 0), (0, 1)), "text": "x" }]
        }),
    );
    assert!(
        client
            .log_message()
            .contains("full document synchronization")
    );

    for method in [
        "textDocument/didOpen",
        "textDocument/didChange",
        "textDocument/didClose",
    ] {
        client.notify(method, json!({ "textDocument": 3 }));
        let message = client.log_message();
        assert!(message.contains(method), "{message}");
        assert!(message.contains("invalid parameters"), "{message}");
    }

    for method in ["textDocument/documentSymbol", "textDocument/formatting"] {
        let response = client.request(method, json!({}));
        assert_eq!(error_code(&response), ErrorCode::InvalidParams as i32);
    }

    // The document still has its first text.
    let response = client.document_symbols(URI);
    assert_eq!(
        response.response_result.unwrap().as_array().unwrap().len(),
        2
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn unknown_requests_are_answered_with_method_not_found() {
    let mut client = Client::initialized(None);
    let response = client.request("textDocument/hover", json!({}));
    assert_eq!(error_code(&response), ErrorCode::MethodNotFound as i32);
    // Unknown notifications and cancellations are ignored.
    client.notify("$/cancelRequest", json!({ "id": 1 }));
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": {} }),
    );
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn requests_before_initialize_are_rejected() {
    let mut client = Client::start();
    let response = client.document_symbols(URI);
    assert_eq!(
        error_code(&response),
        ErrorCode::ServerNotInitialized as i32
    );
    // Notifications before `initialize` are dropped.
    client.open(URI, UNCLOSED, 1);
    let response = client.request("initialize", json!({ "capabilities": {} }));
    assert!(response.response_result.is_ok());
    // The notification was dropped, so the document is not open.
    let response = client.document_symbols(URI);
    assert_eq!(response.response_result.unwrap(), json!([]));
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn invalid_initialize_parameters_are_rejected() {
    let mut client = Client::start();
    let response = client.request("initialize", json!({ "capabilities": 1 }));
    assert_eq!(error_code(&response), ErrorCode::InvalidParams as i32);
    // The server is still waiting for a valid `initialize`.
    let response = client.request("initialize", json!({ "capabilities": {} }));
    assert!(response.response_result.is_ok());
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn a_second_initialize_is_an_invalid_request() {
    let mut client = Client::initialized(None);
    let response = client.request("initialize", json!({ "capabilities": {} }));
    assert_eq!(error_code(&response), ErrorCode::InvalidRequest as i32);
    assert_eq!(client.shutdown_and_exit().unwrap(), ExitStatus::Success);
}

#[test]
fn after_shutdown_requests_are_invalid_and_notifications_are_dropped() {
    let mut client = Client::initialized(None);
    let response = client.request("shutdown", Value::Null);
    assert_eq!(response.response_result.unwrap(), Value::Null);
    let response = client.document_symbols(URI);
    assert_eq!(error_code(&response), ErrorCode::InvalidRequest as i32);
    client.open(URI, UNCLOSED, 1);
    // Responses from the client are ignored.
    client.send(Response::new_ok(RequestId::from(99), ()).into());
    assert_eq!(client.exit().unwrap(), ExitStatus::Success);
}

#[test]
fn exit_without_shutdown_fails() {
    let client = Client::initialized(None);
    assert_eq!(client.exit().unwrap(), ExitStatus::Failure);
}

#[test]
fn exit_before_initialize_fails() {
    let client = Client::start();
    assert_eq!(client.exit().unwrap(), ExitStatus::Failure);
}

#[test]
fn closing_the_connection_without_exit_is_an_error() {
    let client = Client::initialized(None);
    drop(client.connection);
    let error = client.server.join().unwrap().unwrap_err();
    assert!(matches!(error, ServerError::Disconnected));
    assert_eq!(
        error.to_string(),
        "the connection to the client was closed without an `exit` notification"
    );
}

#[test]
fn a_closed_client_receiver_stops_the_server() {
    let (server, client) = Connection::memory();
    let Connection { sender, receiver } = client;
    drop(receiver);
    let server = std::thread::spawn(move || run(&server));
    let initialize = Request::new(
        RequestId::from(1),
        "initialize".to_owned(),
        json!({ "capabilities": {} }),
    );
    sender.send(initialize.into()).unwrap();
    let error = server.join().unwrap().unwrap_err();
    assert!(matches!(error, ServerError::Disconnected));
}
