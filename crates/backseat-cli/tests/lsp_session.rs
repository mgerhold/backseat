//! Scripted sessions with `backseat lsp` (validation of Milestone 3c.3, #414): the checks of the
//! editor that the milestone's validation would otherwise do by hand in VS Code, played by a
//! client that runs the built executable, speaks the Language Server Protocol with it over its
//! stdin and stdout, and checks the answers and the notifications (owner answer of 2026-12-27 on
//! #414; decision 0028-ide-semantic-services, §16 and Examples).
//!
//! Each session works on a copy of an example of the repository in a fresh temporary directory:
//! the reference program `examples/shapes_demo` (decision 0024-milestone-3c-plan, §14) and the
//! single file `examples/hi.bs`. The sessions cover semantic diagnostics in files that are not
//! open, an edit during a long analysis, a denied compile-time read of a variable that is set in
//! the server's environment, hover and go-to-definition across files and into code that hooks
//! injected, the import quick fix, the requests of Build and Run with the `backseat run` they lead
//! to, and documents outside `src/` and without a file. What the editor does with the answers
//! (rendering, the light bulb, the terminal) is not checked here.
//!
//! The validation of Milestone 4 (#502) adds sessions on the reference program
//! `examples/operators` (decision 0031-milestone-4-plan, §15) as a project: hover and
//! go-to-definition on operator uses and imports, on `core`'s operators, on bound names, on the
//! transformer reference and on attribute paths; document symbols of operator and precedence
//! declarations; diagnostics of expanded code, operator sets and marked names with their related
//! information; the quick fixes of an inactive operator and of an attribute after `export`; and
//! formatting with the project's operator sets.
//!
//! Building in the Build and Run session needs `clang` and `ld.lld` on `PATH` and
//! `BACKSEAT_MUSL_DIR`, as provided by the Nix dev shell.
#![cfg(test)]

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

/// The longest time the client waits for a message of the server. Analyses of the coverage
/// build are several times slower than those of the test build.
const TIMEOUT: Duration = Duration::from_secs(120);

/// How long the server must stay silent for [`Session::quiet`].
const QUIET: Duration = Duration::from_millis(500);

/// The repository's directory of examples.
const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

/// A `backseat lsp` process with an initialized connection.
struct Session {
    /// The process.
    child: Child,
    /// Its stdin; `None` once closed.
    stdin: Option<ChildStdin>,
    /// The messages that the reader thread received from the process's stdout.
    messages: Receiver<Value>,
    /// Messages received but not yet taken, in arrival order.
    stash: VecDeque<Value>,
    /// The ID of the next request.
    next_id: i64,
}

impl Session {
    /// Starts `backseat lsp` with the extra environment variables `environment` and initializes
    /// it with the client capabilities `capabilities`.
    fn start(environment: &[(&str, &str)], capabilities: &Value) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_backseat"))
            .arg("lsp")
            .envs(environment.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the backseat executable should start");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            let mut stdout = stdout;
            while let Some(message) = read_message(&mut stdout) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let mut session = Self {
            child,
            stdin,
            messages,
            stash: VecDeque::new(),
            next_id: 1,
        };
        let initialize = session.request("initialize", json!({ "capabilities": capabilities }));
        assert!(initialize.get("result").is_some(), "{initialize}");
        session.notify("initialized", json!({}));
        session
    }

    /// Sends the message `message`.
    fn send(&mut self, message: &Value) {
        let content = message.to_string();
        let stdin = self.stdin.as_mut().unwrap();
        write!(stdin, "Content-Length: {}\r\n\r\n{content}", content.len()).unwrap();
        stdin.flush().unwrap();
    }

    /// Sends the notification `method` with `params`.
    fn notify(&mut self, method: &str, params: Value) {
        let mut message = json!({ "jsonrpc": "2.0", "method": method });
        message["params"] = params;
        self.send(&message);
    }

    /// Receives the next message from the server.
    fn receive(&self) -> Value {
        self.messages
            .recv_timeout(TIMEOUT)
            .expect("the server should send a message in time")
    }

    /// Takes the first message, stashed or new, for which `wanted` holds; the messages before
    /// it stay stashed.
    fn take(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        if let Some(index) = self.stash.iter().position(&wanted) {
            return self.stash.remove(index).unwrap();
        }
        loop {
            let message = self.receive();
            if wanted(&message) {
                return message;
            }
            self.stash.push_back(message);
        }
    }

