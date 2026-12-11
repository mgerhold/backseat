//! Tests of compile-time evaluation (decision records
//! 0009-compile-time-expressions, §9, 0010-interpreter-and-host-interface,
//! §4–§8, and 0011-execution-policy): the values of evaluation sites, the
//! constants in the runtime BIR, nested evaluations, cycles (`E0041`), the
//! budgets (`E0042`, `E0043`) with their call-stack labels, the execution
//! policy as an input of the database, and cancellation. Diagnostics are
//! compared as rendered text with reviewed `insta` snapshots in
//! `tests/snapshots/`. ASTs are built by parsing and lowering source text.
#![cfg(test)]

use backseat_ast::{Expr, FunctionId, Stmt, lower};
use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_ir::FuncId;
use backseat_sema::{
    Canceled, CheckedBir, CheckedFunctionBir, Database, Definition, EvaluationFailure,
    EvaluationSite, ExecutionPolicy, Value,
};

/// The first reference program of Milestone 2 (`comptime answer()`).
const COMPTIME_ANSWER: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer()\n}\n";

/// The second reference program of Milestone 2 (`comptime let`).
const COMPTIME_LET: &str = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n";

/// The endless recursion of the example of decision 0011.
const RECURSION: &str =
    "function f() ~> I32 {\n    f()\n}\n\nfunction main() ~> I32 {\n    comptime f()\n}\n";

/// The self-cycle of the example of decision 0010.
const SELF_CYCLE: &str =
    "function main() ~> I32 { 0 }\nfunction f() ~> I32 {\n    comptime f()\n}\n";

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
        match self.db.lookup(name) {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The evaluation sites of the function `name`: its statements, then a
    /// transfer as its tail expression.
    fn sites(&self, name: &str) -> Vec<EvaluationSite> {
        let ast = self.db.ast();
        let block = ast
            .block(ast.function(self.function(name)).unwrap().body())
            .unwrap();
        let mut sites: Vec<EvaluationSite> = block
            .statements()
            .iter()
            .map(|&statement| EvaluationSite::Binding(statement))
            .collect();
        if let Some(tail) = block.tail()
            && matches!(ast.expr(tail), Some(Expr::Comptime { .. }))
        {
            sites.push(EvaluationSite::Transfer(tail));
        }
        sites
    }

    /// The only evaluation site of the function `name`.
    fn site(&self, name: &str) -> EvaluationSite {
        let [site] = self.sites(name)[..] else {
            panic!("`{name}` should have one evaluation site");
        };
        site
    }

    /// The value of the only evaluation site of the function `name`.
    fn value(&self, name: &str) -> Result<Value, EvaluationFailure> {
        self.db.comptime_value(self.site(name)).unwrap().unwrap()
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

    /// The diagnostics of the file, rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.db.diagnostics().unwrap(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The BIR dump of the program, which must be built.
    fn dump(&self) -> String {
        let CheckedBir::Built(program) = self.db.bir().unwrap() else {
            panic!("the program should have BIR: {:?}", self.db.bir().unwrap());
        };
        assert_eq!(program.validate(), Ok(()));
        program.dump()
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The source text of the secondary labels of `diagnostic`, with their
    /// messages.
    fn secondary_labels(&self, diagnostic: &Diagnostic) -> Vec<(String, String)> {
        diagnostic
            .secondary_labels()
            .iter()
            .map(|label| {
                (
                    self.sources.resolve(label.span()).unwrap().to_owned(),
                    label.message().to_owned(),
                )
            })
            .collect()
    }
}

/// A policy with the default step budget and the call-depth limit `limit`.
fn call_depth(limit: u32) -> ExecutionPolicy {
    ExecutionPolicy {
        max_call_depth: limit,
        ..ExecutionPolicy::default()
    }
}

#[test]
fn comptime_answer_dump() {
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let dump = analyzed.dump();
    insta::assert_snapshot!(dump);
    let main = dump.split("function fn1 main").nth(1).unwrap();
    assert!(main.contains("%0 = const 42: I32"), "{dump}");
    assert!(!main.contains("call"), "{dump}");
}

#[test]
fn comptime_let_dump() {
    let analyzed = Analyzed::new(COMPTIME_LET);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let dump = analyzed.dump();
    insta::assert_snapshot!(dump);
    // The runtime body of `main` is the same as in the first program.
    assert_eq!(dump, Analyzed::new(COMPTIME_ANSWER).dump());
}

#[test]
fn the_reference_programs_evaluate_to_42() {
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));

    let analyzed = Analyzed::new(COMPTIME_LET);
    let [binding, transfer] = analyzed.sites("main")[..] else {
        panic!("expected two sites");
    };
    assert_eq!(
        analyzed.db.comptime_value(binding).unwrap(),
        Some(Ok(Value::I32(42)))
    );
    assert_eq!(
        analyzed.db.comptime_value(transfer).unwrap(),
        Some(Ok(Value::I32(42)))
    );
}

