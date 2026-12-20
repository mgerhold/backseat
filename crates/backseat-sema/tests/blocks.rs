//! Tests of compile-time blocks as scheduled actions (decision
//! 0014-transactions-and-compile-time-blocks, §3, §4, §6, §7): the check of
//! a block's body, its run with fresh budgets, its outcome, the diagnostics
//! of a failed block, the program constructed by the blocks and the
//! cancelable queries. Diagnostics are compared as rendered text with
//! reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

use backseat_ast::{DeclId, lower};
use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, DiagnosticCode, Renderer};
use backseat_sema::{
    BlockFailure, BlockOutcome, BlockResult, Canceled, CheckedBir, Database, ExecutionPolicy, Type,
};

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
        let file = sources.add("blocks.bs", text).unwrap();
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

    /// The outcome of the only block; fails if there is not exactly one.
    fn outcome(&self) -> &BlockOutcome {
        let outcomes = self.db.block_outcomes().unwrap();
        assert_eq!(outcomes.len(), 1, "{outcomes:#?}");
        &outcomes[0]
    }

    /// The codes of all diagnostics of the file.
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
}

/// Whether `outcome` is a rollback because the run failed.
fn failed(outcome: &BlockOutcome) -> bool {
    matches!(
        outcome.result(),
        BlockResult::RolledBack {
            detached,
            failure: BlockFailure::Failed,
        } if detached.is_empty()
    )
}

/// A block that only calls functions, the program of the acceptance
/// criterion of #209, with a discarded tail of type `I32`.
const CALLS: &str = "\
function helper() ~> Unit {
    answer();
}

function answer() ~> I32 {
    42
}

comptime {
    helper();
    answer
}

function main() ~> I32 {
    answer()
}
";

#[test]
fn a_block_that_only_calls_functions_commits_and_the_program_builds() {
    let analyzed = Analyzed::new(CALLS);
    let outcome = analyzed.outcome();
    assert_eq!(outcome.result(), &BlockResult::Committed);
    assert_eq!(outcome.diagnostics(), []);
    assert_eq!(outcome.kept_diagnostics(), []);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should be built");
    };
    // The block is not a function of the program.
    assert_eq!(program.functions().count(), 3);
    // The unit discards the values of its statements and of its tail.
    insta::assert_snapshot!(outcome.unit().unwrap().dump());
}

#[test]
fn the_program_is_the_input_until_blocks_edit_it() {
    let analyzed = Analyzed::new(CALLS);
    let program = analyzed.db.program().unwrap();
    let decls: Vec<DeclId> = program.decls().collect();
    assert_eq!(decls, analyzed.db.ast().decls().collect::<Vec<_>>());
    assert!(!program.in_transaction());
    // The units are listed in source order, the block's among the sites.
    let text = "function main() ~> I32 {\n    comptime 1\n}\ncomptime { main(); }\n\
                function late() ~> I32 {\n    comptime 2\n}\n";
    let analyzed = Analyzed::new(text);
    let names: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .collect();
    assert_eq!(names, ["comptime@2:5", "comptime@4:1", "comptime@6:5"]);
}

#[test]
fn outcomes_are_listed_in_source_order() {
    let text = "comptime { missing(); }\nfunction main() ~> I32 { 0 }\ncomptime { main(); }\n\
                comptime { }\n";
    let analyzed = Analyzed::new(text);
    let outcomes = analyzed.db.block_outcomes().unwrap();
    let blocks: Vec<_> = analyzed
        .db
        .ast()
        .comptime_blocks()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(
        outcomes.iter().map(BlockOutcome::block).collect::<Vec<_>>(),
        blocks
    );
    let results: Vec<&BlockResult> = outcomes.iter().map(BlockOutcome::result).collect();
    assert_eq!(
        results,
        [
            &BlockResult::NotPerformed,
            &BlockResult::Committed,
            &BlockResult::Committed
        ]
    );
}

#[test]
fn statements_and_the_tail_of_a_block_may_have_any_type() {
    let text = "function answer() ~> I32 { 42 }\nfunction nothing() ~> Unit { }\n\
                comptime {\n    42;\n    answer;\n    unit;\n    nothing();\n    `{ x }`;\n    `{ y }`\n}\n\
                function main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.outcome().result(), &BlockResult::Committed);
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::Built(_)));
}

#[test]
fn the_body_of_a_block_is_resolved_and_typed_as_a_compile_time_context() {
    let text = "function answer() ~> I32 { 42 }\ncomptime { answer(); `{ x }` }\n\
                function main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let ast = analyzed.db.ast();
    let (_, block) = ast.comptime_blocks().next().unwrap();
    let body = ast.block(block.body()).unwrap();
    let call = ast.stmt(body.statements()[0]).unwrap().expr();
    assert_eq!(analyzed.db.type_of(call).unwrap(), Some(Type::I32));
    let tail = body.tail().unwrap();
    assert_eq!(
        analyzed.db.type_of(tail).unwrap(),
        Some(Type::TokenSequence)
    );
    // The literal of the block has a handle, numbered after the functions'.
    let handle = backseat_sema::TokenSequenceHandle::new(0);
    assert_eq!(analyzed.db.token_sequence(handle).unwrap(), Some(tail));
}