    /// Sends the request `method` with `params` and returns the whole response.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        message["params"] = params;
        self.send(&message);
        self.take(|message| message["id"] == id && message.get("method").is_none())
    }

    /// Sends the request `method` with `params` and returns its result.
    fn result(&mut self, method: &str, params: Value) -> Value {
        let response = self.request(method, params);
        response
            .get("result")
            .cloned()
            .unwrap_or_else(|| panic!("{method} failed: {response}"))
    }

    /// The parameters of the next `textDocument/publishDiagnostics` for `uri`.
    fn diagnostics(&mut self, uri: &str) -> Value {
        let message = self.take(|message| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri
        });
        message["params"].clone()
    }

    /// The parameters of the next publication for `uri` that has the version `version` and
    /// at least one diagnostic, together with every publication for `uri` before it.
    fn diagnostics_until_some(&mut self, uri: &str, version: i64) -> Vec<Value> {
        let mut publications = Vec::new();
        loop {
            let published = self.diagnostics(uri);
            let done = published["version"] == version
                && published["diagnostics"]
                    .as_array()
                    .is_some_and(|list| !list.is_empty());
            publications.push(published);
            if done {
                return publications;
            }
        }
    }

    /// Whether nothing is stashed and the server sends nothing for a while.
    fn quiet(&mut self) -> bool {
        if !self.stash.is_empty() {
            return false;
        }
        match self.messages.recv_timeout(QUIET) {
            Ok(message) => {
                self.stash.push_back(message);
                false
            }
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => panic!("the server closed its stdout"),
        }
    }

    /// Opens the file `path` with its text on disk as version `version`.
    fn open(&mut self, path: &Path, version: i64) -> String {
        let text = std::fs::read_to_string(path).unwrap();
        self.open_uri(&uri(path), &text, version);
        text
    }

    /// Opens the document `uri` with `text` as version `version`.
    fn open_uri(&mut self, uri: &str, text: &str, version: i64) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": uri, "languageId": "backseat", "version": version, "text": text,
            } }),
        );
    }

    /// Replaces the text of the open document `path` with `text` as version `version`.
    fn change(&mut self, path: &Path, text: &str, version: i64) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri(path), "version": version },
                "contentChanges": [{ "text": text }],
            }),
        );
    }

    /// Closes the open document `path`.
    fn close(&mut self, path: &Path) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri(path) } }),
        );
    }

    /// Reports the changes `changes` (path and LSP change type) of watched files.
    fn watched(&mut self, changes: &[(&Path, u8)]) {
        let changes: Vec<Value> = changes
            .iter()
            .map(|(path, kind)| json!({ "uri": uri(path), "type": kind }))
            .collect();
        self.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": changes }),
        );
    }

    /// Answers the server's `client/registerCapability` request for the file watchers.
    fn accept_registration(&mut self) {
        let request = self.take(|message| message["method"] == "client/registerCapability");
        assert_eq!(
            request["params"]["registrations"][0]["method"],
            "workspace/didChangeWatchedFiles"
        );
        self.send(&json!({ "jsonrpc": "2.0", "id": request["id"], "result": null }));
    }

    /// Shuts the server down, and checks that it exits with success and writes nothing to
    /// stderr.
    fn shutdown_and_exit(mut self) {
        let response = self.request("shutdown", Value::Null);
        assert_eq!(response["result"], Value::Null, "{response}");
        self.notify("exit", Value::Null);
        drop(self.stdin.take());
        let status = self.child.wait().unwrap();
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert_eq!(status.code(), Some(0));
        assert_eq!(stderr, "", "the server writes nothing to stderr");
    }
}

/// Reads one message from `stdout`; `None` at its end.
fn read_message(stdout: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut header = String::new();
        if stdout.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some(value) = header.strip_prefix("Content-Length: ") {
            length = value.parse::<usize>().ok();
        }
    }
    let mut content = vec![0; length?];
    stdout.read_exact(&mut content).ok()?;
    serde_json::from_slice(&content).ok()
}

/// The `file:` URI of `path`. The temporary directories of the tests need no percent-encoding.
fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// The JSON of an LSP range.
fn range(start: (u32, u32), end: (u32, u32)) -> Value {
    json!({
        "start": { "line": start.0, "character": start.1 },
        "end": { "line": end.0, "character": end.1 },
    })
}

/// The parameters of a request at `line` and `character` of the document `path`.
fn at(path: &Path, line: u32, character: u32) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "position": { "line": line, "character": character },
    })
}