#[test]
fn the_transfer_is_a_constant_with_the_span_of_the_comptime_expression() {
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    let CheckedFunctionBir::Built(main) =
        analyzed.db.function_bir(analyzed.function("main")).unwrap()
    else {
        panic!("`main` should have BIR");
    };
    let block = main.blocks().next().unwrap().1;
    let span = block.statements[0].span.unwrap();
    assert_eq!(analyzed.sources.resolve(span).unwrap(), "comptime answer()");
}

#[test]
fn querying_a_value_first_gives_the_same_results() {
    // A site is evaluated at most once per revision, whichever query asks
    // first; its earlier sites are evaluated before it.
    let analyzed = Analyzed::new(COMPTIME_LET);
    let [binding, transfer] = analyzed.sites("main")[..] else {
        panic!("expected two sites");
    };
    assert_eq!(
        analyzed.db.comptime_value(transfer).unwrap(),
        Some(Ok(Value::I32(42)))
    );
    assert_eq!(
        analyzed.db.comptime_value(binding).unwrap(),
        Some(Ok(Value::I32(42)))
    );
    assert_eq!(analyzed.dump(), Analyzed::new(COMPTIME_LET).dump());
}

#[test]
fn bindings_hold_values_and_functions_and_may_shadow() {
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\n\
         function main() ~> I32 {\n    \
         comptime let f = answer;\n    \
         comptime let g = f;\n    \
         comptime let answer = answer();\n    \
         comptime let answer = answer;\n    \
         comptime answer\n}\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let values: Vec<_> = analyzed
        .sites("main")
        .into_iter()
        .map(|site| analyzed.db.comptime_value(site).unwrap().unwrap())
        .collect();
    let answer = Value::Function(FuncId::new(0));
    assert_eq!(
        values,
        [
            Ok(answer),
            Ok(answer),
            Ok(Value::I32(42)),
            Ok(Value::I32(42)),
            Ok(Value::I32(42))
        ]
    );
    // Bindings leave nothing in the runtime body.
    let dump = analyzed.dump();
    let main = dump.split("function fn1 main").nth(1).unwrap();
    assert_eq!(main.matches("const").count(), 1, "{dump}");
}

#[test]
fn comptime_value_is_none_for_ids_that_are_no_evaluation_sites() {
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\n\
         function main() ~> I32 {\n    comptime let x = comptime answer();\n    comptime x\n}\n",
    );
    let ast = analyzed.db.ast();
    // A nested `comptime` (reported by the parser) is no site.
    let EvaluationSite::Binding(statement) = analyzed.sites("main")[0] else {
        panic!("expected a binding");
    };
    let Some(Stmt::ComptimeLet { initializer, .. }) = ast.stmt(statement) else {
        panic!("expected a statement");
    };
    assert!(matches!(
        ast.expr(*initializer),
        Some(Expr::Comptime { .. })
    ));
    assert_eq!(
        analyzed
            .db
            .comptime_value(EvaluationSite::Transfer(*initializer))
            .unwrap(),
        None
    );

    // Neither is an expression other than a transfer, nor a node that does
    // not exist in the input.
    let answer_tail = ast
        .block(ast.function(analyzed.function("answer")).unwrap().body())
        .unwrap()
        .tail()
        .unwrap();
    assert_eq!(
        analyzed
            .db
            .comptime_value(EvaluationSite::Transfer(answer_tail))
            .unwrap(),
        None
    );
    let other = Analyzed::new("function main() ~> I32 { 0 }");
    assert_eq!(
        other.db.comptime_value(analyzed.sites("main")[0]).unwrap(),
        None
    );
}

