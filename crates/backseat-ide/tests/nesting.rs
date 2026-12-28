//! Deeply nested compile-time evaluations on the language server's worker thread, which has
//! Rust's default stack of 2 MiB: a chain far longer than the nesting limit ends in `E0044` (an
//! evaluation nested too deeply) and does not overflow the stack, since sema grows it on demand
//! at each level of nesting (#470).
#![cfg(test)]

use std::time::Duration;

use backseat_diagnostics::DiagnosticCode;
use backseat_ide::{DocumentId, DocumentVersion, Output, Publication, Workspace};

/// The functions `f0` … `f<n>`, where each `f<i>` evaluates `comptime f<i+1>()` and `f<n>`
/// evaluates `comptime <n>`, followed by `main`: a chain of `n + 1` nested evaluations.
fn chain(n: u32) -> String {
    let links = (0..n)
        .map(|index| {
            format!(
                "function f{index}() ~> I32 {{\n    comptime f{}()\n}}\n",
                index + 1
            )
        })
        .collect::<Vec<_>>()
        .concat();
    format!(
        "{links}function f{n}() ~> I32 {{\n    comptime {n}\n}}\nfunction main() ~> I32 {{ 0 }}\n"
    )
}

/// Waits for the workspace's first output from a worker.
fn settle(workspace: &mut Workspace) -> Vec<Output> {
    let events = workspace.events();
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(60))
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
fn a_chain_longer_than_the_default_limit_ends_in_e0044_on_the_worker_thread() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("chain.bs");
    let text = chain(300);
    let id = DocumentId::new(format!("file://{}", path.display()));
    let mut workspace = Workspace::new();
    workspace
        .open(&id, Some(path), &text, DocumentVersion::new(1))
        .unwrap();
    let outputs = settle(&mut workspace);
    let diagnostics = publication(&outputs, &id).diagnostics();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert_eq!(
        diagnostics[0].code().map(DiagnosticCode::as_str),
        Some("E0044")
    );
    assert_eq!(
        diagnostics[0].message(),
        "compile-time evaluation is nested more than 64 levels deep"
    );
}