/// The codes of the diagnostics of a publication.
fn codes(published: &Value) -> Vec<String> {
    published["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A copy of `examples/shapes_demo` in a fresh temporary directory, and the path of the copy.
fn shapes_demo() -> (TempDir, PathBuf) {
    let root = TempDir::new().unwrap();
    let directory = root.path().join("shapes_demo");
    let example = Path::new(EXAMPLES).join("shapes_demo");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::copy(example.join("project.bs"), directory.join("project.bs")).unwrap();
    for module in ["census", "derive", "main", "shapes"] {
        let file = format!("src/{module}.bs");
        std::fs::copy(example.join(&file), directory.join(&file)).unwrap();
    }
    (root, directory)
}

/// Writes `text` to the file `path`, creating its directory.
fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Takes the next publication of every file of the reference program in `directory` and checks
/// that each is an empty list.
fn expect_clean_reference_program(session: &mut Session, directory: &Path) {
    for file in [
        "project.bs",
        "src/census.bs",
        "src/derive.bs",
        "src/main.bs",
        "src/shapes.bs",
    ] {
        let published = session.diagnostics(&uri(&directory.join(file)));
        assert_eq!(published["diagnostics"], json!([]), "{file}: {published}");
    }
}

#[test]
fn hover_and_definition_answer_on_the_reference_program_and_into_hook_injected_members() {
    let (_root, directory) = shapes_demo();
    let main = directory.join("src/main.bs");
    let shapes = directory.join("src/shapes.bs");
    let derive = directory.join("src/derive.bs");
    let mut session = Session::start(&[], &json!({}));
    session.open(&main, 1);
    // The syntax diagnostics of `main.bs` at once, then the full set for every file of the
    // project: the reference program has no errors (decision 0028, "Opening a module").
    assert_eq!(
        session.diagnostics(&uri(&main)),
        json!({ "uri": uri(&main), "version": 1, "diagnostics": [] })
    );
    expect_clean_reference_program(&mut session, &directory);

    // `fields` in `Point::fields()`, a static function that the hook `add_fields` injected
    // (decision 0028, "Hover on a hook-injected member" and "Go-to-definition").
    assert_eq!(
        session.result("textDocument/hover", at(&main, 3, 12)),
        json!({
            "contents": {
                "kind": "markdown",
                "value": format!(
                    "```backseat\nfunction fields() ~> I32\n```\nstatic function of \
                     `shapes::Point`, injected by `shapes::Point::hook@7:5` \
                     (`derive::add_fields`) at [src/derive.bs:6:5]({}#L6,5)\n",
                    uri(&derive)
                ),
            },
            "range": range((3, 11), (3, 17)),
        })
    );
    assert_eq!(
        session.result("textDocument/definition", at(&main, 3, 12)),
        json!({ "uri": uri(&derive), "range": range((5, 23), (5, 29)) })
    );

    // `Point` in the import lists its members, `tag` and `fields` with the hooks that injected
    // them. `tag` cannot be named outside its literal in 3c (a field has no use site without
    // instances), so the member list is where its hover shows.
    let point_hover = format!(
        "```backseat\nexport class Point\n```\nin module `shapes`, \
         [src/shapes.bs:10:14]({}#L10,14)\n\n\
         - `x: I32`, written\n\
         - `y: I32`, written\n\
         - `tag: I32`, injected by `shapes::Point::hook@6:5` (`derive::add_tag`)\n\
         - `function fields() ~> I32`, injected by `shapes::Point::hook@7:5` \
         (`derive::add_fields`)\n",
        uri(&shapes)
    );
    let hover = session.result("textDocument/hover", at(&main, 0, 16));
    assert_eq!(hover["contents"]["value"], point_hover);
    assert_eq!(hover["range"], range((0, 15), (0, 20)));

    // `Point` in the body leads through the import to the class; the module segment `shapes`
    // to the start of its file.
    assert_eq!(
        session.result("textDocument/definition", at(&main, 3, 5)),
        json!({ "uri": uri(&shapes), "range": range((9, 13), (9, 18)) })
    );
    assert_eq!(
        session.result("textDocument/definition", at(&main, 0, 8)),
        json!({ "uri": uri(&shapes), "range": range((0, 0), (0, 0)) })
    );
    assert_eq!(
        session.result("textDocument/hover", at(&main, 0, 8))["contents"]["value"],
        format!(
            "```backseat\nmodule shapes\n```\n[src/shapes.bs]({})\n",
            uri(&shapes)
        )
    );

    // In `derive.bs`: `inject` is declared in `core`, so hover shows its declaration and doc
    // comment and the definition is in the virtual document; inside a token-sequence literal
    // there is neither (decision 0028 §8, "Nothing inside literals").
    session.open(&derive, 1);
    let hover = session.result("textDocument/hover", at(&derive, 1, 5));
    assert_eq!(
        hover["contents"]["value"],
        "```backseat\nexport function inject(tokens: TokenSequence) ~> Unit\n```\n\
         in module `core`, [<core>/core.bs:30:17](backseat-core:/core.bs#L30,17)\n\n\
         Injects the declarations of `tokens` at the position of the running compile-time \
         block or\nhook. Compile-time only.\n"
    );
    assert_eq!(
        session.result("textDocument/definition", at(&derive, 1, 5)),
        json!({ "uri": "backseat-core:/core.bs", "range": range((29, 16), (29, 22)) })
    );
    for (line, character) in [(1, 15), (5, 24)] {
        assert_eq!(
            session.result("textDocument/hover", at(&derive, line, character)),
            Value::Null
        );
        assert_eq!(
            session.result("textDocument/definition", at(&derive, line, character)),
            Value::Null
        );
    }
    session.shutdown_and_exit();
}

#[test]
fn semantic_diagnostics_are_published_for_files_that_are_not_open() {
    let (_root, directory) = shapes_demo();
    let main = directory.join("src/main.bs");
    let census = directory.join("src/census.bs");
    let mut session = Session::start(
        &[],
        &json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } }),
    );
    session.accept_registration();
    session.open(&main, 1);
    session.diagnostics(&uri(&main));
    expect_clean_reference_program(&mut session, &directory);

    // A call of an unknown function in `census.bs`, changed on disk while it is not open.
    write(
        &census,
        "import shapes::Point;\n\nexport function count() ~> I32 {\n    missing()\n}\n",
    );
    session.watched(&[(&census, 2)]);
    let published = session.diagnostics(&uri(&census));
    assert_eq!(codes(&published), ["E0005"], "{published}");
    assert_eq!(
        published.get("version"),
        None,
        "a file that is not open has no version"
    );
    assert_eq!(published["diagnostics"][0]["range"], range((3, 4), (3, 11)));

    // A new file created on disk with an error.
    let extra = directory.join("src/extra.bs");
    write(&extra, "function extra() ~> I32 {\n    unknown()\n}\n");
    session.watched(&[(&extra, 1)]);
    let published = session.diagnostics(&uri(&extra));
    assert_eq!(codes(&published), ["E0005"], "{published}");
    // The same analysis publishes the full set for every file again, `census.bs` included.
    assert_eq!(codes(&session.diagnostics(&uri(&census))), ["E0005"]);

    // Closing the last open document of the project clears its diagnostics.
    session.close(&main);
    for file in [&census, &extra] {
        let published = session.diagnostics(&uri(file));
        assert_eq!(published["diagnostics"], json!([]), "{published}");
    }
    session.shutdown_and_exit();
}

/// Functions whose call from a block takes far more than the step budget of 10 000 000 steps:
/// `f0` calls `f1` twice, `f1` calls `f2` twice, and so on, 2^31 calls in all. The test build
/// needs several seconds to exhaust the budget.
fn long_analysis() -> String {
    let mut text = String::from("import shapes::Point;\n\n");
    for level in 0..30 {
        let next = level + 1;
        writeln!(
            text,
            "function f{level}() ~> I32 {{\n    f{next}();\n    f{next}()\n}}\n"
        )
        .unwrap();
    }
    text.push_str(
        "function f30() ~> I32 {\n    1\n}\n\n\
         export function count() ~> I32 {\n    Point::fields()\n}\n\n\
         comptime {\n    f0();\n}\n",
    );
    text
}

#[test]
fn an_edit_during_a_long_analysis_cancels_it_and_the_new_version_is_published() {
    let (_root, directory) = shapes_demo();
    let census = directory.join("src/census.bs");
    write(&census, &long_analysis());
    let mut session = Session::start(&[], &json!({}));
    session.open(&census, 1);
    assert_eq!(session.diagnostics(&uri(&census))["version"], 1);
    // The server keeps answering while the block runs.
    let symbols = session.result(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": uri(&census) } }),
    );
    assert_eq!(symbols.as_array().map(Vec::len), Some(32), "{symbols}");
    // The edit removes the long block and calls an unknown function instead.
    session.change(
        &census,
        "import shapes::Point;\n\nexport function count() ~> I32 {\n    Point::fields()\n}\n\n\
         function broken() ~> I32 {\n    missing()\n}\n",
        2,
    );
    // The canceled analysis publishes nothing: no `E0042` (the step budget exhausted) for
    // version 1. The next analysis publishes the diagnostics of version 2.
    let publications = session.diagnostics_until_some(&uri(&census), 2);
    assert_eq!(
        publications
            .iter()
            .map(|published| (published["version"].clone(), codes(published)))
            .collect::<Vec<_>>(),
        [
            (json!(2), Vec::<String>::new()),
            (json!(2), vec!["E0005".to_owned()]),
        ],
        "{publications:?}"
    );
    for file in [
        "project.bs",
        "src/derive.bs",
        "src/main.bs",
        "src/shapes.bs",
    ] {
        let published = session.diagnostics(&uri(&directory.join(file)));
        assert_eq!(published["diagnostics"], json!([]), "{file}: {published}");
    }
    assert!(session.quiet());
    session.shutdown_and_exit();
}

