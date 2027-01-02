//! Tests of the capability gate and the intrinsic `read_env` at the level of the [`Database`]
//! (decision record 0015-capability-gate, §1–§6, §10): granted and denied reads with a
//! deterministic environment provider, the diagnostics `E0045`–`E0048` and the uses of an
//! intrinsic that type checking rejects, the read log that keeps reads from being repeated or
//! replayed, and unsupported intrinsics. Diagnostics are compared as rendered text with
//! reviewed `insta` snapshots in `tests/snapshots/`. No test reads the process environment.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::rc::Rc;

use backseat_ast::{DeclId, Expr, lower};
use backseat_base::SourceMap;
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;
use backseat_sema::{
    BlockResult, Canceled, CancellationFlag, Capability, CheckedBir, CheckedFunctionBir, Database,
    Definition, Environment, EvaluationErrorKind, EvaluationFailure, EvaluationSite,
    ExecutionPolicy, Frontend, InterpretError, Refusal, Type, Value,
};
use common::Analyzed;

/// A provider that answers like a fixed map, counts its calls and can set a cancellation flag
/// when it is called.
#[derive(Default)]
struct Provider {
    /// The variables and their values.
    variables: BTreeMap<String, OsString>,
    /// The names asked for, in call order.
    calls: RefCell<Vec<String>>,
    /// The flag to set on each call, if any.
    cancel: Option<CancellationFlag>,
}

impl Provider {
    /// A provider with the variables `variables`.
    fn new(variables: &[(&str, &str)]) -> Rc<Self> {
        Rc::new(Self {
            variables: variables
                .iter()
                .map(|&(name, value)| (name.to_owned(), OsString::from(value)))
                .collect(),
            ..Self::default()
        })
    }

    /// The names asked for, in call order.
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl Environment for Provider {
    fn variable(&self, name: &str) -> Option<OsString> {
        self.calls.borrow_mut().push(name.to_owned());
        if let Some(flag) = &self.cancel {
            flag.cancel();
        }
        self.variables.get(name).cloned()
    }
}

/// A policy that grants reading the variables `names`.
fn granting(names: &[&str]) -> ExecutionPolicy {
    ExecutionPolicy {
        capabilities: names
            .iter()
            .map(|&name| Capability::ReadEnv(name.to_owned()))
            .collect(),
        ..ExecutionPolicy::default()
    }
}

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database with the
    /// default policy and the empty environment.
    fn new(text: &str) -> Self {
        Self::parse("port.bs", text)
    }

    /// Parses and lowers `text` into a database with `policy` and the environment `provider`.
    fn with(text: &str, policy: ExecutionPolicy, provider: Rc<dyn Environment>) -> Self {
        let mut analyzed = Self::new(text);
        analyzed.db.set_execution_policy(policy);
        analyzed.db.set_environment(provider);
        analyzed
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The source text of the primary label of `diagnostic` and its message.
    fn primary(&self, diagnostic: &Diagnostic) -> (&str, String) {
        let label = diagnostic.primary_label().unwrap();
        (
            self.sources.resolve(label.span()).unwrap(),
            label.message().unwrap_or_default().to_owned(),
        )
    }

    /// The value of the transfer that is the tail expression of the function `name`.
    fn tail_value(&self, name: &str) -> Result<Value, EvaluationFailure> {
        let Some(Definition::Function(function)) = self.db.lookup(name).unwrap() else {
            panic!("no function `{name}`");
        };
        let function = self.db.ast().function(function).unwrap();
        let tail = self
            .db
            .ast()
            .block(function.body())
            .unwrap()
            .tail()
            .unwrap();
        self.db
            .comptime_value(EvaluationSite::Transfer(tail))
            .unwrap()
            .unwrap()
    }

    /// The value that `main` returns when the interpreter runs it.
    fn interpret_main(&self) -> Result<Value, InterpretError> {
        let Some(Definition::Function(main)) = self.db.lookup("main").unwrap() else {
            panic!("no `main`");
        };
        self.db.interpret(main).unwrap()
    }
}

/// `port` reads `PORT`; a block calls it, so `port` is not reachable at runtime (the example
/// of decision 0015 without its injection, which `tests/inject.rs` covers).
const PORT_BLOCK: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

comptime {
    port();
}

function main() ~> I32 {
    0
}
";

/// `main` returns `PORT` read at compile time through `port`.
const PORT_TRANSFER: &str = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

function main() ~> I32 {
    comptime port()
}
";

// --- Granted reads -------------------------------------------------------------------------

#[test]
fn a_granted_read_returns_the_value_of_the_provider() {
    let provider = Provider::new(&[("PORT", "8080"), ("HOST", "7")]);
    let analyzed = Analyzed::with(
        PORT_TRANSFER,
        granting(&["PORT"]),
        Rc::<Provider>::clone(&provider),
    );
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(8080)));
    // Only the granted variable is read, once.
    assert_eq!(provider.calls(), ["PORT"]);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("expected BIR");
    };
    insta::assert_snapshot!(program.dump());
}

