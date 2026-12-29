//! Tests of the nesting limit of compile-time evaluations (decision record
//! 0011-execution-policy, §1 and §6, `E0044`): chains longer than the limit
//! fail at exactly one site, chains at the limit evaluate, the results don't
//! depend on the order of the queries, cycles longer than the limit are
//! reported once, and deep chains don't overflow a small thread stack, since
//! the stack grows on demand at each level (#470).
//! Diagnostics are compared as rendered text with reviewed `insta`
//! snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_ast::Expr;
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::{
    CheckedFunctionBir, EvaluationFailure, EvaluationSite, ExecutionPolicy, InterpretError, Value,
};
use common::Analyzed;

impl Analyzed {
    /// Parses and lowers `text` into a new database with the nesting limit
    /// `limit` and otherwise the default policy.
    fn new(text: &str, limit: u32) -> Self {
        let mut analyzed = Self::parse_allowing_syntax_errors("chain.bs", text);
        analyzed.db.set_execution_policy(nesting(limit));
        analyzed
    }

    /// The evaluation site of the function `name`, the `comptime`
    /// expression that is its tail.
    fn site(&self, name: &str) -> EvaluationSite {
        let ast = self.db.ast();
        let block = ast
            .block(ast.function(self.function(name)).unwrap().body())
            .unwrap();
        let tail = block.tail().unwrap();
        assert!(matches!(ast.expr(tail), Some(Expr::Comptime { .. })));
        EvaluationSite::Transfer(tail)
    }

    /// The result of the evaluation site of the function `name`.
    fn value(&self, name: &str) -> Result<Value, EvaluationFailure> {
        self.db.comptime_value(self.site(name)).unwrap().unwrap()
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The source text of the primary label of the only diagnostic.
    fn primary_text(&self) -> &str {
        let label = self.single_diagnostic().primary_label().unwrap();
        self.sources.resolve(label.span()).unwrap()
    }
}

/// The default policy with the nesting limit `limit`.
fn nesting(limit: u32) -> ExecutionPolicy {
    ExecutionPolicy {
        max_evaluation_nesting: limit,
        ..ExecutionPolicy::default()
    }
}

/// The functions `f0` … `f<n>`, where each `f<i>` evaluates
/// `comptime f<i+1>()` and `f<n>` evaluates `comptime <n>`, followed by
/// `main`: a chain of `n + 1` nested evaluations.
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

/// The functions `c0` … `c<n-1>`, where each `c<i>` evaluates
/// `comptime c<i+1>()` and the last one evaluates `comptime c0()`: a cycle
/// of `n` evaluations, followed by `main`.
fn cycle(n: u32) -> String {
    let links = (0..n)
        .map(|index| {
            format!(
                "function c{index}() ~> I32 {{\n    comptime c{}()\n}}\n",
                (index + 1) % n
            )
        })
        .collect::<Vec<_>>()
        .concat();
    format!("{links}function main() ~> I32 {{ 0 }}\n")
}

/// The results of the sites of `f0` … `f<n>` and the diagnostics of a file
/// built by [`chain`], after `query` has run first on a fresh database.
fn chain_outcome(
    n: u32,
    limit: u32,
    query: impl Fn(&Analyzed),
) -> (Vec<Result<Value, EvaluationFailure>>, Vec<Diagnostic>) {
    let analyzed = Analyzed::new(&chain(n), limit);
    query(&analyzed);
    let values = (0..=n)
        .map(|index| analyzed.value(&format!("f{index}")))
        .collect();
    (values, analyzed.db.diagnostics().unwrap().to_vec())
}

#[test]
fn a_chain_longer_than_the_limit_fails_at_one_site() {
    // 71 nested evaluations with the default limit of 64: the site of `f6`
    // is the one 65 levels above the bottom of the chain.
    let analyzed = Analyzed::new(&chain(70), ExecutionPolicy::DEFAULT_MAX_EVALUATION_NESTING);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0044"));
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 64 levels deep"
    );
    assert_eq!(analyzed.primary_text(), "comptime f7()");
    assert_eq!(
        diagnostic.notes(),
        ["nesting: f6 → f7 → f8 → … → f70 (65 levels)"]
    );

