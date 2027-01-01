//! Tests of [`Database::interpret`] (decision records
//! 0010-interpreter-and-host-interface, §9, and 0011-execution-policy, §1):
//! the results of the reference programs, functions with errors, budget and
//! depth failures with their frame stacks, internal errors, cancellation, compile-time
//! cycles, and that a run neither adds diagnostics nor changes memoized
//! results. ASTs are built by parsing and lowering source text.
#![cfg(test)]

use std::fmt::Write as _;

use std::rc::Rc;

use backseat_ast::{FunctionId, NodeId, lower};
use backseat_base::SourceMap;
use backseat_diagnostics::DiagnosticCode;
use backseat_ir::FuncId;
use backseat_sema::{
    BirBuildError, Canceled, CheckedBir, CheckedFunctionBir, Database, Definition, EvaluationError,
    EvaluationErrorKind, EvaluationInternalError, EvaluationSite, ExecutionPolicy, FrameInfo,
    InterpretError, Value,
};

/// The Milestone 1 reference program `examples/answer.bs`, without
/// compile-time code.
const ANSWER: &str = include_str!("../../../examples/answer.bs");

/// The first reference program of Milestone 2 (`comptime answer()`).
const COMPTIME_ANSWER: &str = include_str!("../../../examples/comptime-answer.bs");

/// The second reference program of Milestone 2 (`comptime let`).
const COMPTIME_LET: &str = include_str!("../../../examples/comptime-let.bs");

/// Endless recursion at runtime, without compile-time code.
const RUNTIME_RECURSION: &str =
    "function f() ~> I32 {\n    f()\n}\n\nfunction main() ~> I32 {\n    f()\n}\n";

/// A function `f` whose evaluation depends on its own result, called by
/// `main` at runtime.
const CALLS_SELF_CYCLE: &str =
    "function main() ~> I32 {\n    f()\n}\nfunction f() ~> I32 {\n    comptime f()\n}\n";

/// The cycle `f` → `g` → `f`; `main` calls `g` at runtime.
const CALLS_TWO_FUNCTION_CYCLE: &str = "function main() ~> I32 {\n    g()\n}\n\
                                        function f() ~> I32 {\n    comptime g()\n}\n\
                                        function g() ~> I32 {\n    comptime f()\n}\n";

/// A parsed and lowered file with its database.
struct Analyzed {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The database whose input is the file's AST.
    db: Database,
}

impl Analyzed {
    /// Parses and lowers `text` into a new database.
    fn new(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        Self { sources, db }
    }

    /// Parses and lowers `text` into a new database with `policy`.
    fn with_policy(text: &str, policy: ExecutionPolicy) -> Self {
        let mut analyzed = Self::new(text);
        analyzed.db.set_execution_policy(policy);
        analyzed
    }

    /// The declared function with the given name.
    fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// Interprets the function `name`.
    fn interpret(&self, name: &str) -> Result<Value, InterpretError> {
        self.db.interpret(self.function(name)).unwrap()
    }

    /// The codes of all diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
            .collect()
    }

    /// The frames of `stack` as the source text of their call and their
    /// function, innermost first; `None` for the entry frame.
    fn frames(&self, stack: &[FrameInfo]) -> Vec<Option<(String, FuncId)>> {
        stack
            .iter()
            .map(|frame| {
                assert_eq!(frame.function.is_none(), frame.call_span.is_none());
                Some((
                    self.sources.resolve(frame.call_span?).unwrap().to_owned(),
                    frame.function?,
                ))
            })
            .collect()
    }
}

/// A policy with the default call-depth limit and the step budget `steps`.
fn steps(steps: u64) -> ExecutionPolicy {
    ExecutionPolicy {
        max_steps: steps,
        ..ExecutionPolicy::default()
    }
}

/// A policy with the default step budget and the call-depth limit `limit`.
fn call_depth(limit: u32) -> ExecutionPolicy {
    ExecutionPolicy {
        max_call_depth: limit,
        ..ExecutionPolicy::default()
    }
}

/// The error of a [`InterpretError::Failed`] result.
fn failed(result: Result<Value, InterpretError>) -> EvaluationError {
    match result {
        Err(InterpretError::Failed(error)) => error,
        other => panic!("the run should have failed: {other:?}"),
    }
}

/// The error of an [`InterpretError::Internal`] result.
fn internal(result: Result<Value, InterpretError>) -> EvaluationInternalError {
    match result {
        Err(InterpretError::Internal(error)) => error,
        other => panic!("the run should be an internal error: {other:?}"),
    }
}

#[test]
fn the_reference_programs_return_42() {
    for text in [COMPTIME_ANSWER, COMPTIME_LET, ANSWER] {
        let analyzed = Analyzed::new(text);
        assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)), "{text}");
        assert_eq!(analyzed.interpret("answer"), Ok(Value::I32(42)), "{text}");
        assert_eq!(analyzed.db.diagnostics().unwrap(), [], "{text}");
    }
}