#[test]
fn a_granted_read_in_a_block_commits_the_block() {
    let provider = Provider::new(&[("PORT", "-12")]);
    let analyzed = Analyzed::with(
        PORT_BLOCK,
        granting(&["PORT"]),
        Rc::<Provider>::clone(&provider),
    );
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert_eq!(outcomes[0].result(), &BlockResult::Committed);
    assert_eq!(provider.calls(), ["PORT"]);
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::Built(_)));
}

#[test]
fn trivia_around_the_name_has_no_meaning() {
    let text =
        "function main() ~> I32 {\n    comptime read_env(`{ /* the port */ PORT // here\n }`)\n}\n";
    let provider = Provider::new(&[("PORT", "2147483647")]);
    let analyzed = Analyzed::with(text, granting(&["PORT"]), provider);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(i32::MAX)));
}

#[test]
fn the_name_can_come_from_a_binding_or_a_call() {
    // A `comptime let` binding and the result of a call, copied into the intrinsic call.
    let text = "\
function name() ~> TokenSequence {
    `{ PORT }`
}

function main() ~> I32 {
    comptime let tokens = name();
    comptime let bound = read_env(tokens);
    comptime read_env(name())
}
";
    let provider = Provider::new(&[("PORT", "5")]);
    let analyzed = Analyzed::with(text, granting(&["PORT"]), Rc::<Provider>::clone(&provider));
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(5)));
    assert_eq!(provider.calls(), ["PORT"]);
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.dump())
        .collect();
    insta::assert_snapshot!(units.join("\n"));
}

#[test]
fn a_function_reading_a_variable_has_bir_with_an_intrinsic_terminator() {
    let analyzed = Analyzed::new(PORT_BLOCK);
    let Some(Definition::Function(port)) = analyzed.db.lookup("port").unwrap() else {
        panic!("no `port`");
    };
    let CheckedFunctionBir::Built(bir) = analyzed.db.function_bir(port).unwrap() else {
        panic!("expected BIR of `port`");
    };
    assert_eq!(
        bir.dump(),
        "\
function port() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = intrinsic read_env(const tokens0) on_return bb1
    bb1:
        return
}
"
    );
}

// --- Denied reads --------------------------------------------------------------------------