    // The evaluations below it succeed, it fails, and the ones above it
    // are not performed: no cascade.
    for index in 7..=70 {
        assert_eq!(analyzed.value(&format!("f{index}")), Ok(Value::I32(70)));
    }
    assert_eq!(analyzed.value("f6"), Err(EvaluationFailure::Failed));
    for index in 0..6 {
        assert_eq!(
            analyzed.value(&format!("f{index}")),
            Err(EvaluationFailure::NotPerformed)
        );
    }
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("f6")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_chain_at_the_limit_evaluates() {
    for limit in [1, 2, 3, 5, 64] {
        // `chain(limit - 1)` nests `limit` evaluations.
        let analyzed = Analyzed::new(&chain(limit - 1), limit);
        assert_eq!(analyzed.db.diagnostics().unwrap(), [], "limit {limit}");
        assert_eq!(
            analyzed.value("f0"),
            Ok(Value::I32(i32::try_from(limit).unwrap() - 1))
        );

        // One level more fails at the top of the chain.
        let analyzed = Analyzed::new(&chain(limit), limit);
        assert_eq!(analyzed.codes(), ["E0044"], "limit {limit}");
        assert_eq!(analyzed.value("f0"), Err(EvaluationFailure::Failed));
        assert_eq!(
            analyzed.value("f1"),
            Ok(Value::I32(i32::try_from(limit).unwrap()))
        );
    }
}

#[test]
fn short_chains_name_every_function() {
    let analyzed = Analyzed::new(&chain(3), 3);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 3 levels deep"
    );
    assert_eq!(
        diagnostic.notes(),
        ["nesting: f0 → f1 → f2 → f3 (4 levels)"]
    );
    assert_eq!(analyzed.primary_text(), "comptime f1()");
    assert_eq!(
        diagnostic.help(),
        ["a function evaluated at compile time evaluates further compile-time code"]
    );

    // Eight functions are named in full, nine are shortened.
    let analyzed = Analyzed::new(&chain(7), 7);
    assert_eq!(
        analyzed.single_diagnostic().notes(),
        ["nesting: f0 → f1 → f2 → f3 → f4 → f5 → f6 → f7 (8 levels)"]
    );
    let analyzed = Analyzed::new(&chain(8), 8);
    assert_eq!(
        analyzed.single_diagnostic().notes(),
        ["nesting: f0 → f1 → f2 → … → f8 (9 levels)"]
    );
}

#[test]
fn the_result_does_not_depend_on_the_order_of_the_queries() {
    for (n, limit) in [(70, 64), (12, 3), (9, 1)] {
        let reference = chain_outcome(n, limit, |analyzed| {
            analyzed.db.diagnostics().unwrap();
        });
        assert_eq!(reference.1.len(), 1, "{:#?}", reference.1);
        let deepest_first = chain_outcome(n, limit, |analyzed| {
            for index in (0..=n).rev() {
                let _ = analyzed.value(&format!("f{index}"));
            }
        });
        let shallowest_first = chain_outcome(n, limit, |analyzed| {
            let _ = analyzed.value("f0");
        });
        let middle_first = chain_outcome(n, limit, |analyzed| {
            let _ = analyzed.value(&format!("f{}", n / 2));
        });
        let build_first = chain_outcome(n, limit, |analyzed| {
            analyzed.db.function_bir(analyzed.function("f0")).unwrap();
        });
        let interpret_first = chain_outcome(n, limit, |analyzed| {
            assert_eq!(
                analyzed.db.interpret(analyzed.function("f0")).unwrap(),
                Err(InterpretError::NotPerformed)
            );
        });
        for other in [
            deepest_first,
            shallowest_first,
            middle_first,
            build_first,
            interpret_first,
        ] {
            assert_eq!(other, reference, "chain {n}, limit {limit}");
        }
    }
}

#[test]
fn the_note_follows_the_longest_chain() {
    // `pair` evaluates a shallow site first, then one whose chain is deeper;
    // `both` has no compile-time code and calls `d0` at runtime, so it is no
    // level of its own.
    let text = "function main() ~> I32 {\n    comptime pair()\n}\n\
                function pair() ~> I32 {\n    comptime let x = s0();\n    comptime both()\n}\n\
                function both() ~> I32 { d0() }\n\
                function s0() ~> I32 {\n    comptime 1\n}\n\
                function d0() ~> I32 {\n    comptime d1()\n}\n\
                function d1() ~> I32 {\n    comptime 2\n}\n";
    let analyzed = Analyzed::new(text, 4);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let analyzed = Analyzed::new(text, 2);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(analyzed.primary_text(), "comptime both()");
    assert_eq!(diagnostic.notes(), ["nesting: pair → d0 → d1 (3 levels)"]);
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::NotPerformed));
}