#[test]
fn compile_time_code_in_a_function_called_at_compile_time_is_evaluated() {
    // `answer` contains a transfer and a binding; `main` calls it at compile
    // time, which builds `answer` (evaluating its sites) on demand.
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    comptime answer()\n}\n\
         function answer() ~> I32 {\n    comptime let base = forty_two();\n    comptime base\n}\n\
         function forty_two() ~> I32 {\n    comptime base()\n}\n\
         function base() ~> I32 {\n    42\n}\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
    assert_eq!(analyzed.value("forty_two"), Ok(Value::I32(42)));
    insta::assert_snapshot!(analyzed.dump());
}

#[test]
fn evaluations_in_functions_that_are_never_called_are_performed() {
    // Decision 0009 §9: every evaluation is performed, also an unused
    // binding in a function that is never called.
    let analyzed = Analyzed::with_policy(
        "function main() ~> I32 { 0 }\n\
         function f() ~> I32 { f() }\n\
         function unused() ~> I32 {\n    comptime let x = f();\n    1\n}\n",
        call_depth(8),
    );
    assert_eq!(analyzed.codes(), ["E0043"]);
    assert_eq!(analyzed.value("unused"), Err(EvaluationFailure::Failed));
    assert_eq!(
        analyzed
            .db
            .function_bir(analyzed.function("unused"))
            .unwrap(),
        CheckedFunctionBir::HasErrors
    );
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn unbounded_recursion_reports_the_call_depth_limit() {
    // A small limit keeps the test fast.
    let analyzed = Analyzed::with_policy(RECURSION, call_depth(16));
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0043"));
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation exceeded the call depth limit of 16"
    );
    assert_eq!(
        analyzed.secondary_labels(diagnostic),
        [
            (
                "f()".to_owned(),
                "in `f`, called here (15 times)".to_owned()
            ),
            ("f()".to_owned(), "in `f`, called here".to_owned()),
        ]
    );
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::Failed));
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    // The recursive function itself has BIR; only the evaluation fails.
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("f")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn call_depth_diagnostic_with_the_default_policy() {
    // The example of decision 0011: 1023 frames of `f` collapse into one
    // label.
    let analyzed = Analyzed::new(RECURSION);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn step_budget_diagnostic() {
    // The example of decision 0011: a chain `g49` → … → `g0` exceeds a step
    // budget of 100.
    let text = format!(
        "function main() ~> I32 {{\n    comptime g49()\n}}\n{}",
        call_chain(50, "42")
    );
    let analyzed = Analyzed::with_policy(
        &text,
        ExecutionPolicy {
            max_steps: 100,
            ..ExecutionPolicy::default()
        },
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation exceeded its budget of 100 steps"
    );
    // 52 steps lead down to `g0`, and 48 returns back up to `g49`, whose
    // return would be step 101: only the frame of `g49` is left.
    assert_eq!(
        analyzed.secondary_labels(diagnostic),
        [("g49()".to_owned(), "in `g49`, called here".to_owned())]
    );
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::Failed));
    insta::assert_snapshot!(analyzed.rendered());

    // With the default budget, the same chain succeeds.
    let analyzed = Analyzed::new(&text);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
}

#[test]
fn self_cycle_diagnostic() {
    let analyzed = Analyzed::new(SELF_CYCLE);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0041"));
    assert_eq!(diagnostic.notes(), ["cycle: f → f"]);
    assert_eq!(analyzed.value("f"), Err(EvaluationFailure::Failed));
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("f")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    insta::assert_snapshot!(analyzed.rendered());

    // Querying the value first reports the same cycle.
    let first = Analyzed::new(SELF_CYCLE);
    assert_eq!(first.value("f"), Err(EvaluationFailure::Failed));
    assert_eq!(
        first.db.diagnostics().unwrap(),
        analyzed.db.diagnostics().unwrap()
    );
}