#[test]
fn a_denied_read_in_a_block_reports_e0045_and_rolls_the_block_back() {
    let provider = Provider::new(&[("PORT", "8080")]);
    let analyzed = Analyzed::with(
        PORT_BLOCK,
        ExecutionPolicy::default(),
        Rc::<Provider>::clone(&provider),
    );
    assert_eq!(analyzed.codes(), ["E0045"]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "reading the environment variable `PORT` at compile time is not permitted"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        (
            "read_env(`{ PORT }`)",
            "needs the capability `ReadEnv(PORT)`".to_owned()
        )
    );
    assert!(matches!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        BlockResult::RolledBack { .. }
    ));
    // The gate denies without asking the provider.
    assert_eq!(provider.calls(), Vec::<String>::new());
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_frontend_chooses_the_note_and_help_of_e0045() {
    // The driver's setting is the default: the note names the driver API, and the help the
    // capability to grant (decision 0015 §10, unchanged by decision 0028 §7).
    let mut analyzed = Analyzed::new(PORT_BLOCK);
    assert_eq!(analyzed.db.frontend(), Frontend::Driver);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.notes(),
        [
            "capabilities are granted through the execution policy of the driver API; the \
          command line grants none"
        ]
    );
    assert_eq!(
        diagnostic.help(),
        ["grant `Capability::ReadEnv(\"PORT\")` to read `PORT`"]
    );
    // In the language server, the note says that nothing is granted, without help (decision
    // 0028 §7); setting the input starts a new revision.
    let revision = analyzed.db.revision();
    analyzed.db.set_frontend(Frontend::LanguageServer);
    assert!(analyzed.db.revision() > revision);
    assert_eq!(analyzed.db.frontend(), Frontend::LanguageServer);
    assert_eq!(analyzed.codes(), ["E0045"]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "reading the environment variable `PORT` at compile time is not permitted"
    );
    assert_eq!(
        diagnostic.notes(),
        ["the language server grants no capabilities"]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    insta::assert_snapshot!(analyzed.rendered());
    // An initialization keeps its own note in the language server (decision 0026 §16).
    let mut analyzed = Analyzed::new(
        "init {\n    read_env(`{ PORT }`);\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
    );
    analyzed.db.set_frontend(Frontend::LanguageServer);
    let notes: Vec<Vec<String>> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.notes().to_vec())
        .collect();
    assert_eq!(
        notes,
        [vec!["initializations are granted nothing".to_owned()]]
    );
}