#[test]
fn an_evaluation_stops_at_the_first_function_that_is_too_deep() {
    // `g` is served to the evaluation in `main` before it runs: when `g` is
    // too deep, `endless` is never called at compile time.
    let text = "function main() ~> I32 {\n    comptime g()\n}\n\
                function g() ~> I32 {\n    comptime let x = d0();\n    endless()\n}\n\
                function d0() ~> I32 {\n    comptime d1()\n}\n\
                function d1() ~> I32 {\n    comptime 1\n}\n\
                function endless() ~> I32 { endless() }\n";
    let analyzed = Analyzed::new(text, 3);
    assert_eq!(analyzed.codes(), ["E0044"]);
    assert_eq!(
        analyzed.single_diagnostic().notes(),
        ["nesting: main → g → d0 → d1 (4 levels)"]
    );
    // With room for one more level, `main` runs `endless`.
    let analyzed = Analyzed::new(text, 4);
    assert_eq!(analyzed.codes(), ["E0043"]);
}

#[test]
fn a_zero_limit_fails_every_evaluation_without_running_it() {
    // The endless recursion is never run, so no budget error is reported.
    let text = "function main() ~> I32 {\n    comptime f()\n}\nfunction f() ~> I32 { f() }\n";
    let analyzed = Analyzed::new(text, 0);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 0 levels deep"
    );
    assert_eq!(diagnostic.notes(), ["nesting: main (1 level)"]);
    assert_eq!(analyzed.value("main"), Err(EvaluationFailure::Failed));
}

#[test]
fn a_limit_of_one_allows_functions_without_compile_time_code() {
    let text =
        "function main() ~> I32 {\n    comptime answer()\n}\nfunction answer() ~> I32 { 42 }\n";
    let analyzed = Analyzed::new(text, 1);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.value("main"), Ok(Value::I32(42)));
}

#[test]
fn a_limit_of_one_uses_the_singular() {
    let analyzed = Analyzed::new(&chain(1), 1);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 1 level deep"
    );
    assert_eq!(diagnostic.notes(), ["nesting: f0 → f1 (2 levels)"]);

    let analyzed = Analyzed::new(&cycle(2), 1);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 1 level deep"
    );
    assert_eq!(
        diagnostic.notes(),
        ["nesting: c0 → c1 → c0 → … (more than 1 level)"]
    );
}

#[test]
fn a_cycle_longer_than_the_limit_is_reported_once() {
    let analyzed = Analyzed::new(&cycle(3), 2);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0044"));
    assert_eq!(analyzed.primary_text(), "comptime c1()");
    assert_eq!(
        diagnostic.notes(),
        ["nesting: c0 → c1 → c2 → c0 → … (more than 2 levels)"]
    );
    for name in ["c0", "c1", "c2"] {
        assert_eq!(analyzed.value(name), Err(EvaluationFailure::Failed));
    }
    insta::assert_snapshot!(analyzed.rendered());

    // The member first in source order is reported, whichever member is
    // evaluated first.
    for first in ["c2", "c1", "c0"] {
        let other = Analyzed::new(&cycle(3), 2);
        assert_eq!(other.value(first), Err(EvaluationFailure::Failed));
        assert_eq!(
            other.db.diagnostics().unwrap(),
            analyzed.db.diagnostics().unwrap()
        );
    }

    // A cycle as long as the limit is an ordinary cycle.
    let analyzed = Analyzed::new(&cycle(3), 3);
    assert_eq!(analyzed.codes(), ["E0041"]);
}

#[test]
fn long_cycles_are_shortened_in_the_note() {
    let analyzed = Analyzed::new(&cycle(10), 4);
    assert_eq!(
        analyzed.single_diagnostic().notes(),
        ["nesting: c0 → c1 → c2 → … (more than 4 levels)"]
    );
    for first in ["c7", "c3"] {
        let other = Analyzed::new(&cycle(10), 4);
        let _ = other.value(first);
        assert_eq!(
            other.db.diagnostics().unwrap(),
            analyzed.db.diagnostics().unwrap()
        );
    }
}

#[test]
fn evaluations_that_call_into_a_long_cycle_are_not_performed() {
    let text = format!(
        "{}function user() ~> I32 {{\n    comptime c2()\n}}\n",
        cycle(5)
    );
    let analyzed = Analyzed::new(&text, 2);
    assert_eq!(analyzed.codes(), ["E0044"]);
    assert_eq!(analyzed.primary_text(), "comptime c1()");
    assert_eq!(analyzed.value("user"), Err(EvaluationFailure::NotPerformed));

    // The same when the caller is evaluated first.
    let other = Analyzed::new(&text, 2);
    assert_eq!(other.value("user"), Err(EvaluationFailure::NotPerformed));
    assert_eq!(
        other.db.diagnostics().unwrap(),
        analyzed.db.diagnostics().unwrap()
    );
}