#[test]
fn evaluations_that_call_into_a_cycle_are_not_performed() {
    // `main` comes first, so the cycle of `f` is found while evaluating
    // `main`'s site; it is still reported once, at `f`, and `main`'s
    // evaluation is merely not performed.
    let text = "function main() ~> I32 {\n    comptime f()\n}\nfunction f() ~> I32 {\n    comptime f()\n}\n";
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0041"));
    assert_eq!(diagnostic.notes(), ["cycle: f → f"]);
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::NotPerformed));
    assert_eq!(analyzed.value("f"), Err(EvaluationFailure::Failed));
}

#[test]
fn two_function_cycle_diagnostic() {
    let text = "function main() ~> I32 { 0 }\n\
                function f() ~> I32 {\n    comptime g()\n}\n\
                function g() ~> I32 {\n    comptime f()\n}\n";
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.notes(), ["cycle: f → g → f"]);
    assert_eq!(analyzed.value("f"), Err(EvaluationFailure::Failed));
    assert_eq!(analyzed.value("g"), Err(EvaluationFailure::Failed));
    insta::assert_snapshot!(analyzed.rendered());

    // The cycle is normalized to its first evaluation in source order,
    // whichever evaluation is requested first.
    let from_g = Analyzed::new(text);
    assert_eq!(from_g.value("g"), Err(EvaluationFailure::Failed));
    assert_eq!(
        from_g.db.diagnostics().unwrap(),
        analyzed.db.diagnostics().unwrap()
    );
    let built_g_first = Analyzed::new(text);
    assert_eq!(
        built_g_first
            .db
            .function_bir(built_g_first.function("g"))
            .unwrap(),
        CheckedFunctionBir::HasErrors
    );
    assert_eq!(
        built_g_first.db.diagnostics().unwrap(),
        analyzed.db.diagnostics().unwrap()
    );
}

#[test]
fn cycles_follow_runtime_calls_executed_at_compile_time() {
    // Decision 0010 §7: `g` calls `h` at runtime, and `h` contains
    // `comptime f()`, so the chain is `f → g → h → f`.
    let analyzed = Analyzed::new(
        "function main() ~> I32 { 0 }\n\
         function f() ~> I32 {\n    comptime g()\n}\n\
         function g() ~> I32 {\n    h()\n}\n\
         function h() ~> I32 {\n    comptime f()\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.notes(), ["cycle: f → g → h → f"]);
    assert_eq!(
        analyzed.secondary_labels(diagnostic),
        [
            ("h()".to_owned(), "needs the checked body of `h`".to_owned()),
            (
                "f()".to_owned(),
                "needs the checked body of `f`, which is still being checked".to_owned()
            ),
        ]
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("needs the checked body of `g`")
    );
    assert_eq!(analyzed.value("f"), Err(EvaluationFailure::Failed));
    assert_eq!(analyzed.value("h"), Err(EvaluationFailure::Failed));
    // `g` has no evaluation of its own, so it has BIR.
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("g")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
}

#[test]
fn evaluations_with_reported_errors_are_not_performed() {
    // No cascade: a callee with errors, a transfer of a function (`E0039`)
    // and a binding that uses a failed binding add no diagnostic.
    for (text, codes) in [
        (
            "function broken() ~> I32 { missing }\nfunction main() ~> I32 { comptime broken() }\n",
            vec!["E0005"],
        ),
        (
            "function answer() ~> I32 { 42 }\nfunction main() ~> I32 { comptime answer }\n",
            vec!["E0039"],
        ),
        (
            "function bogus() ~> Bogus { 1 }\nfunction main() ~> I32 { comptime bogus() }\n",
            vec!["E0006"],
        ),
    ] {
        let analyzed = Analyzed::new(text);
        assert_eq!(analyzed.codes(), codes, "{text}");
        assert_eq!(
            analyzed.value("main"),
            Err(EvaluationFailure::NotPerformed),
            "{text}"
        );
    }

    let analyzed = Analyzed::with_policy(
        "function f() ~> I32 { f() }\n\
         function main() ~> I32 {\n    comptime let x = f();\n    comptime let y = x;\n    comptime y\n}\n",
        call_depth(4),
    );
    assert_eq!(analyzed.codes(), ["E0043"]);
    let values: Vec<_> = analyzed
        .sites("main")
        .into_iter()
        .map(|site| analyzed.db.comptime_value(site).unwrap().unwrap())
        .collect();
    assert_eq!(
        values,
        [
            Err(EvaluationFailure::Failed),
            Err(EvaluationFailure::NotPerformed),
            Err(EvaluationFailure::NotPerformed)
        ]
    );
}

#[test]
fn evaluations_in_functions_with_errors_elsewhere() {
    // A semantic error elsewhere in the body does not prevent an evaluation.
    let analyzed = Analyzed::with_policy(
        "function f() ~> I32 { f() }\n\
         function main() ~> I32 {\n    comptime let x = f();\n    missing\n}\n",
        call_depth(4),
    );
    assert_eq!(analyzed.codes(), ["E0043", "E0005"]);
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::Failed));

    // A syntax error in the body does: the parser reports only the first
    // problem of a body, so the site may contain unreported errors.
    let analyzed = Analyzed::with_policy(
        "function f() ~> I32 { f() }\n\
         function main() ~> I32 {\n    comptime let x = f();\n    0x\n}\n",
        call_depth(4),
    );
    assert_eq!(analyzed.codes(), ["E0015"]);
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::NotPerformed));
}