#[test]
fn a_block_with_errors_of_its_own_is_not_performed() {
    let text = "function answer() ~> I32 { 42 }\n\
                comptime {\n    missing();\n    I32;\n    0x8000_0000;\n    answer(1);\n    42();\n}\n\
                function main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let outcome = analyzed.outcome();
    assert_eq!(outcome.result(), &BlockResult::NotPerformed);
    assert!(outcome.unit().is_none());
    let codes: Vec<&str> = outcome
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
        .collect();
    assert_eq!(codes, ["E0005", "E0008", "E0009", "E0010", "E0011"]);
    // The outcome's diagnostics are the file's, and nothing is built.
    assert_eq!(analyzed.codes(), codes);
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_block_with_syntax_errors_is_not_performed() {
    // A nested `comptime` (E0037) and a binding (E0023) in a block.
    for text in [
        "function f() ~> I32 { 1 }\ncomptime { comptime f(); }\nfunction main() ~> I32 { 0 }\n",
        "comptime { comptime let x = 1; }\nfunction main() ~> I32 { 0 }\n",
    ] {
        let analyzed = Analyzed::new(text);
        let outcome = analyzed.outcome();
        assert_eq!(outcome.result(), &BlockResult::NotPerformed, "{text}");
        assert_eq!(outcome.diagnostics(), [], "{text}");
        assert_eq!(analyzed.db.semantic_diagnostics().unwrap(), [], "{text}");
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors, "{text}");
    }
}

#[test]
fn a_block_that_calls_a_function_with_signature_errors_is_not_performed() {
    let text = "function f() ~> Bogus { 1 }\ncomptime { f(); }\nfunction main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let outcome = analyzed.outcome();
    assert_eq!(outcome.result(), &BlockResult::NotPerformed);
    assert_eq!(outcome.diagnostics(), []);
    assert_eq!(analyzed.codes(), ["E0006"]);
}

#[test]
fn a_block_that_exceeds_the_call_depth_limit_fails_at_the_block_with_its_call_stack() {
    let text = "function recurse() ~> I32 {\n    recurse()\n}\n\n\
                function start() ~> Unit {\n    recurse();\n}\n\n\
                comptime {\n    start();\n}\n\n\
                function main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let outcome = analyzed.outcome();
    assert!(failed(outcome), "{outcome:#?}");
    assert_eq!(outcome.diagnostics().len(), 1);
    assert_eq!(analyzed.codes(), ["E0043"]);
    let label = outcome.diagnostics()[0].primary_label().unwrap();
    assert_eq!(analyzed.sources.resolve(label.span()).unwrap(), "comptime");
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_block_that_exhausts_its_step_budget_fails_at_the_block() {
    let text = "function spin() ~> I32 {\n    spin()\n}\ncomptime { spin(); }\n\
                function main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::with_policy(
        text,
        ExecutionPolicy {
            max_steps: 100,
            ..ExecutionPolicy::default()
        },
    );
    assert!(failed(analyzed.outcome()));
    assert_eq!(analyzed.codes(), ["E0042"]);
    let diagnostic = &analyzed.db.diagnostics().unwrap()[0];
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation exceeded its budget of 100 steps"
    );
}

#[test]
fn every_block_starts_with_the_full_budgets() {
    // Each block uses most of the budget; together they would exhaust it.
    let text = "function a() ~> I32 { b() }\nfunction b() ~> I32 { c() }\nfunction c() ~> I32 { 1 }\n\
                comptime { a(); }\ncomptime { a(); }\ncomptime { a(); }\n\
                function main() ~> I32 { 0 }\n";
    let steps = |max_steps| {
        let analyzed = Analyzed::with_policy(
            text,
            ExecutionPolicy {
                max_steps,
                ..ExecutionPolicy::default()
            },
        );
        analyzed.codes().len()
    };
    let enough = (1..100).find(|&max| steps(max) == 0).unwrap();
    // With one step fewer, every block fails on its own.
    let analyzed = Analyzed::with_policy(
        text,
        ExecutionPolicy {
            max_steps: enough - 1,
            ..ExecutionPolicy::default()
        },
    );
    assert_eq!(analyzed.codes(), ["E0042", "E0042", "E0042"]);
}

