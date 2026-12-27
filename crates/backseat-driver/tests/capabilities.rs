//! Tests of granting capabilities to compile-time code through the driver API (decision
//! 0015-capability-gate, §9): the grant set of [`ExecutionPolicy::capabilities`] and the
//! environment provider of [`Compilation::set_environment`] apply to checking, building and
//! dumping; without a grant, a read is denied with `E0045`; and changing the grants or the
//! environment recomputes the analysis. The environment is always a fixed map, never the
//! process environment.
#![cfg(test)]

mod common;

use std::process::Command;

use backseat_base::Target;
use backseat_driver::{
    BuildOptions, BuildOutcome, DEFAULT_TARGET, DumpOutcome, DumpStage, ExecutionPolicy,
    musl_dir_from_environment,
};
use common::{diagnostics, dump, environment, load, load_port, policy};

/// `main` returns the value of the environment variable `PORT`, read at compile time.
const READ_PORT: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

function main() ~> I32 {
    comptime port()
}
";

/// The message of `E0045` for `PORT`.
const DENIED_PORT: &str =
    "reading the environment variable `PORT` at compile time is not permitted";

/// The single `E0045` that a denied read of `PORT` reports.
fn denied() -> Vec<(String, String)> {
    vec![("E0045".to_owned(), DENIED_PORT.to_owned())]
}

#[test]
fn a_granted_read_works_in_check_dump_and_build() {
    let (dir, compilation) = load_port(READ_PORT, &["PORT"], "42");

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
    let output = dir.path().join("port");
    let options = BuildOptions {
        output: Some(output.clone()),
        musl_dir: musl_dir_from_environment(None, DEFAULT_TARGET),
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
    // The environment has `PORT`, but the policy grants another variable only.
    for grants in [&[][..], &["HOST"], &["port"]] {
        let (dir, compilation) = load_port(READ_PORT, grants, "42");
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
        let output = dir.path().join("port");
        let options = BuildOptions {
            output: Some(output.clone()),
            musl_dir: musl_dir_from_environment(None, DEFAULT_TARGET),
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
    let (_dir, mut compilation) = load("port.bs", READ_PORT);
    // The fixed environment keeps the test away from the process environment.
    compilation.set_environment(environment("42"));
    assert_eq!(diagnostics(&compilation), denied());
}

#[test]
fn changing_the_grants_or_the_environment_recomputes_the_analysis() {
    let (_dir, mut compilation) = load_port(READ_PORT, &[], "42");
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
