//! Helpers shared by the tests of the driver API that load a source file from a temporary
//! directory: loading with a grant set and a fixed environment, the diagnostics as codes and
//! messages, and the dump text of a stage.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use backseat_base::Target;
use backseat_diagnostics::DiagnosticCode;
use backseat_driver::{
    Capability, Compilation, DumpOutcome, DumpStage, Environment, ExecutionPolicy,
};
use tempfile::TempDir;

/// Loads `text` as the source file `name` in a fresh directory. The directory is returned so
/// that it lives as long as the compilation is used.
pub(crate) fn load(name: &str, text: &str) -> (TempDir, Compilation) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    let compilation = Compilation::load(path).unwrap();
    (dir, compilation)
}

/// Loads `text` as the source file `port.bs` in a fresh directory, with the environment
/// `PORT = port` and the grant set `grants`. The directory is returned as by [`load`].
pub(crate) fn load_port(text: &str, grants: &[&str], port: &str) -> (TempDir, Compilation) {
    let (dir, mut compilation) = load("port.bs", text);
    compilation.set_execution_policy(policy(grants));
    compilation.set_environment(environment(port));
    (dir, compilation)
}

/// The default policy that grants reading the variables `names`.
pub(crate) fn policy(names: &[&str]) -> ExecutionPolicy {
    ExecutionPolicy {
        capabilities: names
            .iter()
            .map(|name| Capability::ReadEnv((*name).to_owned()))
            .collect::<BTreeSet<_>>(),
        ..ExecutionPolicy::default()
    }
}

/// The fixed environment in which `PORT` is `port` and no other variable is set.
pub(crate) fn environment(port: &str) -> Rc<dyn Environment> {
    Rc::new(BTreeMap::from([("PORT".to_owned(), port.to_owned())]))
}

/// The codes and messages of the diagnostics of `compilation`.
pub(crate) fn diagnostics(compilation: &Compilation) -> Vec<(String, String)> {
    compilation
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic
                    .code()
                    .map(DiagnosticCode::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                diagnostic.message().to_owned(),
            )
        })
        .collect()
}

/// The dump text of `stage`; fails the test if the outcome is not a text.
pub(crate) fn dump(compilation: &Compilation, stage: DumpStage) -> String {
    match compilation
        .dump(stage, Target::x86_64_unknown_linux_gnu())
        .unwrap()
    {
        DumpOutcome::Text(text) => text,
        DumpOutcome::HasErrors => panic!("{stage:?} was not dumped"),
    }
}