#[test]
fn a_denied_read_in_an_evaluation_fails_the_evaluation() {
    let analyzed =
        Analyzed::new("function main() ~> I32 {\n    comptime read_env(`{ PORT }`)\n}\n");
    assert_eq!(analyzed.tail_value("main"), Err(EvaluationFailure::Failed));
    assert_eq!(analyzed.codes(), ["E0045"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_grant_of_another_variable_does_not_grant_the_read() {
    let provider = Provider::new(&[("PORT", "8080")]);
    let analyzed = Analyzed::with(
        PORT_TRANSFER,
        granting(&["HOST", "port", "PORT "]),
        Rc::<Provider>::clone(&provider),
    );
    assert_eq!(analyzed.codes(), ["E0045"]);
    assert_eq!(provider.calls(), Vec::<String>::new());
}

// --- Failed reads --------------------------------------------------------------------------

#[test]
fn an_unset_variable_reports_e0046() {
    let analyzed = Analyzed::with(PORT_TRANSFER, granting(&["PORT"]), Provider::new(&[]));
    assert_eq!(analyzed.tail_value("main"), Err(EvaluationFailure::Failed));
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0046");
    assert_eq!(
        diagnostic.message(),
        "environment variable `PORT` is not set"
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_value_that_is_not_an_i32_reports_e0046_without_showing_the_value() {
    for value in [
        "",
        "secret",
        "+1",
        " 1",
        "1_000",
        "0x10",
        "2147483648",
        "-2147483649",
    ] {
        let analyzed = Analyzed::with(
            PORT_TRANSFER,
            granting(&["PORT"]),
            Provider::new(&[("PORT", value)]),
        );
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0046", "{value:?}");
        assert_eq!(
            diagnostic.message(),
            "the value of the environment variable `PORT` is not an `I32`"
        );
        assert_eq!(
            diagnostic.help(),
            ["set `PORT` to a decimal integer from -2147483648 to 2147483647"]
        );
        if ["secret", "1_000", "0x10"].contains(&value) {
            assert!(!analyzed.rendered().contains(value), "{value:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_value_that_is_not_unicode_reports_e0046() {
    use std::os::unix::ffi::OsStringExt;

    let provider = Rc::new(Provider {
        variables: BTreeMap::from([("PORT".to_owned(), OsString::from_vec(vec![0x38, 0xff]))]),
        ..Provider::default()
    });
    let analyzed = Analyzed::with(PORT_TRANSFER, granting(&["PORT"]), provider);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0046");
    assert_eq!(
        diagnostic.message(),
        "the value of the environment variable `PORT` is not valid Unicode"
    );
}

#[test]
fn an_argument_that_is_not_one_identifier_reports_e0047() {
    for argument in [
        "`{ }`",
        "`{ 42 }`",
        "`{ PORT HOST }`",
        "`{ function }`",
        "`{ `{ PORT }` }`",
    ] {
        let text = format!("function main() ~> I32 {{\n    comptime read_env({argument})\n}}\n");
        let provider = Provider::new(&[("PORT", "1")]);
        let analyzed = Analyzed::with(&text, granting(&["PORT"]), Rc::<Provider>::clone(&provider));
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0047", "{argument}");
        assert_eq!(
            diagnostic.message(),
            "the argument of `read_env` is not a single identifier"
        );
        assert_eq!(provider.calls(), Vec::<String>::new());
    }
    let analyzed = Analyzed::new("function main() ~> I32 {\n    comptime read_env(`{ 42 }`)\n}\n");
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_argument_is_checked_before_the_gate() {
    // Without any grant, a malformed argument reports its form, not a denial.
    let analyzed = Analyzed::new("function main() ~> I32 {\n    comptime read_env(`{ 1 }`)\n}\n");
    assert_eq!(analyzed.codes(), ["E0047"]);
}

#[test]
fn interpreting_a_function_that_reads_fails_with_the_refusal() {
    // `main` calls `read_env` at runtime (`E0048`), but its BIR is built, so the interpreter
    // can run it; the read goes through the gate like an evaluation.
    let text = "function main() ~> I32 {\n    read_env(`{ PORT }`)\n}\n";
    let analyzed = Analyzed::new(text);
    let Err(InterpretError::Failed(error)) = analyzed.interpret_main() else {
        panic!("expected a failed run");
    };
    assert_eq!(
        error.kind,
        EvaluationErrorKind::Host(Refusal::Denied(Capability::ReadEnv("PORT".to_owned())))
    );
    let analyzed = Analyzed::with(text, granting(&["PORT"]), Provider::new(&[]));
    let Err(InterpretError::Failed(error)) = analyzed.interpret_main() else {
        panic!("expected a failed run");
    };
    assert_eq!(error.kind, EvaluationErrorKind::Host(Refusal::Rejected));
    let analyzed = Analyzed::with(text, granting(&["PORT"]), Provider::new(&[("PORT", "42")]));
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(42)));
}

// --- The read log --------------------------------------------------------------------------

#[test]
fn reads_of_a_name_in_a_revision_ask_the_provider_once() {
    // Two evaluations and a block read `PORT`; a second variable is unset, and its answer is
    // recorded too.
    let text = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

comptime {
    port();
}

function a() ~> I32 {
    comptime port()
}

function b() ~> I32 {
    comptime read_env(`{ PORT }`)
}

function c() ~> I32 {
    comptime read_env(`{ HOST }`)
}

function d() ~> I32 {
    comptime read_env(`{ HOST }`)
}

function main() ~> I32 {
    0
}
";
    let provider = Provider::new(&[("PORT", "8080")]);
    let analyzed = Analyzed::with(
        text,
        granting(&["PORT", "HOST"]),
        Rc::<Provider>::clone(&provider),
    );
    assert_eq!(analyzed.tail_value("a"), Ok(Value::I32(8080)));
    assert_eq!(analyzed.tail_value("b"), Ok(Value::I32(8080)));
    assert_eq!(analyzed.codes(), ["E0046", "E0046"]);
    assert_eq!(provider.calls(), ["PORT", "HOST"]);
}

#[test]
fn a_rolled_back_block_keeps_its_reads() {
    // The first block reads `PORT` and then fails; the second block reads the recorded answer.
    let text = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

function fail() ~> I32 {
    read_env(`{ MISSING }`)
}

comptime {
    port();
    fail();
}

comptime {
    port();
}

function main() ~> I32 {
    0
}
";
    let provider = Provider::new(&[("PORT", "8080")]);
    let analyzed = Analyzed::with(
        text,
        granting(&["PORT", "MISSING"]),
        Rc::<Provider>::clone(&provider),
    );
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert!(matches!(
        outcomes[0].result(),
        BlockResult::RolledBack { .. }
    ));
    assert_eq!(outcomes[1].result(), &BlockResult::Committed);
    assert_eq!(analyzed.codes(), ["E0046"]);
    assert_eq!(provider.calls(), ["PORT", "MISSING"]);
}

#[test]
fn a_canceled_block_reads_the_recorded_answer_when_it_runs_again() {
    // The provider cancels the analysis when it is called, so the block's run is canceled
    // right after its read. After the reset, the block runs again from the start and takes the
    // recorded answer: the provider is not called again, so the run is not canceled again.
    let policy = granting(&["PORT"]);
    let provider = Rc::new(Provider {
        variables: BTreeMap::from([("PORT".to_owned(), OsString::from("8080"))]),
        cancel: Some(policy.cancellation.clone()),
        ..Provider::default()
    });
    let analyzed = Analyzed::with(PORT_BLOCK, policy.clone(), Rc::<Provider>::clone(&provider));
    assert_eq!(analyzed.db.block_outcomes(), Err(Canceled));
    assert_eq!(provider.calls(), ["PORT"]);
    policy.cancellation.reset();
    assert_eq!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        &BlockResult::Committed
    );
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(provider.calls(), ["PORT"]);
}

#[test]
fn a_new_revision_reads_again() {
    let first = Provider::new(&[("PORT", "1")]);
    let mut analyzed = Analyzed::with(
        PORT_TRANSFER,
        granting(&["PORT"]),
        Rc::<Provider>::clone(&first),
    );
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(1)));
    // A changed policy: the same provider is asked again.
    analyzed
        .db
        .set_execution_policy(granting(&["PORT", "HOST"]));
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(1)));
    assert_eq!(first.calls(), ["PORT", "PORT"]);
    // A changed provider: its answer is used.
    let second = Provider::new(&[("PORT", "2")]);
    analyzed.db.set_environment(Rc::<Provider>::clone(&second));
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(2)));
    assert_eq!(second.calls(), ["PORT"]);
    // A changed input.
    let text = format!("{PORT_TRANSFER}\n");
    let mut sources = SourceMap::new();
    let file = sources.add("port.bs", &text).unwrap();
    let parse = backseat_syntax::parse(file, &text).unwrap();
    analyzed
        .db
        .set_input(&text, lower(&parse).unwrap(), parse.diagnostics().clone());
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(2)));
    assert_eq!(second.calls(), ["PORT", "PORT"]);
}

