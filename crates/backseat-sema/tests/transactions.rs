//! Tests of the transactional view of the semantic queries at the level of the [`Database`]
//! (decision 0014-transactions-and-compile-time-blocks, §5, §7; roadmap §5.1, criteria 5 and 6):
//! the analysis that a compile-time block's run requests reads the program store as it stands,
//! with the injections of earlier blocks and the block's own, a temporarily inconsistent state is
//! a recoverable result, and after a rollback or a commit no query returns a result derived in
//! another transaction state. Diagnostics are compared as rendered text with reviewed `insta`
//! snapshots in `tests/snapshots/`.
#![cfg(test)]

use backseat_ast::{Ast, DeclId, FunctionId};
use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, DiagnosticCode, Renderer};
use backseat_ir::FuncId;
use backseat_sema::{BlockResult, CheckedBir, Database, Definition, Value};

/// A parsed and lowered file with its database.
struct Analyzed {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The database whose input is the file's AST.
    db: Database,
}

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("transactions.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        let db = Database::new(
            text,
            backseat_ast::lower(&parse).unwrap(),
            parse.diagnostics().clone(),
        );
        Self { sources, db }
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

    /// The results of the blocks' outcomes, in source order.
    fn results(&self) -> Vec<BlockResult> {
        self.db
            .block_outcomes()
            .unwrap()
            .iter()
            .map(|outcome| outcome.result().clone())
            .collect()
    }

    /// The names of the functions of the constructed program, in declaration order.
    fn names(&self) -> Vec<String> {
        let program: &Ast = self.db.program().unwrap();
        program
            .decls()
            .filter_map(|decl| match decl {
                DeclId::Function(id) => Some(program.function(id)?.name()?.text().to_owned()),
                DeclId::ComptimeBlock(_) => None,
            })
            .collect()
    }

    /// The function of the program named `name`.
    fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }
}

/// Whether `result` is a rollback.
const fn is_rolled_back(result: &BlockResult) -> bool {
    matches!(result, BlockResult::RolledBack { .. })
}

// --- Criterion 5: queries inside a transaction see its modifications ----------------------

#[test]
fn a_block_sees_the_declarations_that_an_earlier_block_injected() {
    // The body of the second block resolves `a`, and so does the function it calls.
    let analyzed = Analyzed::new(
        "comptime { inject(`{ function a() ~> I32 { 1 } }`); }\n\
         comptime { a(); use_a(); }\n\
         function use_a() ~> I32 { a() }\n\
         function main() ~> I32 { use_a() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.results(), vec![BlockResult::Committed; 2]);
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(1)));
}

