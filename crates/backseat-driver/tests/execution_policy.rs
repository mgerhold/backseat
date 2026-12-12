//! Tests of configuring the execution policy of compile-time evaluations through the driver API
//! ([`Compilation::set_execution_policy`], decision 0011-execution-policy, §2): budgets and the
//! nesting limit of a configured policy apply to checking, building and dumping, and setting a
//! policy discards the results computed with the previous one. Cancellation through the flag of
//! a configured policy is tested in `check.rs`. These tests do no LLVM work and need no linker.
#![cfg(test)]

use std::path::PathBuf;

use backseat_base::Target;
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_driver::{
    BuildOptions, BuildOutcome, Compilation, DumpOutcome, DumpStage, ExecutionPolicy,
};
use tempfile::TempDir;

/// Writes `contents` to the file `name` in `dir` and returns its path.
fn write_file(dir: &TempDir, name: &str, contents: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

/// The example of decision 0011, §"Step budget": `main` evaluates `comptime g49()` over the
/// chain `g49` → `g48` → … → `g0`, which needs more than 100 steps and far fewer than the
/// default budget.
fn call_chain_program() -> String {
    let links = (1..50)
        .rev()
        .map(|index| format!("function g{index}() ~> I32 {{\n    g{}()\n}}\n", index - 1))
        .collect::<Vec<_>>()
        .concat();
    format!(
        "function main() ~> I32 {{\n    comptime g49()\n}}\n{links}function g0() ~> I32 {{\n    42\n}}\n"
    )
}

/// A file whose evaluation `comptime outer()` in `main` evaluates `comptime 42` in `outer`: two
/// levels of nested evaluations.
const NESTED_PROGRAM: &str = "function outer() ~> I32 {\n    comptime 42\n}\n\nfunction main() ~> I32 {\n    comptime outer()\n}\n";

/// The default policy with the step budget `max_steps`.
fn step_budget(max_steps: u64) -> ExecutionPolicy {
    ExecutionPolicy {
        max_steps,
        ..ExecutionPolicy::default()
    }
}

/// The code and message of the only diagnostic of `compilation`; fails if there is not exactly
/// one.
fn single_diagnostic(compilation: &Compilation) -> (String, String) {
    let diagnostics = compilation.diagnostics().unwrap();
    let [diagnostic]: &[Diagnostic] = diagnostics else {
        panic!("expected one diagnostic: {diagnostics:#?}");
    };
    (
        diagnostic
            .code()
            .map(DiagnosticCode::as_str)
            .unwrap_or_default()
            .to_owned(),
        diagnostic.message().to_owned(),
    )
}

#[test]
fn small_step_budget_reports_the_budget_diagnostic() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "chain.bs", &call_chain_program());

    // With the default policy of `load`, the program checks without diagnostics.
    let compilation = Compilation::load(&path).unwrap();
    assert_eq!(compilation.diagnostics().unwrap(), []);

    let mut compilation = Compilation::load(&path).unwrap();
    compilation.set_execution_policy(step_budget(100));

    assert_eq!(
        single_diagnostic(&compilation),
        (
            "E0042".to_owned(),
            "compile-time evaluation exceeded its budget of 100 steps".to_owned()
        )
    );
    assert!(compilation.has_errors().unwrap());
    // Building and dumping use the configured policy too: the program has errors.
    let output = dir.path().join("chain");
    let options = BuildOptions {
        output: Some(output.clone()),
        ..BuildOptions::default()
    };
    assert_eq!(
        compilation.build(&options).unwrap(),
        BuildOutcome::HasErrors
    );
    assert!(!output.exists());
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
}

#[test]
fn small_call_depth_reports_the_call_depth_diagnostic() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "chain.bs", &call_chain_program());
    let mut compilation = Compilation::load(&path).unwrap();

    compilation.set_execution_policy(ExecutionPolicy {
        max_call_depth: 10,
        ..ExecutionPolicy::default()
    });

    let (code, message) = single_diagnostic(&compilation);
    assert_eq!(code, "E0043");
    assert_eq!(
        message,
        "compile-time evaluation exceeded the call depth limit of 10"
    );
}

#[test]
fn small_nesting_limit_reports_the_nesting_diagnostic() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "nested.bs", NESTED_PROGRAM);

    // Two levels are within the default limit of 64 and within a limit of 2.
    let mut compilation = Compilation::load(&path).unwrap();
    assert_eq!(compilation.diagnostics().unwrap(), []);
    compilation.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 2,
        ..ExecutionPolicy::default()
    });
    assert_eq!(compilation.diagnostics().unwrap(), []);

    compilation.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 1,
        ..ExecutionPolicy::default()
    });

    let (code, message) = single_diagnostic(&compilation);
    assert_eq!(code, "E0044");
    assert_eq!(
        message,
        "compile-time evaluation is nested more than 1 levels deep"
    );
}

#[test]
fn setting_a_policy_after_a_query_recomputes() {
    let dir = TempDir::new().unwrap();
    let path = write_file(&dir, "chain.bs", &call_chain_program());
    let mut compilation = Compilation::load(&path).unwrap();
    let initial = compilation.database().revision();

    // The first query memoizes the results of the default policy.
    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert!(matches!(
        compilation
            .dump(DumpStage::Bir, Target::x86_64_unknown_linux_gnu())
            .unwrap(),
        DumpOutcome::Text(_)
    ));

    // A new policy starts a new revision; the same queries answer for it.
    compilation.set_execution_policy(step_budget(100));
    let small = compilation.database().revision();
    assert!(small > initial, "{initial:?} → {small:?}");
    assert_eq!(single_diagnostic(&compilation).0, "E0042");
    assert_eq!(
        compilation
            .dump(DumpStage::Bir, Target::x86_64_unknown_linux_gnu())
            .unwrap(),
        DumpOutcome::HasErrors
    );

    // Back to the defaults: the diagnostic of the small budget is gone.
    compilation.set_execution_policy(ExecutionPolicy::default());
    assert!(compilation.database().revision() > small);
    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert!(!compilation.has_errors().unwrap());
}