#[test]
fn a_fixed_map_is_an_environment() {
    let map = BTreeMap::from([("PORT".to_owned(), "443".to_owned())]);
    let analyzed = Analyzed::with(PORT_TRANSFER, granting(&["PORT"]), Rc::new(map));
    assert_eq!(analyzed.tail_value("main"), Ok(Value::I32(443)));
}

#[test]
fn a_new_database_has_an_empty_environment_and_grants_nothing() {
    let analyzed = Analyzed::new(PORT_TRANSFER);
    assert_eq!(analyzed.db.execution_policy().capabilities, BTreeSet::new());
    assert_eq!(analyzed.codes(), ["E0045"]);
    let mut analyzed = Analyzed::new(PORT_TRANSFER);
    analyzed.db.set_execution_policy(granting(&["PORT"]));
    assert_eq!(analyzed.codes(), ["E0046"]);
}

// --- Runtime calls (`E0048`) ---------------------------------------------------------------

#[test]
fn a_read_reachable_at_runtime_reports_e0048() {
    // `main → port`, independent of the policy; the literal in the argument is not reported
    // again.
    let text = "\
function port() ~> I32 {
    read_env(`{ PORT }`)
}

function main() ~> I32 {
    port()
}
";
    for policy in [ExecutionPolicy::default(), granting(&["PORT"])] {
        let analyzed = Analyzed::with(text, policy, Provider::new(&[("PORT", "1")]));
        assert_eq!(analyzed.codes(), ["E0048"]);
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    }
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "`read_env` can only be called at compile time"
    );
    assert_eq!(
        diagnostic.help(),
        ["call it from a compile-time block or a `comptime` expression, e.g. `comptime port()`"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_read_in_main_suggests_reading_it_at_compile_time() {
    let analyzed = Analyzed::new("function main() ~> I32 {\n    read_env(`{ PORT }`)\n}\n");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(diagnostic.notes(), ["runtime call chain: main"]);
    assert_eq!(
        diagnostic.help(),
        [
            "call it from a compile-time block or a `comptime` expression, \
             e.g. `comptime read_env(`{ PORT }`)`"
        ]
    );
    // A helper that does not return `I32` can't be transferred; the call is suggested.
    let analyzed = Analyzed::new(
        "function show() ~> Unit {\n    read_env(`{ PORT }`);\n}\nfunction main() ~> I32 {\n    show();\n    0\n}\n",
    );
    assert_eq!(
        analyzed.single_diagnostic().help(),
        [
            "call it from a compile-time block or a `comptime` expression, \
             e.g. `comptime read_env(`{ PORT }`)`"
        ]
    );
}

#[test]
fn reads_in_compile_time_contexts_and_unreachable_functions_are_not_e0048() {
    let text = "\
function unused() ~> I32 {
    read_env(`{ PORT }`)
}

function main() ~> I32 {
    comptime let port = read_env(`{ PORT }`);
    comptime read_env(`{ PORT }`)
}
";
    let analyzed = Analyzed::with(text, granting(&["PORT"]), Provider::new(&[("PORT", "3")]));
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("expected BIR");
    };
    // `unused` is checked, but `main` does not reach it at runtime, so it is not lowered
    // (decision 0033-core-library-and-prelude, §14).
    assert_eq!(program.functions().count(), 1);
}