#[test]
fn a_block_sees_its_own_earlier_injection_through_a_function_it_calls() {
    // `call_a` is checked when the run requests its BIR, after the injection.
    let analyzed = Analyzed::new(
        "function call_a() ~> I32 { a() }\n\
         comptime {\n    inject(`{ function a() ~> I32 { 1 } }`);\n    call_a();\n}\n\
         function main() ~> I32 { call_a() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.results(), [BlockResult::Committed]);
}

#[test]
fn a_blocks_body_is_checked_before_its_run_injects() {
    // Decision 0016 §8: the body is checked once, before it runs, so its own injection is not
    // visible to it.
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function a() ~> I32 { 1 } }`);\n    a();\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0005"]);
    assert_eq!(analyzed.results(), [BlockResult::NotPerformed]);
    assert_eq!(analyzed.db.lookup("a").unwrap(), None);
}

#[test]
fn a_temporarily_inconsistent_state_does_not_roll_back() {
    // After the first injection, `b` calls `a`, which is not declared yet. `probe` is built in
    // this state, which checks every function: `b` has an error there. The second injection
    // repairs the state before `b` is needed, so the block commits.
    let analyzed = Analyzed::new(
        "function probe() ~> I32 { 0 }\n\
         function call_b() ~> I32 { b() }\n\
         comptime {\n\
         \x20   inject(`{ function b() ~> I32 { a() } }`);\n\
         \x20   probe();\n\
         \x20   inject(`{ function a() ~> I32 { 7 } }`);\n\
         \x20   call_b();\n\
         }\n\
         function main() ~> I32 { call_b() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.results(), [BlockResult::Committed]);
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(7)));
}

#[test]
fn a_run_that_needs_an_inconsistent_function_fails_with_its_diagnostic() {
    // The run needs `b` while `a` is missing: an uncaught failure, so the block rolls back. The
    // rollback detaches `b`, and the block's outcome reports its error with the injection
    // labels.
    let analyzed = Analyzed::new(
        "function call_b() ~> I32 { b() }\n\
         comptime {\n\
         \x20   inject(`{ function b() ~> I32 { a() } }`);\n\
         \x20   call_b();\n\
         \x20   inject(`{ function a() ~> I32 { 7 } }`);\n\
         }\n\
         function main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let results = analyzed.results();
    assert!(is_rolled_back(&results[0]), "{results:?}");
    // `a` in `b` from the outcome, `b` in `call_b` from the analysis of the program.
    assert_eq!(analyzed.codes(), ["E0005", "E0005"]);
}

#[test]
fn a_failed_evaluation_in_a_rolled_back_injection_is_reported_by_the_block() {
    // Building `a` evaluates its transfer, which recurses without end; the run needs `a`, so the
    // block rolls back. The evaluation's diagnostic is reported by the block's outcome.
    let analyzed = Analyzed::new(
        "function down() ~> I32 { down() }\n\
         function call_a() ~> I32 { a() }\n\
         comptime {\n\
         \x20   inject(`{ function a() ~> I32 { comptime down() } }`);\n\
         \x20   call_a();\n\
         }\n\
         function main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let results = analyzed.results();
    assert!(is_rolled_back(&results[0]), "{results:?}");
    assert_eq!(analyzed.codes(), ["E0005", "E0043"]);
}

#[test]
fn a_running_frame_keeps_calling_the_same_function_after_an_injection() {
    // The unit of the block calls `emit` and then `after`. The injection inserts `z` before
    // `after`, which would change `after`'s number in declaration order. If the frame called
    // another function, `after` would not inject `y`.
    let analyzed = Analyzed::new(
        "function emit() ~> Unit { inject(`{ function z() ~> Unit { } }`); }\n\
         comptime { emit(); after(); }\n\
         function after() ~> Unit { inject(`{ function y() ~> Unit { } }`); }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.names(), ["emit", "z", "y", "after", "main"]);
}

// --- Criterion 6: no stale results after a rollback or a commit ---------------------------

#[test]
fn after_a_rollback_a_query_does_not_see_the_rolled_back_declaration() {
    // The first block injects `helper` and then fails with a duplicate.
    let analyzed = Analyzed::new(
        "function main() ~> I32 { 0 }\n\
         comptime {\n\
         \x20   inject(`{ function helper() ~> I32 { 1 } }`);\n\
         \x20   inject(`{ function main() ~> I32 { 2 } }`);\n\
         }\n\
         comptime { helper(); }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004", "E0005"]);
    let results = analyzed.results();
    assert!(is_rolled_back(&results[0]), "{results:?}");
    assert_eq!(results[1], BlockResult::NotPerformed);
    assert_eq!(analyzed.db.lookup("helper").unwrap(), None);
    assert_eq!(analyzed.names(), ["main"]);
}

#[test]
fn after_a_rollback_no_result_derived_from_the_rolled_back_declaration_is_returned() {
    // In the first block's transaction, `user` is built against the injected `helper`. After
    // the rollback, the second block needs `user` again: it is checked anew, without `helper`,
    // so the second block fails too.
    let analyzed = Analyzed::new(
        "function user() ~> I32 { helper() }\n\
         comptime {\n\
         \x20   inject(`{ function helper() ~> I32 { 1 } }`);\n\
         \x20   user();\n\
         \x20   inject(`{ }`);\n\
         }\n\
         comptime { user(); }\n\
         function main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let results = analyzed.results();
    assert!(results.iter().all(is_rolled_back), "{results:?}");
    assert_eq!(analyzed.codes(), ["E0005", "E0021"]);
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("user")).unwrap(),
        backseat_sema::CheckedFunctionBir::HasErrors
    ));
}

#[test]
fn after_a_commit_a_query_sees_the_committed_declaration() {
    let analyzed = Analyzed::new(
        "comptime { inject(`{ function a() ~> I32 { 1 } }`); }\n\
         comptime { a(); }\n\
         function main() ~> I32 { a() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(analyzed.results(), vec![BlockResult::Committed; 2]);
    assert!(analyzed.db.lookup("a").unwrap().is_some());
}

#[test]
fn after_the_construction_no_numbering_of_a_transaction_is_returned() {
    // During the construction, functions are numbered by arena index: `a_user` is `fn0`, `main`
    // `fn1` and the injected `a` `fn2`. The constructed program numbers them in declaration
    // order.
    let analyzed = Analyzed::new(
        "comptime { inject(`{ function a() ~> I32 { 1 } }`); a_user(); }\n\
         function a_user() ~> I32 { a() }\n\
         function main() ~> I32 { a_user() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let a = analyzed.function("a");
    let a_user = analyzed.function("a_user");
    assert_eq!(analyzed.db.function_of(FuncId::new(0)).unwrap(), Some(a));
    assert_eq!(
        analyzed.db.function_of(FuncId::new(1)).unwrap(),
        Some(a_user)
    );
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    let names: Vec<&str> = program
        .functions()
        .map(|(_, function)| function.name())
        .collect();
    assert_eq!(names, ["a", "a_user", "main"]);
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(1)));
}

// --- Own errors by declaration ------------------------------------------------------------

#[test]
fn an_error_in_injected_code_is_not_an_error_of_the_function_containing_the_literal() {
    // The error of `bad` lies inside the literal in `emit`, but `bad`'s check produced it
    // (decision 0014 §7): `emit` keeps its BIR. The second block's run checks the program with
    // `bad` in it and is not affected either.
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function bad() ~> I32 { missing() } }`);\n}\n\
         function probe() ~> I32 { 0 }\n\
         comptime { emit(); }\n\
         comptime { probe(); }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0005"]);
    assert_eq!(analyzed.results(), vec![BlockResult::Committed; 2]);
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("emit")).unwrap(),
        backseat_sema::CheckedFunctionBir::Built(_)
    ));
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("bad")).unwrap(),
        backseat_sema::CheckedFunctionBir::HasErrors
    ));
}
