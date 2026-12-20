//! Tests of granting capabilities to compile-time code through the driver API (decision
//! 0015-capability-gate, §9): the grant set of [`ExecutionPolicy::capabilities`] and the
//! environment provider of [`Compilation::set_environment`] apply to checking, building and
//! dumping; without a grant, a read is denied with `E0045`; and changing the grants or the
//! environment recomputes the analysis. The environment is always a fixed map, never the
//! process environment. The dumps of injected declarations are tested here through the API and
//! as snapshots through the CLI (`backseat-cli/tests/dump.rs`).
#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use backseat_base::Target;
use backseat_diagnostics::DiagnosticCode;
use backseat_driver::{
    BuildOptions, BuildOutcome, Capability, Compilation, DumpOutcome, DumpStage, Environment,
    ExecutionPolicy,
};
use tempfile::TempDir;

/// `main` returns the value of the environment variable `PORT`, read at compile time.
const READ_PORT: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

function main() ~> I32 {
    comptime port()
}
";

/// The example `port.bs` of decision 0015-capability-gate: a block injects `answer` and then
/// reads `PORT`; `main` calls `answer`.
const INJECT_AND_READ_PORT: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
    port();
}

function main() ~> I32 {
    answer()
}
";

/// The message of `E0045` for `PORT`.
const DENIED_PORT: &str =
    "reading the environment variable `PORT` at compile time is not permitted";

/// The source file of a test in its own temporary directory.
struct Project {
    /// The directory that holds the source file and the executable.
    dir: TempDir,
    /// The path of the source file.
    source: PathBuf,
}

impl Project {
    /// Writes `text` to the source file `port.bs` in a fresh directory.
    fn new(text: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join("port.bs");
        std::fs::write(&source, text).unwrap();
        Self { dir, source }
    }

    /// Loads the source file with the environment `PORT = port` and the grant set `grants`.
    fn load(&self, grants: &[&str], port: &str) -> Compilation {
        let mut compilation = Compilation::load(&self.source).unwrap();
        compilation.set_execution_policy(policy(grants));
        compilation.set_environment(environment(port));
        compilation
    }
}

/// The default policy that grants reading the variables `names`.
fn policy(names: &[&str]) -> ExecutionPolicy {
    ExecutionPolicy {
        capabilities: names
            .iter()
            .map(|name| Capability::ReadEnv((*name).to_owned()))
            .collect::<BTreeSet<_>>(),
        ..ExecutionPolicy::default()
    }
}

/// The fixed environment in which `PORT` is `port` and no other variable is set.
fn environment(port: &str) -> Rc<dyn Environment> {
    Rc::new(BTreeMap::from([("PORT".to_owned(), port.to_owned())]))
}