// --- Names and types -----------------------------------------------------------------------

#[test]
fn read_env_is_an_intrinsic_of_the_built_in_scope() {
    let analyzed = Analyzed::new(PORT_BLOCK);
    assert_eq!(
        analyzed.db.lookup("read_env").unwrap(),
        Some(Definition::Intrinsic(Intrinsic::ReadEnv))
    );
    // The call has type `I32`; the name itself is no value.
    let Some(Definition::Function(port)) = analyzed.db.lookup("port").unwrap() else {
        panic!("no `port`");
    };
    let function = analyzed.db.ast().function(port).unwrap();
    let tail = analyzed
        .db
        .ast()
        .block(function.body())
        .unwrap()
        .tail()
        .unwrap();
    assert_eq!(analyzed.db.type_of(tail).unwrap(), Some(Type::I32));
    let Some(Expr::Call { callee, .. }) = analyzed.db.ast().expr(tail) else {
        panic!("expected a call");
    };
    assert_eq!(
        analyzed.db.resolve_name(*callee).unwrap(),
        Some(Definition::Intrinsic(Intrinsic::ReadEnv))
    );
    assert_eq!(analyzed.db.type_of(*callee).unwrap(), Some(Type::Error));
}

#[test]
fn a_declared_function_named_read_env_takes_precedence() {
    let text = "function read_env() ~> I32 { 7 }\nfunction main() ~> I32 { read_env() }\n";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert!(matches!(
        analyzed.db.lookup("read_env").unwrap(),
        Some(Definition::Function(_))
    ));
}

#[test]
fn an_unsupported_intrinsic_is_an_unresolved_name() {
    // There is no fallback to the host for unknown names (decision 0015 §5): the call never
    // reaches the interpreter, so the provider is never asked.
    let text = "function main() ~> I32 {\n    comptime read_environment(`{ PORT }`)\n}\n";
    let provider = Provider::new(&[("PORT", "1")]);
    let analyzed = Analyzed::with(text, granting(&["PORT"]), Rc::<Provider>::clone(&provider));
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(
        diagnostic.message(),
        "cannot find `read_environment` in this file"
    );
    assert_eq!(
        analyzed.tail_value("main"),
        Err(EvaluationFailure::NotPerformed)
    );
    assert_eq!(provider.calls(), Vec::<String>::new());
}

