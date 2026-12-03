//! Smoke tests of `backseat lsp` that run the built executable and speak the Language Server
//! Protocol with it over its stdin and stdout.
#![cfg(test)]

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

/// The `backseat lsp` process with its piped stdin and stdout.
struct Server {
    /// The process.
    child: Child,
    /// Its stdin; `None` once closed.
    stdin: Option<ChildStdin>,
    /// Its stdout.
    stdout: BufReader<ChildStdout>,
}

impl Server {
    /// Starts `backseat lsp` with the extra arguments `args`.
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_backseat"))
            .arg("lsp")
            .args(args)
            .env_remove("NO_COLOR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the backseat executable should start");
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    /// Sends one message with the JSON `content`.
    fn send(&mut self, content: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        write!(stdin, "Content-Length: {}\r\n\r\n{content}", content.len()).unwrap();
        stdin.flush().unwrap();
    }

    /// Receives one message and returns its JSON content.
    fn recv(&mut self) -> String {
        let mut length = None;
        loop {
            let mut header = String::new();
            self.stdout.read_line(&mut header).unwrap();
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("Content-Length: ") {
                length = Some(value.parse::<usize>().unwrap());
            }
        }
        let mut content = vec![0; length.expect("a Content-Length header")];
        self.stdout.read_exact(&mut content).unwrap();
        String::from_utf8(content).unwrap()
    }

    /// Sends `initialize` and `initialized` and returns the `initialize` response.
    fn initialize(&mut self) -> String {
        self.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#);
        let response = self.recv();
        self.send(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
        response
    }

    /// Closes stdin, waits for the process and returns its exit status, the rest of its stdout
    /// and its stderr.
    fn finish(mut self) -> (ExitStatus, String, String) {
        drop(self.stdin.take());
        let status = self.child.wait().unwrap();
        let mut stdout = String::new();
        self.stdout.read_to_string(&mut stdout).unwrap();
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (status, stdout, stderr)
    }
}

#[test]
fn answers_initialize_and_exits_with_success_after_shutdown_and_exit() {
    let mut server = Server::start(&["--stdio"]);
    let response = server.initialize();
    assert!(response.contains(r#""id":1"#), "{response}");
    assert!(
        response.contains(r#""positionEncoding":"utf-16""#),
        "{response}"
    );

    server.send(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#);
    let response = server.recv();
    assert_eq!(response, r#"{"jsonrpc":"2.0","id":2,"result":null}"#);
    server.send(r#"{"jsonrpc":"2.0","method":"exit"}"#);

    let (status, stdout, stderr) = server.finish();
    assert_eq!(status.code(), Some(0));
    assert_eq!(stdout, "", "nothing after the last response");
    assert_eq!(stderr, "");
}

#[test]
fn publishes_diagnostics_of_an_opened_document() {
    let mut server = Server::start(&[]);
    server.initialize();
    server.send(
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///a.bs","languageId":"backseat","version":1,"text":"function main() ~> I32 {"}}}"#,
    );
    let notification = server.recv();
    assert!(
        notification.contains(r#""method":"textDocument/publishDiagnostics""#),
        "{notification}"
    );
    assert!(notification.contains("unclosed `{`"), "{notification}");
    server.send(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#);
    server.recv();
    server.send(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    let (status, _, stderr) = server.finish();
    assert_eq!(status.code(), Some(0));
    assert_eq!(stderr, "");
}

#[test]
fn exit_without_shutdown_fails() {
    let mut server = Server::start(&[]);
    server.initialize();
    server.send(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    let (status, stdout, stderr) = server.finish();
    assert_eq!(status.code(), Some(1));
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn closing_stdin_without_exit_fails_with_an_error_on_stderr() {
    let mut server = Server::start(&[]);
    server.initialize();
    let (status, stdout, stderr) = server.finish();
    assert_eq!(status.code(), Some(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "[E0036] Error: the connection to the client was closed without an `exit` \
         notification\n"
    );
}