#[test]
fn the_execution_policy_is_an_input() {
    let mut analyzed = Analyzed::new(RECURSION);
    assert_eq!(analyzed.db.execution_policy().max_call_depth, 1024);
    assert_eq!(analyzed.codes(), ["E0043"]);
    let revision = analyzed.db.revision();

    analyzed.db.set_execution_policy(call_depth(2048));
    assert!(analyzed.db.revision() > revision);
    assert_eq!(analyzed.db.execution_policy().max_call_depth, 2048);
    assert_eq!(
        analyzed.db.diagnostics().unwrap()[0].message(),
        "compile-time evaluation exceeded the call depth limit of 2048"
    );

    // A sufficient limit lets an evaluation of a deep chain succeed: every
    // evaluation, a nested one included, gets the full budgets.
    let text = format!(
        "function main() ~> I32 {{\n    comptime outer()\n}}\n\
         function outer() ~> I32 {{\n    comptime g3()\n}}\n{}",
        call_chain(4, "42")
    );
    // Each evaluation needs the unit and four frames of `g3` … `g0`, or the
    // unit and `outer`; the nested evaluation does not add to the outer one.
    let analyzed = Analyzed::with_policy(&text, call_depth(5));
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
    let analyzed = Analyzed::with_policy(&text, call_depth(4));
    assert_eq!(analyzed.codes(), ["E0043"]);
    assert_eq!(analyzed.value("outer"), Err(EvaluationFailure::Failed));
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::NotPerformed));
}

/// The functions `g<n-1>` … `g0`, where each calls the next and `g0`
/// returns `last`.
fn call_chain(n: u32, last: &str) -> String {
    let calls: Vec<String> = (1..n)
        .rev()
        .map(|index| format!("function g{index}() ~> I32 {{ g{}() }}\n", index - 1))
        .collect();
    format!("{}function g0() ~> I32 {{ {last} }}\n", calls.concat())
}

/// A program whose `main` evaluates `comptime g<n-1>()` over a chain of
/// calls `g<n-1>` → … → `g0`, where `g0` calls itself endlessly.
fn endless_chain(n: u32) -> String {
    format!(
        "function main() ~> I32 {{\n    comptime g{}()\n}}\n{}",
        n - 1,
        call_chain(n, "g0()")
    )
}