#[test]
fn runtime_calls_are_executed() {
    // The run executes the runtime calls of the entry and of the functions
    // it calls, and the transfers are the constants of their values.
    let text = "function main() ~> I32 { f() }\n\
                function f() ~> I32 { comptime g() }\n\
                function g() ~> I32 { h() }\n\
                function h() ~> I32 { 7 }\n";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(7)));
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
}

#[test]
fn interpreting_adds_no_diagnostics_and_shares_memoized_results() {
    for text in [COMPTIME_ANSWER, COMPTIME_LET, CALLS_SELF_CYCLE] {
        // Interpreting first gives the same diagnostics, BIR and values as
        // analyzing the file without interpreting.
        let interpreted = Analyzed::new(text);
        let result = interpreted.interpret("main");
        let analyzed = Analyzed::new(text);
        assert_eq!(
            interpreted.db.diagnostics().unwrap(),
            analyzed.db.diagnostics().unwrap()
        );
        assert_eq!(interpreted.db.bir().unwrap(), analyzed.db.bir().unwrap());
        // Interpreting again gives the same result and changes nothing.
        let main = interpreted.function("main");
        let before = interpreted.db.function_bir(main).unwrap();
        assert_eq!(interpreted.interpret("main"), result);
        assert_eq!(
            interpreted.db.diagnostics().unwrap(),
            analyzed.db.diagnostics().unwrap()
        );
        let after = interpreted.db.function_bir(main).unwrap();
        if let (CheckedFunctionBir::Built(before), CheckedFunctionBir::Built(after)) =
            (&before, &after)
        {
            assert!(Rc::ptr_eq(before, after));
        } else {
            assert_eq!(before, after);
        }
    }

    // The memoized values of the evaluations are those of the run's
    // functions.
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(42)));
    let ast = analyzed.db.ast();
    let tail = ast
        .block(ast.function(main).unwrap().body())
        .unwrap()
        .tail()
        .unwrap();
    assert_eq!(
        analyzed
            .db
            .comptime_value(EvaluationSite::Transfer(tail))
            .unwrap(),
        Some(Ok(Value::I32(42)))
    );
}

#[test]
fn functions_with_errors_are_not_performed() {
    // An error of the function's own.
    let analyzed = Analyzed::new("function main() ~> I32 { missing }\n");
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.codes(), ["E0005"]);

    // An error in a function that it calls: the run starts and stops at the
    // call.
    let analyzed =
        Analyzed::new("function main() ~> I32 { f() }\nfunction f() ~> I32 { missing }\n");
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.codes(), ["E0005"]);

    // A failed evaluation in its body: the failure is the evaluation's
    // diagnostic, not the run's.
    let analyzed = Analyzed::with_policy(
        "function main() ~> I32 {\n    comptime f()\n}\nfunction f() ~> I32 { f() }\n",
        call_depth(8),
    );
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.codes(), ["E0043"]);
    // The function itself can be interpreted; it fails at runtime.
    assert!(matches!(
        analyzed.interpret("f"),
        Err(InterpretError::Failed(_))
    ));
    assert_eq!(analyzed.codes(), ["E0043"]);

    // A syntax error of its own.
    let analyzed = Analyzed::new("function main() ~> I32 { 1 2 }\n");
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
}

#[test]
fn functions_on_a_compile_time_cycle_are_not_performed() {
    // Interpreting first finds the cycle while building the BIR of `f`; it
    // is reported once by the diagnostics, and the run is not performed.
    let analyzed = Analyzed::new(CALLS_SELF_CYCLE);
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.interpret("f"), Err(InterpretError::NotPerformed));
    assert_eq!(analyzed.codes(), ["E0041"]);
    assert_eq!(
        analyzed.db.diagnostics().unwrap()[0].notes(),
        ["cycle: f → f"]
    );

    for name in ["main", "f", "g"] {
        let analyzed = Analyzed::new(CALLS_TWO_FUNCTION_CYCLE);
        assert_eq!(analyzed.interpret(name), Err(InterpretError::NotPerformed));
        assert_eq!(
            analyzed.db.diagnostics().unwrap(),
            Analyzed::new(CALLS_TWO_FUNCTION_CYCLE)
                .db
                .diagnostics()
                .unwrap(),
            "{name}"
        );
        assert_eq!(
            analyzed.db.diagnostics().unwrap()[0].notes(),
            ["cycle: f → g → f"]
        );
    }
}

#[test]
fn an_exhausted_step_budget_fails_with_the_frame_stack() {
    // `main` executes the call (1), `answer` its constant (2) and return
    // (3), and `main` its return (4).
    let analyzed = Analyzed::with_policy(ANSWER, steps(4));
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)));

    let analyzed = Analyzed::with_policy(ANSWER, steps(2));
    let error = failed(analyzed.interpret("main"));
    assert_eq!(
        error.kind,
        EvaluationErrorKind::StepBudgetExhausted { budget: 2 }
    );
    assert_eq!(
        analyzed.frames(&error.stack),
        [Some(("answer()".to_owned(), FuncId::new(0))), None]
    );
    assert_eq!(
        InterpretError::Failed(error).to_string(),
        "compile-time evaluation exceeded its budget of 2 steps"
    );
    // The failure is not a diagnostic, and the program still has BIR.
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::Built(_)));
}