/// The codes and messages of the diagnostics of `compilation`.
fn diagnostics(compilation: &Compilation) -> Vec<(String, String)> {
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

/// The single `E0045` that a denied read of `PORT` reports.
fn denied() -> Vec<(String, String)> {
    vec![("E0045".to_owned(), DENIED_PORT.to_owned())]
}

/// The dump text of `stage`; fails the test if the outcome is not a text.
fn dump(compilation: &Compilation, stage: DumpStage) -> String {
    match compilation
        .dump(stage, Target::x86_64_unknown_linux_gnu())
        .unwrap()
    {
        DumpOutcome::Text(text) => text,
        DumpOutcome::HasErrors => panic!("{stage:?} was not dumped"),
    }
}

#[test]
fn a_granted_read_works_in_check_dump_and_build() {
    let project = Project::new(READ_PORT);
    let compilation = project.load(&["PORT"], "42");

    // Check.
    assert_eq!(diagnostics(&compilation), []);
    // Dump: the value read is the constant of `main`.
    let bir = dump(&compilation, DumpStage::Bir);
    assert!(bir.contains("%0 = const 42: I32"), "{bir}");
    assert_eq!(
        compilation.dump_diagnostics(DumpStage::Bir).unwrap().len(),
        0
    );
    // Build: the executable exits with the value read.
    let output = project.dir.path().join("port");
    let options = BuildOptions {
        output: Some(output.clone()),
        ..BuildOptions::default()
    };
    assert_eq!(
        compilation.build(&options).unwrap(),
        BuildOutcome::Executable(output.clone())
    );
    let status = Command::new(&output).status().unwrap();
    assert_eq!(status.code(), Some(42));
}

#[test]
fn without_a_grant_the_read_is_denied_in_check_dump_and_build() {
    let project = Project::new(READ_PORT);
    // The environment has `PORT`, but the policy grants another variable only.
    for grants in [&[][..], &["HOST"], &["port"]] {
        let compilation = project.load(grants, "42");
        assert_eq!(diagnostics(&compilation), denied(), "{grants:?}");
        assert_eq!(
            compilation
                .dump(DumpStage::Bir, Target::x86_64_unknown_linux_gnu())
                .unwrap(),
            DumpOutcome::HasErrors
        );
        assert_eq!(
            compilation.dump_diagnostics(DumpStage::Bir).unwrap().len(),
            1
        );
        let output = project.dir.path().join("port");
        let options = BuildOptions {
            output: Some(output.clone()),
            ..BuildOptions::default()
        };
        assert_eq!(
            compilation.build(&options).unwrap(),
            BuildOutcome::HasErrors
        );
        assert!(!output.exists());
    }
}

#[test]
fn the_default_policy_of_load_grants_nothing() {
    let project = Project::new(READ_PORT);
    let mut compilation = Compilation::load(&project.source).unwrap();
    // The fixed environment keeps the test away from the process environment.
    compilation.set_environment(environment("42"));
    assert_eq!(diagnostics(&compilation), denied());
}

#[test]
fn changing_the_grants_or_the_environment_recomputes_the_analysis() {
    let project = Project::new(READ_PORT);
    let mut compilation = project.load(&[], "42");
    assert_eq!(diagnostics(&compilation), denied());

    compilation.set_execution_policy(policy(&["PORT"]));
    assert_eq!(diagnostics(&compilation), []);
    assert!(dump(&compilation, DumpStage::Bir).contains("const 42: I32"));

    // A new environment is read anew.
    compilation.set_environment(environment("7"));
    assert_eq!(diagnostics(&compilation), []);
    assert!(dump(&compilation, DumpStage::Bir).contains("const 7: I32"));

    // A value that is not an `I32` is rejected (`E0046`).
    compilation.set_environment(environment("eighty"));
    let codes: Vec<String> = diagnostics(&compilation)
        .into_iter()
        .map(|(code, _)| code)
        .collect();
    assert_eq!(codes, ["E0046"]);

    // Withdrawing the grant denies the read again.
    compilation.set_environment(environment("7"));
    compilation.set_execution_policy(ExecutionPolicy::default());
    assert_eq!(diagnostics(&compilation), denied());
}

#[test]
fn the_ast_dump_shows_the_injection_of_a_committed_block() {
    let project = Project::new(INJECT_AND_READ_PORT);
    let compilation = project.load(&["PORT"], "8080");
    assert_eq!(diagnostics(&compilation), []);

    let ast = dump(&compilation, DumpStage::Ast);
    let lines: Vec<&str> = ast.lines().collect();
    let block = lines
        .iter()
        .position(|line| line.starts_with("  comptime block: "))
        .unwrap();
    assert_eq!(
        lines[block],
        "  comptime block: comptime0 comptime@5:1 @ 53..128 committed"
    );
    // `answer` follows the block, before `main`.
    let answer = lines
        .iter()
        .position(|line| line.ends_with("injected by comptime@5:1 at 6:5"))
        .unwrap();
    assert!(lines[answer].starts_with("  function: fn2 @ "), "{ast}");
    let main = lines
        .iter()
        .position(|line| line.contains("\"main\""))
        .unwrap();
    assert!(block < answer && answer < main, "{ast}");
    // The AST stage reports only lexical and syntax diagnostics.
    assert_eq!(
        compilation.dump_diagnostics(DumpStage::Ast).unwrap().len(),
        0
    );

    let bir = dump(&compilation, DumpStage::Bir);
    // The BIR numbers the functions in the order of the constructed program.
    assert!(
        bir.contains("function fn1 answer() ~> I32 {   // injected by comptime@5:1 at 6:5\n"),
        "{bir}"
    );
    // Functions written in the source have no comment.
    assert!(bir.contains("function fn0 port() ~> I32 {\n"), "{bir}");
}

#[test]
fn the_ast_dump_shows_a_block_rolled_back_by_a_denied_read() {
    let project = Project::new(INJECT_AND_READ_PORT);
    let compilation = project.load(&[], "8080");
    // The denied read and the unresolved `answer` in `main`.
    let codes: Vec<String> = diagnostics(&compilation)
        .into_iter()
        .map(|(code, _)| code)
        .collect();
    assert_eq!(codes, ["E0045", "E0005"]);

    let ast = dump(&compilation, DumpStage::Ast);
    assert!(
        ast.contains("  comptime block: comptime0 comptime@5:1 @ 53..128 rolled back\n"),
        "{ast}"
    );
    // The rolled-back injection is not part of the constructed program.
    assert!(!ast.contains("injected by"), "{ast}");
    assert_eq!(
        compilation.dump_diagnostics(DumpStage::Ast).unwrap().len(),
        0
    );
}

#[test]
fn the_ast_dump_shows_a_block_that_is_not_performed() {
    let project =
        Project::new("comptime {\n    missing();\n}\n\nfunction main() ~> I32 {\n    0\n}\n");
    let compilation = project.load(&[], "8080");
    let ast = dump(&compilation, DumpStage::Ast);
    assert!(
        ast.contains("  comptime block: comptime0 comptime@1:1 @ 0..27 not performed\n"),
        "{ast}"
    );
}