/// The example "A denied read" of decision 0028.
const DENIED_READ: &str = "function port() ~> I32 {\n    read_env(`{ PORT }`)\n}\n\n\
     comptime {\n    port();\n}\n\nfunction main() ~> I32 {\n    0\n}\n";

#[test]
fn a_read_of_a_variable_set_in_the_environment_of_the_server_is_denied() {
    let (_root, directory) = shapes_demo();
    let main = directory.join("src/main.bs");
    write(&main, DENIED_READ);
    let mut session = Session::start(&[("PORT", "8080")], &json!({}));
    session.open(&main, 1);
    session.diagnostics(&uri(&main));
    let published = session.diagnostics(&uri(&main));
    assert_eq!(
        published["diagnostics"],
        json!([{
            "range": range((1, 4), (1, 24)),
            "severity": 1,
            "code": "E0045",
            "source": "backseat",
            "message": "reading the environment variable `PORT` at compile time is not permitted\
                        \nneeds the capability `ReadEnv(PORT)`\
                        \nnote: the language server grants no capabilities",
            "relatedInformation": [
                {
                    "location": { "uri": uri(&main), "range": range((5, 4), (5, 10)) },
                    "message": "in `port`, called here",
                },
                {
                    "location": { "uri": uri(&main), "range": range((4, 0), (4, 8)) },
                    "message": "evaluated at compile time here",
                },
            ],
        }])
    );
    session.shutdown_and_exit();

    // The CLI reports the same code with its own note and help.
    let output = Command::new(env!("CARGO_BIN_EXE_backseat"))
        .args(["check", "shapes_demo"])
        .current_dir(directory.parent().unwrap())
        .env("PORT", "8080")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("[E0045]"), "{stderr}");
    assert!(
        !stderr.contains("the language server grants no capabilities"),
        "{stderr}"
    );
    assert!(stderr.contains("Help:"), "{stderr}");
}

#[test]
fn an_import_quick_fix_adds_the_import_and_the_error_disappears() {
    let (_root, directory) = shapes_demo();
    let census = directory.join("src/census.bs");
    write(
        &census,
        "export function count() ~> I32 {\n    Point::fields()\n}\n",
    );
    let mut session = Session::start(&[], &json!({}));
    let text = session.open(&census, 1);
    session.diagnostics(&uri(&census));
    let published = session.diagnostics(&uri(&census));
    assert_eq!(codes(&published), ["E0006"], "{published}");
    let diagnostic = published["diagnostics"][0].clone();
    assert_eq!(
        diagnostic["range"]["start"],
        json!({ "line": 1, "character": 4 })
    );

    // The cursor on `Point`: one quick fix, not preferred (decision 0028, "An import quick
    // fix").
    let actions = session.result(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri(&census) },
            "range": range((1, 6), (1, 6)),
            "context": { "diagnostics": [] },
        }),
    );
    let inserted = "import shapes::Point;\n\n";
    assert_eq!(
        actions,
        json!([{
            "title": "import `Point` from `shapes`",
            "kind": "quickfix",
            "diagnostics": [diagnostic],
            "isPreferred": false,
            "edit": { "documentChanges": [{
                "textDocument": { "uri": uri(&census), "version": 1 },
                "edits": [{ "range": range((0, 0), (0, 0)), "newText": inserted }],
            }] },
        }])
    );

    // The client applies the edit; the next analysis finds no error.
    session.change(&census, &format!("{inserted}{text}"), 2);
    assert_eq!(session.diagnostics(&uri(&census))["version"], 2);
    let published = session.diagnostics(&uri(&census));
    assert_eq!(published["version"], 2);
    assert_eq!(published["diagnostics"], json!([]), "{published}");
    session.shutdown_and_exit();
}