#[test]
fn a_short_cycle_below_a_deep_chain_is_an_ordinary_cycle() {
    // The chain `f0` … `f4` leads into the cycle `c0 → c1 → c0`; the stack
    // can't hold both, so the cycle is found from a deferred evaluation.
    let links = (0..4)
        .map(|index| {
            format!(
                "function f{index}() ~> I32 {{\n    comptime f{}()\n}}\n",
                index + 1
            )
        })
        .collect::<Vec<_>>()
        .concat();
    let text = format!(
        "{links}function f4() ~> I32 {{\n    comptime c0()\n}}\n{}",
        cycle(2)
    );
    let analyzed = Analyzed::new(&text, 3);
    assert_eq!(analyzed.codes(), ["E0041"]);
    for index in 0..5 {
        assert_eq!(
            analyzed.value(&format!("f{index}")),
            Err(EvaluationFailure::NotPerformed)
        );
    }
    let other = Analyzed::new(&text, 3);
    let _ = other.value("c1");
    assert_eq!(
        other.db.diagnostics().unwrap(),
        analyzed.db.diagnostics().unwrap()
    );
}

#[test]
fn interpreting_a_function_performs_the_deferred_evaluations() {
    // Interpreting `main` builds `f0`, whose chain of three evaluations
    // doesn't fit on a stack of two.
    let text = format!(
        "function run() ~> I32 {{ f0() }}\n{}",
        chain(2).replace("function main() ~> I32 { 0 }\n", "") + "function main() ~> I32 { 0 }\n"
    );
    let analyzed = Analyzed::new(&text, 3);
    assert_eq!(
        analyzed.db.interpret(analyzed.function("run")).unwrap(),
        Ok(Value::I32(2))
    );
    let analyzed = Analyzed::new(&text, 2);
    assert_eq!(
        analyzed.db.interpret(analyzed.function("run")).unwrap(),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.codes(), ["E0044"]);
}

#[test]
fn deep_chains_with_the_default_limit_fit_a_small_thread() {
    // About 300 nested evaluations overflowed a 2 MiB thread in a debug
    // build before the limit (#162). 2 MiB is Rust's default for spawned
    // threads and the stack of the language server's worker (#470).
    let codes = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let analyzed = Analyzed::new(
                &chain(300),
                ExecutionPolicy::default().max_evaluation_nesting,
            );
            let at_limit = Analyzed::new(
                &chain(63),
                ExecutionPolicy::default().max_evaluation_nesting,
            );
            (
                analyzed
                    .codes()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                analyzed.primary_text().to_owned(),
                at_limit.value("f0"),
                at_limit.db.diagnostics().unwrap().len(),
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        codes,
        (
            vec!["E0044".to_owned()],
            "comptime f237()".to_owned(),
            Ok(Value::I32(63)),
            0
        )
    );
}

/// Runs `analyze` on a new thread with a stack of `size` bytes and returns
/// its result.
fn on_thread<T: Send + 'static>(size: usize, analyze: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(size)
        .spawn(analyze)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn the_default_limit_ends_in_e0044_on_a_tiny_thread() {
    // A 256 KiB thread holds about a dozen levels in a debug build; the
    // stack grows at each level instead of overflowing (#470).
    let (codes, primary) = on_thread(256 * 1024, || {
        let analyzed = Analyzed::new(
            &chain(300),
            ExecutionPolicy::default().max_evaluation_nesting,
        );
        let codes: Vec<String> = analyzed.codes().into_iter().map(str::to_owned).collect();
        (codes, analyzed.primary_text().to_owned())
    });
    assert_eq!(codes, ["E0044"]);
    assert_eq!(primary, "comptime f237()");
}

#[test]
fn nesting_beyond_a_thread_stack_grows_the_stack() {
    // 600 levels take about 12 MiB of stack in a debug build, far more
    // than the 2 MiB thread has: without growing the stack on demand they
    // overflowed it (#470). The chain one level longer fails with `E0044`
    // (an evaluation nested too deeply) at exactly one site, the one in
    // `f0`.
    let (at_limit, diagnostics, codes, primary) = on_thread(2 * 1024 * 1024, || {
        let at_limit = Analyzed::new(&chain(599), 600);
        let over = Analyzed::new(&chain(600), 600);
        let codes: Vec<String> = over.codes().into_iter().map(str::to_owned).collect();
        (
            at_limit.value("f0"),
            at_limit.db.diagnostics().unwrap().len(),
            codes,
            over.primary_text().to_owned(),
        )
    });
    assert_eq!(at_limit, Ok(Value::I32(599)));
    assert_eq!(diagnostics, 0);
    assert_eq!(codes, ["E0044"]);
    assert_eq!(primary, "comptime f1()");
}