#[test]
fn the_arithmetic_intrinsics_are_not_visible_to_programs() {
    // `core` declares them without `export` (decision 0033-core-library-and-prelude, §4).
    for name in ["add_i32", "sub_i32", "mul_i32", "neg_i32"] {
        let text = format!("function main() ~> I32 {{\n    {name}(1, 2)\n}}\n");
        let analyzed = Analyzed::new(&text);
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0005", "{name}");
        assert_eq!(
            diagnostic.message(),
            format!("cannot find `{name}` in this file")
        );
        assert_eq!(analyzed.db.lookup(name).unwrap(), None, "{name}");
        // A program can declare such a name itself.
        let text = format!(
            "function {name}(a: I32, b: I32) ~> I32 {{ b }}\n\
             function main() ~> I32 {{ {name}(1, 2) }}\n"
        );
        let analyzed = Analyzed::new(&text);
        assert_eq!(analyzed.codes(), Vec::<&str>::new(), "{name}");
        assert!(matches!(
            analyzed.db.lookup(name).unwrap(),
            Some(Definition::Function(_))
        ));
        let Some(Definition::Function(main)) = analyzed.db.lookup("main").unwrap() else {
            panic!("`main` is a function");
        };
        assert_eq!(analyzed.db.interpret(main), Ok(Ok(Value::I32(2))), "{name}");
    }
}

#[test]
fn an_intrinsic_used_as_a_value_reports_e0008() {
    let text = "\
function main() ~> I32 {
    comptime let r = read_env;
    read_env;
    0
}
";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.codes(), ["E0008", "E0008"]);
    let diagnostic = &analyzed.db.diagnostics().unwrap()[0];
    assert_eq!(diagnostic.message(), "intrinsic `read_env` is not a value");
    assert_eq!(
        analyzed.primary(diagnostic),
        ("read_env", "intrinsics can only be called".to_owned())
    );
    assert_eq!(diagnostic.help(), ["call it: `read_env(…)`"]);
}

#[test]
fn an_intrinsic_named_by_a_path_used_as_a_value_reports_e0008() {
    // Regression test for #526: `core::same_type` as a value passed `check` and made the BIR
    // builder fail. Each position where the plain name is `E0008` is `E0008` for the path too:
    // compile-time and runtime statements, a binding and the arguments of a function and of an
    // intrinsic.
    let text = "\
function id(x: I32) ~> I32 {
    x
}

function main() ~> I32 {
    comptime core::same_type;
    core::read_env;
    comptime let r = core::read_env;
    id(core::read_env);
    comptime same_type(core::I32, core::field_count);
    comptime core::same_type(core::I32, core::I32)
}
";
    let analyzed = Analyzed::new(text);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let found: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().unwrap().as_str(),
                diagnostic.message(),
                analyzed.primary(diagnostic),
                diagnostic.help().to_vec(),
            )
        })
        .collect();
    let expected = |intrinsic: &str, path: &'static str| {
        (
            "E0008",
            format!("intrinsic `{intrinsic}` is not a value"),
            (path, "intrinsics can only be called".to_owned()),
            vec![format!("call it: `{path}(…)`")],
        )
    };
    let expected = [
        expected("same_type", "core::same_type"),
        expected("read_env", "core::read_env"),
        expected("read_env", "core::read_env"),
        expected("read_env", "core::read_env"),
        expected("field_count", "core::field_count"),
    ];
    assert_eq!(found.len(), expected.len(), "{diagnostics:#?}");
    for (found, expected) in found.iter().zip(&expected) {
        assert_eq!(found.0, expected.0);
        assert_eq!(found.1, expected.1);
        assert_eq!(found.2, expected.2);
        assert_eq!(found.3, expected.3);
    }
}