#[test]
fn a_block_counts_as_one_level_of_nesting() {
    // `f0` evaluates `comptime f1()`, which evaluates `comptime 1`: two
    // levels, which the limit 2 allows. From the block, the chain
    // has three levels: the evaluation of `f1` would start on a full stack,
    // so the block fails with `E0044` instead of deferring it.
    let text = "function f0() ~> I32 {\n    comptime f1()\n}\n\
                function f1() ~> I32 {\n    comptime 1\n}\n\
                comptime { f0(); }\n\
                function main() ~> I32 {\n    f0()\n}\n";
    let limit = |max_evaluation_nesting| {
        Analyzed::with_policy(
            text,
            ExecutionPolicy {
                max_evaluation_nesting,
                ..ExecutionPolicy::default()
            },
        )
    };
    let analyzed = limit(3);
    assert_eq!(analyzed.outcome().result(), &BlockResult::Committed);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());

    let analyzed = limit(2);
    let outcome = analyzed.outcome();
    assert!(failed(outcome), "{outcome:#?}");
    // Only the block fails: the evaluations of the program are within the
    // limit, and the transaction's results were discarded.
    assert_eq!(analyzed.codes(), ["E0044"]);
    insta::assert_snapshot!(analyzed.rendered());

    // With the limit 0, the block fails without running.
    let analyzed = limit(0);
    assert!(failed(analyzed.outcome()));
    let diagnostic = &analyzed.outcome().diagnostics()[0];
    assert_eq!(diagnostic.notes(), ["nesting: comptime@7:1 (1 level)"]);
}

#[test]
fn a_block_whose_callee_has_errors_fails_without_a_diagnostic_of_its_own() {
    let text = "function broken() ~> Unit {\n    missing();\n}\n\
                comptime { broken(); }\nfunction main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let outcome = analyzed.outcome();
    assert!(failed(outcome), "{outcome:#?}");
    assert_eq!(outcome.diagnostics(), []);
    // The `E0005` of the function's check is kept, and reported once, by the
    // analysis of the constructed program (decision 0016, §8).
    let kept = outcome.kept_diagnostics();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].message(), "cannot find `missing` in this file");
    assert_eq!(analyzed.codes(), ["E0005"]);
    assert_eq!(&analyzed.db.diagnostics().unwrap()[0], &kept[0]);
}

#[test]
fn a_cycle_in_a_block_run_is_reported_once_where_it_is() {
    let text = "function first() ~> I32 {\n    comptime second()\n}\n\
                function second() ~> I32 {\n    comptime first()\n}\n\
                comptime { first(); }\nfunction main() ~> I32 { 0 }\n";
    let analyzed = Analyzed::new(text);
    let outcome = analyzed.outcome();
    assert!(failed(outcome), "{outcome:#?}");
    assert_eq!(outcome.diagnostics(), []);
    assert_eq!(outcome.kept_diagnostics(), []);
    assert_eq!(analyzed.codes(), ["E0041"]);
}

#[test]
fn queries_that_read_the_program_are_canceled_before_a_block_runs() {
    let analyzed = Analyzed::new(CALLS);
    let flag = &analyzed.db.execution_policy().cancellation;
    flag.cancel();
    let [main, ..] = [analyzed.db.ast().functions().next().unwrap().0];
    assert_eq!(analyzed.db.lookup("main"), Err(Canceled));
    assert_eq!(analyzed.db.declared_functions(), Err(Canceled));
    assert_eq!(analyzed.db.function_signature(main), Err(Canceled));
    assert_eq!(analyzed.db.entry_point_diagnostics(), Err(Canceled));
    assert_eq!(analyzed.db.program().map(|_| ()), Err(Canceled));
    assert_eq!(analyzed.db.block_outcomes().map(|_| ()), Err(Canceled));
    flag.reset();
    assert_eq!(analyzed.outcome().result(), &BlockResult::Committed);
    // Once the program is constructed, the queries answer while the flag
    // is set.
    flag.cancel();
    assert!(analyzed.db.lookup("main").unwrap().is_some());
    assert_eq!(analyzed.db.entry_point_diagnostics(), Ok(&[][..]));

    // A file without blocks constructs its program without running anything.
    let analyzed = Analyzed::new("function main() ~> I32 { 0 }\n");
    analyzed.db.execution_policy().cancellation.cancel();
    assert_eq!(analyzed.db.declared_functions().unwrap().len(), 1);
    assert_eq!(analyzed.db.block_outcomes(), Ok(&[][..]));
}

#[test]
fn a_new_revision_runs_every_block_again() {
    let mut analyzed = Analyzed::with_policy(
        "function spin() ~> I32 {\n    spin()\n}\ncomptime { spin(); }\n\
         function main() ~> I32 { 0 }\n",
        ExecutionPolicy {
            max_steps: 10,
            ..ExecutionPolicy::default()
        },
    );
    assert!(failed(analyzed.outcome()));
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_call_depth: 5,
        ..ExecutionPolicy::default()
    });
    assert!(failed(analyzed.outcome()));
    assert_eq!(analyzed.codes(), ["E0043"]);
}