#[test]
fn every_run_starts_with_the_full_budgets() {
    // The evaluation of `comptime answer()` takes 4 steps and the runtime
    // body of `main` 2: neither shares its budget with the other.
    let analyzed = Analyzed::with_policy(COMPTIME_ANSWER, steps(4));
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)));
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)));
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);

    // Too small for the evaluation: `main` has no BIR.
    let analyzed = Analyzed::with_policy(COMPTIME_ANSWER, steps(3));
    assert_eq!(
        analyzed.interpret("main"),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.codes(), ["E0042"]);
}

#[test]
fn an_exceeded_call_depth_fails_with_the_frame_stack() {
    let analyzed = Analyzed::with_policy(RUNTIME_RECURSION, call_depth(4));
    let error = failed(analyzed.interpret("main"));
    assert_eq!(
        error.kind,
        EvaluationErrorKind::CallDepthExceeded { limit: 4 }
    );
    // Innermost first: the call that would exceed the limit, the frames of
    // `f`, and the entry frame of `main`.
    let f = Some(("f()".to_owned(), FuncId::new(0)));
    assert_eq!(
        analyzed.frames(&error.stack),
        [f.clone(), f.clone(), f.clone(), f, None]
    );
    let [.., in_main, _] = &error.stack[..] else {
        panic!("the stack should have frames");
    };
    let line_col = analyzed
        .sources
        .line_col(
            in_main.call_span.unwrap().file(),
            in_main.call_span.unwrap().range().start(),
        )
        .unwrap();
    assert_eq!(
        line_col.line(),
        5,
        "the outermost call is the one in `main`"
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);

    // A limit of 0 is exceeded by the entry frame itself.
    let analyzed = Analyzed::with_policy(ANSWER, call_depth(0));
    let error = failed(analyzed.interpret("main"));
    assert_eq!(
        error.kind,
        EvaluationErrorKind::CallDepthExceeded { limit: 0 }
    );
    assert_eq!(analyzed.frames(&error.stack), [None]);
}

#[test]
fn a_canceled_run_is_canceled_and_runs_after_reset() {
    // `main` has no evaluation, so its BIR is built; the interpreter stops
    // before its first step.
    let policy = ExecutionPolicy::default();
    policy.cancellation.cancel();
    let analyzed = Analyzed::with_policy(ANSWER, policy.clone());
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main), Err(Canceled));
    policy.cancellation.reset();
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)));
}

#[test]
fn a_canceled_build_of_the_entry_is_canceled() {
    // Building `main`'s BIR needs its evaluation, which is canceled.
    let policy = ExecutionPolicy::default();
    policy.cancellation.cancel();
    let analyzed = Analyzed::with_policy(COMPTIME_ANSWER, policy.clone());
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main), Err(Canceled));
    policy.cancellation.reset();
    assert_eq!(analyzed.interpret("main"), Ok(Value::I32(42)));
    assert_eq!(analyzed.db.diagnostics(), Ok(&[][..]));
}

/// Forty functions placed before a program whose node IDs must not exist in a smaller one: every
/// database also holds the `core` library (decision 0033-core-library-and-prelude, §2), whose
/// nodes follow the program's, so a smaller program's store has the low IDs of `core`.
fn padded(text: &str) -> String {
    let mut padded = String::new();
    for index in 0..40 {
        writeln!(padded, "function pad{index}() ~> I32 {{ 0 }}").unwrap();
    }
    padded.push_str(text);
    padded
}

#[test]
fn a_function_that_is_not_in_the_input_is_an_internal_error() {
    let other = Analyzed::new(&padded(ANSWER));
    let analyzed = Analyzed::new("function main() ~> I32 { 0 }\n");
    let foreign = other.function("main");
    assert!(analyzed.db.ast().function(foreign).is_none());
    let result = analyzed.db.interpret(foreign).unwrap();
    let error = internal(result.clone());
    assert!(
        matches!(
            &error,
            EvaluationInternalError::FunctionBuild { function, error }
                if *function == foreign && matches!(**error, BirBuildError::MissingNode { .. })
        ),
        "{error:?}"
    );
    // The message says "internal compiler error" once, where it is reported:
    // the nested error has no prefix, and `InterpretError::Internal` adds it.
    assert_eq!(
        error.to_string(),
        format!(
            "the function {foreign} cannot be interpreted: the AST has no node {}",
            NodeId::from(foreign)
        )
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        format!(
            "internal compiler error: the function {foreign} cannot be interpreted: the AST \
             has no node {}",
            NodeId::from(foreign)
        )
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
}

#[test]
fn not_performed_is_described() {
    assert_eq!(
        InterpretError::NotPerformed.to_string(),
        "the function or a function it calls has errors"
    );
}