/// Runs `backseat` with `args` in `directory`, as the terminal of Build and Run does.
fn backseat_in(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_backseat"))
        .args(args)
        .current_dir(directory)
        .env_remove("BACKSEAT_LINKER")
        .env_remove("BACKSEAT_LLD")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// The path of the `file:` URI `uri`.
fn path_of(uri: &Value) -> PathBuf {
    PathBuf::from(uri.as_str().unwrap().strip_prefix("file://").unwrap())
}

#[test]
fn build_and_run_finds_the_project_and_backseat_run_builds_and_runs_it() {
    let (root, directory) = shapes_demo();
    let shapes = directory.join("src/shapes.bs");
    let hi = root.path().join("examples/hi.bs");
    write(
        &hi,
        &std::fs::read_to_string(Path::new(EXAMPLES).join("hi.bs")).unwrap(),
    );
    let notes = directory.join("notes/x.bs");
    write(&notes, &std::fs::read_to_string(&hi).unwrap());
    let mut session = Session::start(&[], &json!({}));
    session.open(&shapes, 1);
    // A module of the project: the extension sends `<server> run <directory>` to a terminal in
    // the project directory (decision 0028 §15, "Build and Run").
    let project = session.result(
        "backseat/project",
        json!({ "textDocument": { "uri": uri(&shapes) } }),
    );
    assert_eq!(
        project,
        json!({
            "directory": uri(&directory),
            "name": "shapes_demo",
            "executable": uri(&directory.join("build/shapes_demo")),
        })
    );
    let project_directory = path_of(&project["directory"]);
    let output = backseat_in(
        &project_directory,
        &["run", project_directory.to_str().unwrap()],
    );
    assert_eq!(
        output.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(path_of(&project["executable"]).is_file());

    // A single file, and a file inside the project directory but outside `src/`: no project,
    // so the extension sends `<server> run <file name>` in the file's folder.
    for file in [&hi, &notes] {
        session.open(file, 1);
        assert_eq!(
            session.result(
                "backseat/project",
                json!({ "textDocument": { "uri": uri(file) } }),
            ),
            Value::Null
        );
        let name = file.file_name().unwrap().to_str().unwrap();
        let output = backseat_in(file.parent().unwrap(), &["run", name]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "Hi\n");
    }
    session.shutdown_and_exit();
}

#[test]
fn the_core_document_is_served_by_request_and_never_analyzed() {
    let mut session = Session::start(&[], &json!({}));
    let core = "backseat-core:/core.bs";
    let text = session.result("backseat/coreDocument", json!({ "uri": core }))["text"].clone();
    assert_eq!(text, include_str!("../../../library/core/core.bs"));
    assert_eq!(
        session.result("backseat/coreDocument", json!({ "uri": "file:///core.bs" })),
        Value::Null
    );
    assert!(
        session
            .request("backseat/coreDocument", json!({}))
            .get("error")
            .is_some()
    );

    // Its document symbols are `core`'s declarations (decision 0033 §15), also before it is
    // opened; formatting the read-only document changes nothing.
    let symbols = session.result(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": core } }),
    );
    let i32 = symbols
        .as_array()
        .and_then(|symbols| symbols.iter().find(|symbol| symbol["name"] == "I32"))
        .cloned();
    assert_eq!(
        i32.as_ref().map(|symbol| symbol["kind"].clone()),
        Some(json!(5)),
        "{symbols}"
    );
    assert_eq!(
        session.result(
            "textDocument/formatting",
            json!({ "textDocument": { "uri": core }, "options": { "tabSize": 4, "insertSpaces": true } }),
        ),
        json!([])
    );

    // Opening, changing and closing the virtual document publishes nothing.
    session.open_uri(core, text.as_str().unwrap(), 1);
    assert!(session.quiet(), "no diagnostics for the virtual document");
    let opened = session.result(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": core } }),
    );
    assert_eq!(opened, symbols);
    session.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": core, "version": 2 },
            "contentChanges": [{ "text": "garbage" }],
        }),
    );
    session.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": core } }),
    );
    assert!(session.quiet(), "no diagnostics for the virtual document");
    session.shutdown_and_exit();
}

#[test]
fn documents_outside_src_get_syntax_diagnostics_only_and_untitled_ones_are_single_files() {
    let (_root, directory) = shapes_demo();
    let notes = directory.join("notes.bs");
    // An unknown name, which a semantic analysis would report.
    write(&notes, "function main() ~> I32 {\n    missing()\n}\n");
    let mut session = Session::start(&[], &json!({}));
    session.open(&notes, 1);
    assert_eq!(
        session.diagnostics(&uri(&notes)),
        json!({ "uri": uri(&notes), "version": 1, "diagnostics": [] })
    );
    assert!(session.quiet(), "no analysis for a file outside `src/`");
    session.change(&notes, "function main() ~> I32 {\n", 2);
    let published = session.diagnostics(&uri(&notes));
    assert_eq!(published["version"], 2);
    assert_eq!(codes(&published).len(), 1, "{published}");
    assert!(session.quiet());

    // An untitled buffer is analyzed as a single file: a missing `main` is reported.
    let untitled = "untitled:Untitled-1";
    session.open_uri(untitled, "function helper() ~> I32 {\n    1\n}\n", 1);
    session.diagnostics(untitled);
    let published = session.diagnostics(untitled);
    assert_eq!(published["version"], 1);
    assert_eq!(
        published["diagnostics"][0]["message"]
            .as_str()
            .map(|message| message.lines().next()),
        Some(Some("no `main` function found")),
        "{published}"
    );
    session.shutdown_and_exit();
}

/// A copy of `examples/operators` (the reference program of Milestone 4, decision
/// 0031-milestone-4-plan, §15) in a fresh temporary directory, and the path of the copy.
fn operators_example() -> (TempDir, PathBuf) {
    let root = TempDir::new().unwrap();
    let directory = root.path().join("operators");
    let example = Path::new(EXAMPLES).join("operators");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::copy(example.join("project.bs"), directory.join("project.bs")).unwrap();
    for module in OPERATORS_MODULES {
        let file = format!("src/{module}.bs");
        std::fs::copy(example.join(&file), directory.join(&file)).unwrap();
    }
    (root, directory)
}

/// The modules of `examples/operators`.
const OPERATORS_MODULES: [&str; 4] = ["derive", "digits", "main", "shapes"];

/// Opens `src/main.bs` of the copy of `examples/operators` in `directory` and checks that
/// every file of the project is published without diagnostics.
fn open_clean_operators_example(session: &mut Session, directory: &Path) {
    let main = directory.join("src/main.bs");
    session.open(&main, 1);
    assert_eq!(
        session.diagnostics(&uri(&main)),
        json!({ "uri": uri(&main), "version": 1, "diagnostics": [] })
    );
    let files = std::iter::once("project.bs".to_owned())
        .chain(OPERATORS_MODULES.map(|module| format!("src/{module}.bs")));
    for file in files {
        let published = session.diagnostics(&uri(&directory.join(&file)));
        assert_eq!(published["diagnostics"], json!([]), "{file}: {published}");
    }
}

/// The result of `textDocument/formatting` for the document `path`.
fn formatting(session: &mut Session, path: &Path) -> Value {
    session.result(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": uri(path) },
            "options": { "tabSize": 4, "insertSpaces": true },
        }),
    )
}

/// The result of `textDocument/codeAction` at `line` and `character` of the document `path`.
fn code_actions(session: &mut Session, path: &Path, line: u32, character: u32) -> Value {
    session.result(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri(path) },
            "range": range((line, character), (line, character)),
            "context": { "diagnostics": [] },
        }),
    )
}

/// The hover text of the position `line`, `character` of `path`, and its definition.
fn hover_and_definition(
    session: &mut Session,
    path: &Path,
    line: u32,
    character: u32,
) -> (Value, Value) {
    let hover = session.result("textDocument/hover", at(path, line, character));
    let definition = session.result("textDocument/definition", at(path, line, character));
    (hover["contents"]["value"].clone(), definition)
}