#[test]
fn an_intrinsic_named_by_a_path_in_a_type_position_is_e0007_only() {
    // The path is a type position there, not a value: no `E0008` beside the `E0007` (#526).
    let analyzed =
        Analyzed::new("function f() ~> core::read_env { 1 }\nfunction main() ~> I32 { 0 }\n");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0007");
}

#[test]
fn an_intrinsic_as_a_return_type_reports_e0007() {
    let analyzed = Analyzed::new("function f() ~> read_env { 1 }\nfunction main() ~> I32 { 0 }\n");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0007");
    assert_eq!(
        diagnostic.message(),
        "expected a type, found intrinsic `read_env`"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ("read_env", "expected a type, found an intrinsic".to_owned())
    );
    let no_notes: &[String] = &[];
    assert_eq!(diagnostic.notes(), no_notes);
}

#[test]
fn arguments_of_the_wrong_type_report_e0012() {
    let analyzed =
        Analyzed::new("comptime {\n    read_env(42);\n}\nfunction main() ~> I32 { 0 }\n");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0012");
    assert_eq!(
        diagnostic.message(),
        "mismatched types: expected `TokenSequence`, found `I32`"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ("42", "expected `TokenSequence`".to_owned())
    );
    assert_eq!(
        diagnostic.notes(),
        ["the parameter of `read_env` has type `TokenSequence`"]
    );
    // The block is not performed.
    assert_eq!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        &BlockResult::NotPerformed
    );
    // An argument with the error type reports nothing more.
    let analyzed =
        Analyzed::new("comptime {\n    read_env(missing);\n}\nfunction main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.codes(), ["E0005"]);
}

#[test]
fn a_wrong_number_of_arguments_reports_e0010() {
    for (arguments, supplied) in [
        ("", "0 arguments were supplied"),
        ("`{ A }`, `{ B }`", "2 arguments were supplied"),
    ] {
        let text = format!(
            "comptime {{\n    read_env({arguments});\n}}\nfunction main() ~> I32 {{ 0 }}\n"
        );
        let analyzed = Analyzed::new(&text);
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0010");
        assert_eq!(
            diagnostic.message(),
            format!("intrinsic `read_env` takes 1 argument but {supplied}")
        );
        assert_eq!(
            analyzed.primary(diagnostic),
            (
                format!("({arguments})").as_str(),
                "expected 1 argument".to_owned()
            )
        );
    }
}

#[test]
fn blocks_are_numbered_in_the_program() {
    // Sanity check of the test file: `PORT_BLOCK` has one block between two functions.
    let analyzed = Analyzed::new(PORT_BLOCK);
    let ast = analyzed.db.ast();
    let decls: Vec<bool> = ast
        .decls(ast.modules().next().unwrap())
        .map(|decl| matches!(decl, DeclId::ComptimeBlock(_)))
        .collect();
    assert_eq!(decls, [false, true, false]);
}

/// A provider whose calls are only counted, for checking that nothing is read.
struct Untouchable(Cell<usize>);

impl Environment for Untouchable {
    fn variable(&self, _name: &str) -> Option<OsString> {
        self.0.set(self.0.get().saturating_add(1));
        None
    }
}

#[test]
fn a_program_without_reads_never_asks_the_provider() {
    let provider = Rc::new(Untouchable(Cell::new(0)));
    let analyzed = Analyzed::with(
        "comptime { 1; }\nfunction main() ~> I32 { comptime 2 }\n",
        granting(&["PORT"]),
        Rc::<Untouchable>::clone(&provider),
    );
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(provider.0.get(), 0);
}

#[test]
fn a_malformed_argument_list_reports_only_the_syntax_error() {
    // The parser reports the missing `)`; the number of arguments may be wrong, so neither the
    // count nor the types are checked.
    let text = "comptime {\n    read_env(`{ A }` `{ B }`);\n}\nfunction main() ~> I32 { 0 }\n";
    let mut sources = SourceMap::new();
    let file = sources.add("port.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    assert_ne!(parse.diagnostics().as_slice(), []);
    let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
    assert_eq!(db.semantic_diagnostics().unwrap(), []);
}