#[test]
fn many_frames_are_summarized_in_a_note() {
    // Frames: the unit, `g9` … `g0` and two more of `g0`, then the failing
    // call of `g0`. After collapsing the three calls of `g0` in `g0`, there
    // are 11 labels: 8 are shown, and the 3 frames of `g7` … `g9` are not.
    let analyzed = Analyzed::with_policy(&endless_chain(10), call_depth(13));
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.secondary_labels().len(), 8);
    assert_eq!(diagnostic.notes(), ["… and 3 more compile-time frames"]);
    assert_eq!(
        analyzed.secondary_labels(diagnostic)[0].1,
        "in `g0`, called here (3 times)"
    );

    // 9 labels: only the frame of `g7` is not shown.
    let analyzed = Analyzed::with_policy(&endless_chain(8), call_depth(9));
    assert_eq!(
        analyzed.single_diagnostic().notes(),
        ["… and 1 more compile-time frame"]
    );
}

#[test]
fn a_canceled_query_memoizes_nothing_and_succeeds_after_reset() {
    // Sema checks the flag before it starts an evaluation (decision 0011, §3).
    let policy = ExecutionPolicy::default();
    policy.cancellation.cancel();
    let analyzed = Analyzed::with_policy(COMPTIME_ANSWER, policy.clone());
    let site = analyzed.site("main");
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.comptime_value(site), Err(Canceled));
    assert_eq!(analyzed.db.function_bir(main), Err(Canceled));
    assert_eq!(analyzed.db.semantic_diagnostics(), Err(Canceled));
    assert_eq!(analyzed.db.diagnostics(), Err(Canceled));
    assert_eq!(analyzed.db.has_errors(), Err(Canceled));
    assert_eq!(analyzed.db.bir(), Err(Canceled));
    assert_eq!(Canceled.to_string(), "the analysis was canceled");

    // Nothing was memoized: after the flag is reset, the queries compute
    // their results.
    policy.cancellation.reset();
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
    assert!(matches!(
        analyzed.db.function_bir(main),
        Ok(CheckedFunctionBir::Built(_))
    ));
    assert_eq!(analyzed.db.diagnostics(), Ok(&[][..]));
    assert_eq!(analyzed.db.has_errors(), Ok(false));
    assert!(matches!(analyzed.db.bir(), Ok(CheckedBir::Built(_))));
}

#[test]
fn results_memoized_before_a_cancellation_are_reused() {
    let text = "function answer() ~> I32 {\n    42\n}\n\n\
                function f() ~> I32 {\n    comptime answer()\n}\n\n\
                function main() ~> I32 {\n    comptime f()\n}\n";
    let analyzed = Analyzed::new(text);
    let f = analyzed.function("f");
    assert_eq!(analyzed.value("f"), Ok(Value::I32(42)));

    // With the flag set, the memoized value is returned, and building the BIR
    // of `f` needs no further evaluation. Checking the file needs the
    // evaluation in `main`, which is canceled.
    let cancellation = analyzed.db.execution_policy().cancellation.clone();
    cancellation.cancel();
    assert_eq!(analyzed.value("f"), Ok(Value::I32(42)));
    let Ok(CheckedFunctionBir::Built(first)) = analyzed.db.function_bir(f) else {
        panic!("`f` should have BIR");
    };
    assert_eq!(
        analyzed.db.comptime_value(analyzed.site("main")),
        Err(Canceled)
    );
    assert_eq!(analyzed.db.diagnostics(), Err(Canceled));

    // After the reset, the results of `f` are the same shared ones.
    cancellation.reset();
    assert_eq!(analyzed.db.diagnostics(), Ok(&[][..]));
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
    let Ok(CheckedFunctionBir::Built(second)) = analyzed.db.function_bir(f) else {
        panic!("`f` should have BIR");
    };
    assert!(std::rc::Rc::ptr_eq(&first, &second));
}

#[test]
fn results_are_memoized_per_revision() {
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    let main = analyzed.function("main");
    let (CheckedFunctionBir::Built(first), CheckedFunctionBir::Built(second)) = (
        analyzed.db.function_bir(main).unwrap(),
        analyzed.db.function_bir(main).unwrap(),
    ) else {
        panic!("`main` should have BIR");
    };
    assert!(std::rc::Rc::ptr_eq(&first, &second));
    assert_eq!(analyzed.value("main"), analyzed.value("main"));
}