/// Checks the document symbols of `digits.bs` of `examples/operators` at `digits`: the group,
/// the operator and both functions (decision 0032 §18).
fn assert_outline_of_digits(session: &mut Session, digits: &Path) {
    let symbols = session.result(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": uri(digits) } }),
    );
    let outline: Vec<(Value, Value, Value)> = symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|symbol| {
            (
                symbol["name"].clone(),
                symbol["kind"].clone(),
                symbol["selectionRange"].clone(),
            )
        })
        .collect();
    assert_eq!(
        outline,
        [
            (json!("Joining"), json!(25), range((0, 18), (0, 25))),
            (json!("infix <>"), json!(25), range((2, 22), (2, 24))),
            (json!("join"), json!(12), range((4, 9), (4, 13))),
            (json!("combine"), json!(12), range((8, 9), (8, 16))),
        ]
    );
    assert_eq!(symbols[0]["detail"], "precedence group");
}

#[test]
fn the_operators_example_answers_on_operators_and_injected_functions() {
    // Validation of Milestone 4 (#502): the checks of hover, go-to-definition, document symbols
    // and formatting on `examples/operators` as a project (decision 0034 §12, decision 0035 §9,
    // decision 0036 §17, decision 0032 §18, decision 0033 §13, §15).
    let (_root, directory) = operators_example();
    let main = directory.join("src/main.bs");
    let digits = directory.join("src/digits.bs");
    let shapes = directory.join("src/shapes.bs");
    let derive = directory.join("src/derive.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);
    let joining = format!(
        "```backseat\nexport infix operator <> (Joining, left) = join\n```\nin module `digits`, \
         [src/digits.bs:3:23]({}#L3,23)\n",
        uri(&digits)
    );
    let declaration = json!({ "uri": uri(&digits), "range": range((2, 22), (2, 24)) });

    // `<>` in the body and in the import: the declaration in `digits`.
    for (line, character) in [(8, 21), (0, 25)] {
        assert_eq!(
            hover_and_definition(&mut session, &main, line, character),
            (json!(joining), declaration.clone()),
            "{line}:{character}"
        );
    }
    // `core`'s operators: the declaration with its doc comment, in the virtual document.
    for (character, signature, line) in [
        (46, "export infix operator + (Additive, left) = add", 92),
        (
            36,
            "export infix operator * (Multiplicative, left) = multiply",
            100,
        ),
        (48, "export prefix operator - (Negation) = negate", 103),
        (53, "export infix operator |> (Pipeline, left) = pipe", 106),
    ] {
        let (hover, definition) = hover_and_definition(&mut session, &main, 8, character);
        let hover = hover.as_str().unwrap().to_owned();
        assert!(
            hover.starts_with(&format!(
                "```backseat\n{signature}\n```\nin module `core`, [<core>/core.bs:{line}:"
            )),
            "{hover}"
        );
        assert!(hover.contains("](backseat-core:/core.bs#L"), "{hover}");
        assert!(
            hover.lines().count() > 4,
            "the doc comment is shown: {hover}"
        );
        assert_eq!(definition["uri"], "backseat-core:/core.bs");
        assert_eq!(definition["range"]["start"]["line"], line - 1);
    }
    // `Point::fields` and `Point::sum`: injected by the attribute and by the block.
    assert_eq!(
        hover_and_definition(&mut session, &main, 8, 12),
        (
            json!(format!(
                "```backseat\nfunction fields() ~> I32\n```\nstatic function of `shapes::Point`, \
                 injected by `shapes::Point::attribute@1:3` (`derive::add_fields`) at \
                 [src/derive.bs:2:5]({}#L2,5)\n",
                uri(&derive)
            )),
            json!({ "uri": uri(&derive), "range": range((2, 17), (2, 23)) })
        )
    );
    assert_eq!(
        hover_and_definition(&mut session, &main, 8, 31),
        (
            json!(format!(
                "```backseat\nfunction sum() ~> I32\n```\nstatic function of `shapes::Point`, \
                 injected by `shapes::comptime@6:5` at [src/shapes.bs:7:9]({}#L7,9)\n",
                uri(&shapes)
            )),
            json!({ "uri": uri(&shapes), "range": range((7, 21), (7, 24)) })
        )
    );

    session.shutdown_and_exit();
}

#[test]
fn the_operators_example_answers_on_bound_names_transformers_and_attributes() {
    // Validation of Milestone 4 (#502), continued: bound names (decision 0035 §9), the
    // operator's declaration and transformer reference (decision 0034 §12), document symbols
    // (decision 0032 §18), attribute paths (decision 0036 §17) and formatting.
    let (_root, directory) = operators_example();
    let main = directory.join("src/main.bs");
    let digits = directory.join("src/digits.bs");
    let shapes = directory.join("src/shapes.bs");
    let derive = directory.join("src/derive.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);
    let joining = format!(
        "```backseat\nexport infix operator <> (Joining, left) = join\n```\nin module `digits`, \
         [src/digits.bs:3:23]({}#L3,23)\n",
        uri(&digits)
    );
    let declaration = json!({ "uri": uri(&digits), "range": range((2, 22), (2, 24)) });

    // In `digits.bs`: the bound name `#combine`, the operator's own symbol and its transformer.
    session.open(&digits, 1);
    assert_eq!(
        hover_and_definition(&mut session, &digits, 5, 9),
        (
            json!(format!(
                "```backseat\nfunction combine(high: I32, low: I32) ~> I32\n```\nin module \
                 `digits`, [src/digits.bs:9:10]({}#L9,10)\n",
                uri(&digits)
            )),
            json!({ "uri": uri(&digits), "range": range((8, 9), (8, 16)) })
        )
    );
    assert_eq!(
        hover_and_definition(&mut session, &digits, 2, 23),
        (json!(joining), declaration)
    );
    assert_eq!(
        hover_and_definition(&mut session, &digits, 2, 44),
        (
            json!(format!(
                "```backseat\nfunction join(lhs: TokenSequence, rhs: TokenSequence) ~> \
                 TokenSequence\n```\nin module `digits`, [src/digits.bs:5:10]({}#L5,10)\n",
                uri(&digits)
            )),
            json!({ "uri": uri(&digits), "range": range((4, 9), (4, 13)) })
        )
    );
    // Its outline: the group, the operator and both functions.
    assert_outline_of_digits(&mut session, &digits);

    // In `shapes.bs`: the segments of the attribute's path; an operator inside a literal has
    // nothing.
    session.open(&shapes, 1);
    assert_eq!(
        hover_and_definition(&mut session, &shapes, 0, 4),
        (
            json!(format!(
                "```backseat\nmodule derive\n```\n[src/derive.bs]({})\n",
                uri(&derive)
            )),
            json!({ "uri": uri(&derive), "range": range((0, 0), (0, 0)) })
        )
    );
    assert_eq!(
        hover_and_definition(&mut session, &shapes, 0, 14),
        (
            json!(format!(
                "```backseat\nexport function add_fields(T: Type) ~> Unit\n```\nin module \
                 `derive`, [src/derive.bs:1:17]({}#L1,17)\n",
                uri(&derive)
            )),
            json!({ "uri": uri(&derive), "range": range((0, 16), (0, 26)) })
        )
    );
    assert_eq!(
        hover_and_definition(&mut session, &shapes, 8, 38),
        (Value::Null, Value::Null)
    );

    // Formatting leaves every module unchanged.
    session.open(&derive, 1);
    for file in [&main, &digits, &shapes, &derive] {
        assert_eq!(
            formatting(&mut session, file),
            json!([]),
            "{}",
            file.display()
        );
    }
    session.shutdown_and_exit();
}

#[test]
fn diagnostics_in_expanded_code_have_their_related_information_into_core() {
    // Validation of Milestone 4 (#502): diagnostics of expanded code with their labels as
    // related information, into `backseat-core:/core.bs` for `core`'s operators (decision 0034
    // §11, §12; decision 0033 §13).
    let (_root, directory) = operators_example();
    let main = directory.join("src/main.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);

    // `unit + 1`: `E0012` (mismatched types) on `unit`, expanded from the use of `+`, and the
    // operator's declaration in `core`. An overflow at compile time: `E0082` (arithmetic
    // overflow), with a trace into `core` as well.
    let text = std::fs::read_to_string(&main).unwrap().replace(
        "function double",
        "function bad() ~> I32 {\n    unit + 1\n}\n\n\
         function over() ~> I32 {\n    comptime 2147483647 + 1\n}\n\nfunction double",
    );
    session.change(&main, &text, 2);
    let published = session
        .diagnostics_until_some(&uri(&main), 2)
        .pop()
        .unwrap();
    assert_eq!(codes(&published), ["E0012", "E0082"], "{published}");
    let mismatch = &published["diagnostics"][0];
    assert_eq!(mismatch["range"], range((4, 4), (4, 8)));
    assert_eq!(
        mismatch["relatedInformation"],
        json!([
            {
                "location": { "uri": uri(&main), "range": range((4, 9), (4, 10)) },
                "message": "expanded from this use of `+`",
            },
            {
                "location": { "uri": "backseat-core:/core.bs", "range": range((91, 22), (91, 23)) },
                "message": "operator declared here",
            },
        ])
    );
    let overflow = &published["diagnostics"][1];
    assert!(
        overflow["message"]
            .as_str()
            .unwrap()
            .starts_with("arithmetic overflow: `2147483647 + 1` does not fit in `I32`"),
        "{overflow}"
    );
    // The overflow is traced to its own use, `2147483647 + 1` of `over`, not to another use of
    // `+` in the file (#534, fixed by #543).
    assert_eq!(overflow["range"], range((8, 13), (8, 27)));
    assert_eq!(
        overflow["relatedInformation"],
        json!([
            {
                "location": { "uri": uri(&main), "range": range((8, 4), (8, 27)) },
                "message": "evaluated at compile time here",
            },
            {
                "location": { "uri": uri(&main), "range": range((8, 24), (8, 25)) },
                "message": "expanded from this use of `+`",
            },
            {
                "location": { "uri": "backseat-core:/core.bs", "range": range((91, 22), (91, 23)) },
                "message": "operator declared here",
            },
        ])
    );

    session.shutdown_and_exit();
}

#[test]
fn diagnostics_of_operator_sets_and_marked_names_have_their_related_information() {
    // Validation of Milestone 4 (#502), continued (decision 0032 §21, decision 0035 §16).
    let (_root, directory) = operators_example();
    let digits = directory.join("src/digits.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);

    // In `digits.bs`: an operator import from a missing module (`E0066`, no such module), a
    // cycle of groups (`E0078`) with "part of the cycle" on the other edge, and a marked
    // parameter (`E0086`, a marker on something that cannot be bound) with "declared here".
    session.open(&digits, 1);
    let text = format!(
        "import missing::operator <+>;\n\n{}\nprecedence A above B;\n\nprecedence B above A;\n\n\
         function emit(T: Type) ~> TokenSequence {{\n    `{{ #T }}`\n}}\n",
        std::fs::read_to_string(&digits).unwrap()
    );
    session.change(&digits, &text, 2);
    let published = session
        .diagnostics_until_some(&uri(&digits), 2)
        .pop()
        .unwrap();
    assert_eq!(
        codes(&published),
        ["E0066", "E0078", "E0086"],
        "{published}"
    );
    let [missing, cycle, marked] = [0, 1, 2].map(|index| published["diagnostics"][index].clone());
    assert_eq!(missing["range"], range((0, 7), (0, 14)));
    assert_eq!(cycle["range"], range((16, 19), (16, 20)));
    assert_eq!(
        cycle["relatedInformation"],
        json!([{
            "location": { "uri": uri(&digits), "range": range((14, 19), (14, 20)) },
            "message": "part of the cycle",
        }])
    );
    assert_eq!(marked["range"], range((19, 7), (19, 9)));
    assert_eq!(
        marked["relatedInformation"],
        json!([{
            "location": { "uri": uri(&digits), "range": range((18, 14), (18, 15)) },
            "message": "declared here",
        }])
    );
    // Hover on the marked parameter shows the parameter.
    let hover = session.result("textDocument/hover", at(&digits, 19, 8));
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .starts_with("```backseat\nT: Type\n```\nparameter of `digits::emit`"),
        "{hover}"
    );
    session.shutdown_and_exit();
}

#[test]
fn quick_fixes_import_an_operator_and_move_an_attribute_before_export() {
    // Validation of Milestone 4 (#502): the quick fixes of `E0024` (an operator that is not
    // active, decision 0033 §10), of `E0006` (an undeclared type name) under
    // `prelude = false;` (decision 0033 §9) and of `E0021` (an attribute after `export`,
    // decision 0036 §3) on `examples/operators`.
    let (_root, directory) = operators_example();
    let main = directory.join("src/main.bs");
    let shapes = directory.join("src/shapes.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);

    let text = std::fs::read_to_string(&main).unwrap();
    let without = text.replace("import digits::operator <>;\n", "");
    session.change(&main, &without, 2);
    let published = session.diagnostics(&uri(&main));
    assert_eq!(codes(&published), ["E0024"], "{published}");
    assert_eq!(
        published["diagnostics"][0]["message"],
        "unknown operator `<>`\nnot an active operator here\nhelp: import it: `import digits::operator <>;`"
    );
    let actions = code_actions(&mut session, &main, 7, 21);
    assert_eq!(
        actions[0]["title"],
        "import the operator `<>` from `digits`"
    );
    assert_eq!(
        actions[0]["edit"],
        json!({ "documentChanges": [{
            "textDocument": { "uri": uri(&main), "version": 2 },
            "edits": [{ "range": range((0, 0), (0, 0)), "newText": "import digits::operator <>;\n" }],
        }] })
    );
    // Applying it gives the example back.
    session.change(&main, &format!("import digits::operator <>;\n{without}"), 3);
    let published = loop {
        let published = session.diagnostics(&uri(&main));
        if published["version"] == 3 {
            break published;
        }
    };
    assert_eq!(published["diagnostics"], json!([]), "{published}");

    // Under `prelude = false;`, a type of `core` is `E0006` (an undeclared type name) with the
    // quick fix that imports it from `core` (decision 0033 §9).
    let derive = directory.join("src/derive.bs");
    let text = std::fs::read_to_string(&derive).unwrap();
    session.open(&derive, 1);
    session.change(&derive, &format!("prelude = false;\n\n{text}"), 2);
    let published = session
        .diagnostics_until_some(&uri(&derive), 2)
        .pop()
        .unwrap();
    assert_eq!(
        codes(&published),
        ["E0006", "E0006", "E0005", "E0005"],
        "{published}"
    );
    let actions = code_actions(&mut session, &derive, 2, 31);
    assert_eq!(actions[0]["title"], "import `Type` from `core`");
    assert_eq!(
        actions[0]["edit"]["documentChanges"][0]["edits"],
        json!([{ "range": range((2, 0), (2, 0)), "newText": "import core::Type;\n\n" }])
    );

    let text = std::fs::read_to_string(&shapes).unwrap();
    session.open(&shapes, 1);
    session.change(
        &shapes,
        &text.replace(
            "[[derive::add_fields]]\nexport class Point",
            "export [[derive::add_fields]] class Point",
        ),
        2,
    );
    let actions = code_actions(&mut session, &shapes, 0, 9);
    assert_eq!(
        actions[0]["title"],
        "move `[[derive::add_fields]]` before `export`"
    );
    assert_eq!(actions[0]["diagnostics"][0]["code"], "E0021");
    assert_eq!(
        actions[0]["edit"]["documentChanges"][0]["edits"],
        json!([
            { "range": range((0, 0), (0, 0)), "newText": "[[derive::add_fields]] " },
            { "range": range((0, 7), (0, 30)), "newText": "" },
        ])
    );
    session.shutdown_and_exit();
}

#[test]
fn formatting_uses_the_operators_of_the_project_and_of_open_documents() {
    // Validation of Milestone 4 (#502): a module is formatted with the operator set of its
    // project (decision 0033 §11), also after the imported operator's declaration changed in
    // another open document that is not saved (decision 0028 §3, as amended by decision 0031).
    let (_root, directory) = operators_example();
    let main = directory.join("src/main.bs");
    let digits = directory.join("src/digits.bs");
    let mut session = Session::start(&[], &json!({}));
    open_clean_operators_example(&mut session, &directory);
    let text = std::fs::read_to_string(&main).unwrap();

    // Imported operators are spaced, parentheses kept tight.
    let unformatted = text.replace(
        "Point::fields() <> Point::sum() * (1 + 1) + -10 |> double",
        "Point::fields()<>Point::sum()*( 1+1 ) + - 10|>double",
    );
    session.change(&main, &unformatted, 2);
    assert_eq!(
        formatting(&mut session, &main),
        json!([{ "range": range((0, 0), (10, 0)), "newText": text }])
    );

    // `<+>`, which `digits` does not declare yet: the body is kept as written.
    let uses = text
        .replace(
            "import digits::operator <>;\n",
            "import digits::operator <+>;\nimport digits::operator <>;\n",
        )
        .replace("    x * 2", "    x<+>2");
    session.change(&main, &uses, 3);
    assert_eq!(formatting(&mut session, &main), json!([]));
    // Declared in the open, unsaved `digits.bs`: the new set is used.
    session.open(&digits, 1);
    let declared = std::fs::read_to_string(&digits).unwrap().replace(
        "export infix operator <> (Joining, left) = join;",
        "export infix operator <> (Joining, left) = join;\n\n\
         export infix operator <+> (Joining, left) = join;",
    );
    session.change(&digits, &declared, 2);
    let formatted = uses.replace("    x<+>2", "    x <+> 2");
    assert_eq!(
        formatting(&mut session, &main),
        json!([{ "range": range((0, 0), (11, 0)), "newText": formatted }])
    );
    session.shutdown_and_exit();
}
