//! The execution policy of the language server (decision 0028-ide-semantic-services, §7, the
//! example "A denied read"): a compile-time read of `PORT` is `E0045` (a read without the
//! capability) with the server's note and without help, even when `PORT` is set in the process
//! environment, and a blocked evaluation is reported by its budget diagnostics. The test sets
//! the variable before any other thread of this test binary exists, so it is the only test here.
#![cfg(test)]

use std::time::Duration;

use backseat_ide::{DocumentId, DocumentVersion, Output, Publication, Workspace};

/// Waits for the workspace's first output from a worker.
fn settle(workspace: &mut Workspace) -> Vec<Output> {
    let events = workspace.events();
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(20))
            .expect("the worker should report");
        let outputs = workspace.handle(event);
        if !outputs.is_empty() {
            return outputs;
        }
    }
}

/// The publication of `outputs` for the document `id`.
fn publication<'a>(outputs: &'a [Output], id: &DocumentId) -> &'a Publication {
    outputs
        .iter()
        .find_map(|output| match output {
            Output::Publish(publication) if publication.file().document() == Some(id) => {
                Some(publication)
            }
            Output::Publish(_) | Output::Answer { .. } | Output::Log(_) => None,
        })
        .expect("a publication for the document")
}

#[test]
fn a_read_of_a_set_variable_is_denied_with_the_servers_note_and_budgets_are_the_clis() {
    #[expect(
        unsafe_code,
        reason = "the test sets `PORT` in its own process environment"
    )]
    // SAFETY: no other thread of this test binary reads or writes the environment.
    unsafe {
        std::env::set_var("PORT", "8080");
    }
    assert_eq!(std::env::var("PORT").as_deref(), Ok("8080"));
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("shapes_demo");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::write(directory.join("project.bs"), "project shapes_demo;\n").unwrap();
    let main = directory.join("src/main.bs");
    let text = "function port() ~> I32 {\n    read_env(`{ PORT }`)\n}\n\ncomptime {\n    port();\n}\n\nfunction spin(n: I32) ~> I32 {\n    spin(n)\n}\n\nfunction main() ~> I32 {\n    comptime spin(0)\n}\n";
    std::fs::write(&main, text).unwrap();
    let id = DocumentId::new(format!("file://{}", main.display()));
    let mut workspace = Workspace::new();
    workspace
        .open(&id, Some(main), text, DocumentVersion::new(1))
        .unwrap();
    let outputs = settle(&mut workspace);
    let published = publication(&outputs, &id);
    let diagnostics = published.diagnostics();
    assert_eq!(diagnostics.len(), 2, "{diagnostics:#?}");

    let denied = &diagnostics[0];
    assert_eq!(
        denied
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0045")
    );
    assert_eq!(
        denied.message(),
        "reading the environment variable `PORT` at compile time is not permitted"
    );
    let start =
        |range: backseat_base::TextRange| usize::try_from(u32::from(range.start())).unwrap();
    // At 2:5, on `read_env`.
    assert_eq!(
        start(denied.range().unwrap()),
        text.find("read_env").unwrap()
    );
    assert_eq!(
        denied.notes(),
        ["the language server grants no capabilities"]
    );
    assert_eq!(denied.help(), Vec::<String>::new());
    let related: Vec<(usize, &str)> = denied
        .related()
        .iter()
        .map(|related| (start(related.range()), related.message()))
        .collect();
    assert_eq!(
        related,
        [
            (text.find("port();").unwrap(), "in `port`, called here"),
            (
                text.find("comptime {").unwrap(),
                "evaluated at compile time here"
            ),
        ]
    );

    // The CLI's call-depth limit of 1024.
    let blocked = &diagnostics[1];
    assert_eq!(
        blocked
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0043")
    );
    assert_eq!(
        blocked.message(),
        "compile-time evaluation exceeded the call depth limit of 1024"
    );
}