#[test]
fn nested_evaluations_through_many_functions() {
    // Each `h<i>` evaluates `comptime h<i+1>()`, so building `h0` nests one
    // evaluation per function: with `main`, 101 levels, as many as the
    // nesting limit allows (decision 0011 §1).
    let depth = 100;
    let functions: Vec<String> = (0..depth)
        .map(|index| {
            format!(
                "function h{index}() ~> I32 {{\n    comptime h{}()\n}}\n",
                index + 1
            )
        })
        .collect();
    let text = format!(
        "function main() ~> I32 {{\n    comptime h0()\n}}\n{}function h{depth}() ~> I32 {{ 42 }}\n",
        functions.concat()
    );
    let analyzed = Analyzed::with_policy(
        &text,
        ExecutionPolicy {
            max_evaluation_nesting: 101,
            ..ExecutionPolicy::default()
        },
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
}

/// The names of the evaluation units of `analyzed`.
fn unit_names(analyzed: &Analyzed) -> Vec<String> {
    analyzed
        .db
        .evaluation_units()
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn evaluation_units_of_the_reference_program() {
    let analyzed = Analyzed::new(COMPTIME_LET);
    let units = analyzed.db.evaluation_units().unwrap();
    let dumps: Vec<(&str, String)> = units
        .iter()
        .map(|(name, unit)| (name.as_str(), unit.dump()))
        .collect();
    assert_eq!(
        dumps,
        [
            (
                "comptime@6:5",
                "\
function comptime@6:5() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = call const fn0() on_return bb1
    bb1:
        return
}
"
                .to_owned()
            ),
            (
                "comptime@7:5",
                "\
function comptime@7:5() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = const 42: I32
        return
}
"
                .to_owned()
            ),
        ]
    );
    // The units are those built during analysis, shared and memoized.
    for ((_, first), (_, second)) in units.iter().zip(analyzed.db.evaluation_units().unwrap()) {
        assert!(std::rc::Rc::ptr_eq(first, &second));
    }
}

#[test]
fn evaluation_units_are_in_source_order() {
    // `main`'s evaluation builds `answer` and `forty_two` first, but the
    // units are listed in source order.
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    comptime answer()\n}\n\
         function answer() ~> I32 {\n    comptime let base = forty_two();\n    comptime base\n}\n\
         function forty_two() ~> I32 {\n    comptime base()\n}\n\
         function base() ~> I32 {\n    42\n}\n",
    );
    assert_eq!(
        unit_names(&analyzed),
        [
            "comptime@2:5",
            "comptime@5:5",
            "comptime@6:5",
            "comptime@9:5"
        ]
    );
}

#[test]
fn evaluation_units_without_compile_time_code() {
    let analyzed = Analyzed::new("function main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.db.evaluation_units(), Ok(Vec::new()));
}

#[test]
fn evaluation_units_of_failed_and_not_performed_evaluations() {
    // `x` was evaluated and failed, so it has a unit; `y` and the transfer
    // were not performed, because `x` has no value, so they have none.
    let analyzed = Analyzed::with_policy(
        "function f() ~> I32 { f() }\n\
         function main() ~> I32 {\n    comptime let x = f();\n    comptime let y = x;\n    comptime y\n}\n",
        call_depth(4),
    );
    assert_eq!(analyzed.codes(), ["E0043"]);
    assert_eq!(unit_names(&analyzed), ["comptime@3:5"]);

    // A site with a reported error (`E0039`) has no unit.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\nfunction main() ~> I32 { comptime answer }\n",
    );
    assert_eq!(analyzed.codes(), ["E0039"]);
    assert_eq!(unit_names(&analyzed), Vec::<String>::new());

    // A unit that calls a function with errors is built; its evaluation is
    // then not performed when the call asks for the callee's BIR.
    let analyzed = Analyzed::new(
        "function broken() ~> I32 { missing }\nfunction main() ~> I32 { comptime broken() }\n",
    );
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::NotPerformed));
    assert_eq!(unit_names(&analyzed), ["comptime@2:26"]);
}
