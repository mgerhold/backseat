//! Tests of `inject` at the level of the [`Database`] (decision 0016-token-sequences-and-inject,
//! §3–§10; decision 0014-transactions-and-compile-time-blocks, §3, §7, §8): the reference
//! programs of #189 (roadmap §5.1, criteria 1 and 2), the order and provenance of injected
//! declarations, rejected injections (syntax errors, injected blocks, empty sequences,
//! duplicates) that roll the block back, `E0049` outside a block's run, the report of kept
//! `E0005` diagnostics after the last block, and errors in injected code. Diagnostics are
//! compared as rendered text with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use backseat_ast::{Ast, DeclId, Origin, Provenance};
use backseat_diagnostics::Diagnostic;
use backseat_ir::{Constant, Operand, TerminatorKind};
use backseat_sema::{
    BlockFailure, BlockResult, Capability, CheckedBir, CheckedFunctionBir, ExecutionPolicy,
    InterpretError, Value,
};
use common::Analyzed;

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("inject.bs", text)
    }

    /// The constructed program.
    fn program(&self) -> &Ast {
        self.db.program().unwrap()
    }

    /// The names of the declarations of a file root, `comptime` for a block.
    fn names(ast: &Ast) -> Vec<String> {
        ast.decls(ast.modules().next().unwrap())
            .map(|decl| match decl {
                DeclId::Function(id) => ast.function(id).unwrap().name().unwrap().text().to_owned(),
                DeclId::ExternFunction(id) => {
                    let name = ast.extern_function(id).unwrap().name().unwrap().text();
                    format!("extern {name}")
                }
                DeclId::Class(id) => {
                    let name = ast.class(id).unwrap().name().unwrap().text();
                    format!("class {name}")
                }
                DeclId::ComptimeBlock(_) => "comptime".to_owned(),
            })
            .collect()
    }

    /// The source text of the primary label of `diagnostic` and its message.
    fn primary(&self, diagnostic: &Diagnostic) -> (&str, String) {
        let label = diagnostic.primary_label().unwrap();
        (
            self.text(label.span()),
            label.message().unwrap_or_default().to_owned(),
        )
    }

    /// The texts of the secondary labels of `diagnostic` with their messages.
    fn secondary<'a>(&'a self, diagnostic: &'a Diagnostic) -> Vec<(&'a str, &'a str)> {
        diagnostic
            .secondary_labels()
            .iter()
            .map(|label| (self.text(label.span()), label.message()))
            .collect()
    }
}

/// The reference program `examples/inject-answer.bs` of #189 (decision 0016, Examples).
const INJECT_ANSWER: &str = include_str!("../../../examples/inject-answer.bs");

/// The reference program `examples/inject-helper.bs` of #189 (decision 0016, Examples).
const INJECT_HELPER: &str = include_str!("../../../examples/inject-helper.bs");

/// Asserts that the program of `analyzed` builds and that `main` calls `answer` in its BIR.
fn assert_main_calls_answer(analyzed: &Analyzed) {
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    let id = |name: &str| {
        program
            .functions()
            .find(|(_, function)| function.name() == name)
            .unwrap()
            .0
    };
    let answer = id("answer");
    let main = program.function(id("main")).unwrap();
    let calls_answer = main.blocks().any(|(_, block)| {
        matches!(
            block.terminator.as_ref().map(|terminator| &terminator.kind),
            Some(TerminatorKind::Call {
                callee: Operand::Constant(Constant::Function(callee)),
                ..
            }) if *callee == answer
        )
    });
    assert!(calls_answer, "{}", program.dump());
    // The interpreter agrees.
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(42)));
}

// --- Reference programs ------------------------------------------------------------------

#[test]
fn a_block_injects_a_function_that_main_calls() {
    let analyzed = Analyzed::new(INJECT_ANSWER);
    assert_main_calls_answer(&analyzed);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    insta::assert_snapshot!(program.dump());
    // The input is unchanged; the program has `answer` after the block.
    assert_eq!(Analyzed::names(analyzed.db.ast()), ["main", "comptime"]);
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["main", "comptime", "answer"]
    );
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("one block expected");
    };
    assert_eq!(outcome.result(), &BlockResult::Committed);
    // Provenance: the block, the `inject` call and the tokens inside the literal.
    let answer = analyzed.function("answer");
    let provenance = analyzed.program().provenance(answer).unwrap();
    let Provenance::Injected {
        origin,
        call,
        span,
        splice: None,
    } = provenance
    else {
        panic!("injected provenance expected: {provenance:?}");
    };
    assert_eq!(*origin, Origin::Block(outcome.block()));
    assert_eq!(
        analyzed.text(*call),
        "inject(`{\n        function answer() ~> I32 {\n            42\n        }\n    }`)"
    );
    assert_eq!(
        analyzed.text(span.unwrap()),
        "function answer() ~> I32 {\n            42\n        }"
    );
    let name = analyzed.program().function(answer).unwrap().name().unwrap();
    assert_eq!(analyzed.text(name.provenance().span().unwrap()), "answer");
}

#[test]
fn a_helper_injects_at_the_block_that_calls_it() {
    let analyzed = Analyzed::new(INJECT_HELPER);
    assert_main_calls_answer(&analyzed);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    insta::assert_snapshot!(program.dump());
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["emit", "comptime", "answer", "main"]
    );
    let answer = analyzed.function("answer");
    let Some(Provenance::Injected { origin, call, .. }) = analyzed.program().provenance(answer)
    else {
        panic!("injected provenance expected");
    };
    assert_eq!(
        *origin,
        Origin::Block(analyzed.db.block_outcomes().unwrap()[0].block())
    );
    // The call is the one in the helper.
    assert_eq!(
        analyzed.text(*call),
        "inject(`{\n        function answer() ~> I32 {\n            42\n        }\n    }`)"
    );
    assert_eq!(call.range().start(), 30.into());
}

// --- Order -------------------------------------------------------------------------------

#[test]
fn injections_follow_the_block_and_its_earlier_injections_in_order() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 { a() }\n\
         comptime {\n    inject(`{ function a() ~> I32 { b() } function b() ~> I32 { c() } }`);\n    \
         inject(`{ function c() ~> I32 { 1 } }`);\n}\n\
         function last() ~> Unit { }\n\
         comptime {\n    inject(`{ function d() ~> Unit { } }`);\n}\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["main", "comptime", "a", "b", "c", "last", "comptime", "d"]
    );
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(1)));
}

#[test]
fn an_injected_class_joins_the_program_with_its_static_functions_at_its_position() {
    // Decision 0021-reflection, §13: an injected class is complete on insertion, and its
    // static functions are numbered at its position.
    let analyzed = Analyzed::new(
        "class Point { x: I32; }\n\
         comptime {\n    inject(`{ class Early { a: I32; function two() ~> I32 { 2 } } \
         function c() ~> I32 { 2 } }`);\n}\n\
         function main() ~> I32 { Early::two() }\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["class Point", "comptime", "class Early", "c", "main"]
    );
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(2)));
}

#[test]
fn a_block_in_an_injected_class_is_not_supported_yet() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ class Early { a: I32; comptime { } } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0023"]);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "injecting compile-time blocks is not supported yet"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ("comptime", "not supported yet".to_owned())
    );
    // The block is rolled back: the class does not join the program.
    assert_eq!(Analyzed::names(analyzed.program()), ["comptime", "main"]);
}

#[test]
fn duplicate_members_of_an_injected_class_reject_the_call() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ class Early { a: I32; a: I32; } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.message(), "field `a` is declared more than once");
    assert_eq!(
        analyzed.primary(diagnostic),
        ("a", "injected again here".to_owned())
    );
    assert_eq!(
        diagnostic.secondary_labels()[0].message(),
        "first injected here"
    );
    assert_eq!(Analyzed::names(analyzed.program()), ["comptime", "main"]);
}

#[test]
fn an_injected_function_that_collides_with_a_class_is_a_duplicate() {
    // Classes share the namespace with functions (decision 0020-classes-and-type-values, §1),
    // also for injected functions (owner preference 3 on #333).
    let analyzed = Analyzed::new(
        "class Point { }\n\
         comptime {\n    inject(`{ function Point() ~> I32 { 2 } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "the name `Point` is defined more than once"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ("Point", "injected again here".to_owned())
    );
    assert_eq!(
        analyzed.secondary(diagnostic)[0],
        ("Point", "first defined here")
    );
    assert_eq!(diagnostic.help(), ["rename one of them"]);
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["class Point", "comptime", "main"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn injected_code_may_contain_compile_time_code_evaluated_in_the_program() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 { answer() }\n\
         comptime {\n    inject(`{ function answer() ~> I32 { comptime base() }\n\
         function base() ~> I32 { comptime 42 } }`);\n}\n",
    );
    assert_main_calls_answer(&analyzed);
}

#[test]
fn a_literal_in_an_injected_function_gets_a_handle_after_those_of_the_input() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 { 0 }\n\
         comptime {\n    inject(`{ function make() ~> TokenSequence { `{ x }` } }`);\n}\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::Built(_)));
    // `tokens0` is the literal of the block; the injected literal is `tokens1`. `main` does not
    // reach `make` at runtime, so its BIR is not part of the runtime program (decision
    // 0033-core-library-and-prelude, §14).
    let CheckedFunctionBir::Built(make) = analyzed
        .db
        .function_bir(analyzed.function("make"))
        .unwrap()
    else {
        panic!("`make` should have BIR");
    };
    assert!(make.dump().contains("const tokens1"), "{}", make.dump());
    let literal = analyzed
        .db
        .token_sequence(backseat_sema::TokenSequenceHandle::new(1))
        .unwrap()
        .unwrap();
    let span = analyzed
        .program()
        .provenance(literal)
        .unwrap()
        .span()
        .unwrap();
    assert_eq!(analyzed.text(span), "`{ x }`");
}

// --- Rejected injections -----------------------------------------------------------------

#[test]
fn a_syntax_error_in_injected_tokens_rolls_the_block_back() {
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function answer() I32 { 42 } }`);\n}\n\n\
         comptime {\n    emit();\n}\n\nfunction main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let [diagnostic] = analyzed.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0021");
    assert_eq!(
        analyzed.primary(diagnostic),
        ("I32", "expected `~>`".to_owned())
    );
    assert_eq!(
        analyzed.secondary(diagnostic),
        [
            (
                "inject(`{ function answer() I32 { 42 } }`)",
                "these tokens are injected here"
            ),
            ("emit()", "in `emit`, called here"),
            ("comptime", "evaluated at compile time here"),
        ]
    );
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("one block expected");
    };
    assert_eq!(
        outcome.result(),
        &BlockResult::RolledBack {
            detached: Vec::new(),
            failure: BlockFailure::Failed,
        }
    );
    // `emit` itself has no error.
    let emit = analyzed.function("emit");
    assert!(matches!(
        analyzed.db.function_bir(emit).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
}

#[test]
fn every_syntax_error_of_the_tokens_is_reported() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function a() I32 { 1 } function b() ~> I32 { 1 2 } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0021", "E0021"]);
}

#[test]
fn an_injected_block_is_not_supported_yet() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function f() ~> Unit { } comptime { } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(analyzed.codes(), ["E0023"]);
    // Nothing is inserted, also not the valid function: all or nothing.
    assert_eq!(Analyzed::names(analyzed.program()), ["comptime", "main"]);
    assert_eq!(analyzed.db.lookup("f").unwrap(), None);
}

#[test]
fn an_empty_sequence_is_rejected_at_its_closer() {
    for literal in ["`{ }`", "`{}`", "`{ // only trivia\n }`"] {
        let text =
            format!("comptime {{\n    inject({literal});\n}}\nfunction main() ~> I32 {{ 0 }}\n");
        let analyzed = Analyzed::new(&text);
        let [diagnostic] = analyzed.db.diagnostics().unwrap() else {
            panic!("one diagnostic expected for {literal}");
        };
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0021");
        assert_eq!(
            diagnostic.message(),
            "expected a declaration, found the end of the token sequence"
        );
        assert_eq!(
            analyzed.primary(diagnostic),
            ("}`", "expected a declaration".to_owned())
        );
        assert_eq!(diagnostic.help(), ["inject one or more declarations"]);
    }
    let analyzed =
        Analyzed::new("comptime {\n    inject(`{ }`);\n}\nfunction main() ~> I32 { 0 }\n");
    insta::assert_snapshot!(analyzed.rendered());
}

/// The duplicate of decision 0016, Examples.
const DUPLICATE: &str = "\
function answer() ~> I32 { 42 }

comptime {
    inject(`{ function helper() ~> I32 { 1 } }`);
    inject(`{ function answer() ~> I32 { 7 } }`);
}

function main() ~> I32 { helper() }
";

#[test]
fn a_duplicate_rolls_back_the_block_and_its_earlier_injections() {
    let analyzed = Analyzed::new(DUPLICATE);
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(analyzed.codes(), ["E0004", "E0005"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        analyzed.primary(&diagnostics[0]),
        ("answer", "injected again here".to_owned())
    );
    assert_eq!(
        analyzed.secondary(&diagnostics[0]),
        [
            ("answer", "first defined here"),
            (
                "inject(`{ function answer() ~> I32 { 7 } }`)",
                "injected here"
            ),
            ("comptime", "evaluated at compile time here"),
        ]
    );
    // The original subtree is retained: the root is the input again, and `helper` is detached
    // but kept in the store with its provenance.
    assert_eq!(
        Analyzed::names(analyzed.program()),
        ["answer", "comptime", "main"]
    );
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("one block expected");
    };
    let BlockResult::RolledBack {
        detached,
        failure: BlockFailure::Failed,
    } = outcome.result()
    else {
        panic!("rolled back expected: {outcome:?}");
    };
    let [DeclId::Function(helper)] = detached[..] else {
        panic!("`helper` should be detached: {detached:?}");
    };
    let program = analyzed.program();
    assert_eq!(program.parent(helper), None);
    assert_eq!(
        program.function(helper).unwrap().name().unwrap().text(),
        "helper"
    );
    assert!(matches!(
        program.provenance(helper),
        Some(Provenance::Injected { origin, .. }) if *origin == Origin::Block(outcome.block())
    ));
    assert_eq!(analyzed.db.lookup("helper").unwrap(), None);
}

#[test]
fn duplicates_count_earlier_injections_and_the_same_call_but_not_built_in_names() {
    // Within one call.
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function f() ~> Unit { } function f() ~> Unit { } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    let diagnostic = &analyzed.db.diagnostics().unwrap()[0];
    let first = &diagnostic.secondary_labels()[0];
    assert_eq!(first.message(), "first injected here");
    assert!(
        first.span().range().start() < diagnostic.primary_label().unwrap().span().range().start()
    );
    // Against a function that an earlier block injected.
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function f() ~> Unit { } }`);\n}\n\
         comptime {\n    inject(`{ function f() ~> Unit { } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    let diagnostic = &analyzed.db.diagnostics().unwrap()[0];
    assert_eq!(analyzed.text(diagnostic.secondary_labels()[0].span()), "f");
    assert_eq!(
        diagnostic.secondary_labels()[0].span().range().start(),
        34.into()
    );
    // A built-in name is no duplicate: the injected function takes precedence.
    let analyzed = Analyzed::new(
        "function main() ~> I32 { read_env() }\n\
         comptime {\n    inject(`{ function read_env() ~> I32 { 3 } }`);\n}\n",
    );
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(3)));
}

#[test]
fn inside_a_block_a_denied_read_env_rolls_back_the_blocks_injections() {
    // Moved from #213: the block injects `answer`, then its read is denied.
    let mut analyzed = Analyzed::new(
        "function main() ~> I32 { 0 }\n\
         comptime {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n    read_env(`{ PORT }`);\n}\n",
    );
    // An empty environment: every variable is unset.
    analyzed
        .db
        .set_environment(Rc::new(BTreeMap::<String, String>::new()));
    assert_eq!(analyzed.codes(), ["E0045"]);
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("one block expected");
    };
    let BlockResult::RolledBack { detached, .. } = outcome.result() else {
        panic!("rolled back expected");
    };
    assert_eq!(detached.len(), 1);
    assert_eq!(Analyzed::names(analyzed.program()), ["main", "comptime"]);
    assert_eq!(analyzed.db.lookup("answer").unwrap(), None);
    // With the grant, the read fails differently (unset), and the block still rolls back.
    analyzed.db.set_execution_policy(ExecutionPolicy {
        capabilities: [Capability::ReadEnv("PORT".to_owned())].into(),
        ..ExecutionPolicy::default()
    });
    assert_eq!(analyzed.codes(), ["E0046"]);
    assert_eq!(analyzed.db.lookup("answer").unwrap(), None);
}

// --- Outside a block's run ---------------------------------------------------------------

#[test]
fn inject_outside_a_blocks_run_is_e0049() {
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n\n\
         function main() ~> I32 {\n    comptime let done = emit();\n    0\n}\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(analyzed.codes(), ["E0049"]);
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    assert_eq!(analyzed.db.lookup("answer").unwrap(), None);
}

#[test]
fn a_transfer_and_an_evaluation_nested_in_a_block_cannot_inject() {
    // A transfer of a function that injects.
    let analyzed = Analyzed::new(
        "function emit() ~> I32 {\n    inject(`{ function f() ~> Unit { } }`);\n    1\n}\n\
         function main() ~> I32 { comptime emit() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0049"]);
    // An evaluation in a function that a block calls: the block fails with it.
    let analyzed = Analyzed::new(
        "function emit() ~> I32 {\n    inject(`{ function f() ~> Unit { } }`);\n    1\n}\n\
         function helper() ~> I32 { comptime emit() }\n\
         comptime { helper(); }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert!(
        analyzed.codes().contains(&"E0049"),
        "{:?}",
        analyzed.codes()
    );
    assert_eq!(analyzed.db.lookup("f").unwrap(), None);
}

#[test]
fn interpreting_a_function_that_injects_fails() {
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function f() ~> Unit { } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let emit = analyzed.function("emit");
    assert!(matches!(
        analyzed.db.interpret(emit).unwrap(),
        Err(InterpretError::Failed(_))
    ));
}

// --- Static checks of `inject` -----------------------------------------------------------

#[test]
fn inject_is_checked_like_other_intrinsics() {
    // A wrong argument type.
    let analyzed = Analyzed::new("comptime { inject(42); }\nfunction main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.codes(), ["E0012"]);
    // Used as a value.
    let analyzed = Analyzed::new("comptime { inject; }\nfunction main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.codes(), ["E0008"]);
    // A misspelled name.
    let analyzed = Analyzed::new("comptime { injekt(`{ }`); }\nfunction main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.codes(), ["E0005"]);
    // A declared function named `inject` takes precedence.
    let analyzed =
        Analyzed::new("function inject() ~> I32 { 5 }\nfunction main() ~> I32 { inject() }\n");
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
}

#[test]
fn inject_reachable_at_runtime_is_e0048() {
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function f() ~> Unit { } }`);\n}\n\
         function main() ~> I32 {\n    emit();\n    0\n}\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(analyzed.codes(), ["E0048"]);
}

// --- Names injected by a later block -----------------------------------------------------

#[test]
fn a_name_injected_only_by_a_later_block_is_reported_with_a_note() {
    // The example of decision 0016: the use is in a function that the first block needs.
    let analyzed = Analyzed::new(
        "function main() ~> I32 { answer() }\n\ncomptime {\n    show();\n}\n\n\
         function show() ~> Unit {\n    answer();\n}\n\n\
         comptime {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let [diagnostic] = analyzed.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(analyzed.primary(diagnostic).0, "answer");
    assert_eq!(
        analyzed.secondary(diagnostic),
        [
            ("comptime", "injected by this later compile-time block"),
            ("comptime", "needed when this compile-time block runs"),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        ["injected only by a later compile-time block; blocks run in source order"]
    );
    assert_eq!(diagnostic.help(), ["move that block before this one"]);
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    // The block's outcome keeps the diagnostic.
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert_eq!(outcomes[0].kept_diagnostics().len(), 1);
    assert_eq!(outcomes[1].result(), &BlockResult::Committed);
}

#[test]
fn a_name_in_a_block_body_injected_only_later_gets_the_note() {
    let analyzed = Analyzed::new(
        "comptime { later(); }\n\
         comptime { inject(`{ function later() ~> Unit { } }`); }\n\
         function main() ~> I32 { 0 }\n",
    );
    let [diagnostic] = analyzed.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(analyzed.primary(diagnostic).0, "later");
    assert_eq!(
        analyzed.secondary(diagnostic),
        [("comptime", "injected by this later compile-time block")]
    );
    assert_eq!(diagnostic.help(), ["move that block before this one"]);
    assert_eq!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        &BlockResult::NotPerformed
    );
}

#[test]
fn a_name_that_no_block_injects_is_a_plain_e0005() {
    // The later block rolls back, so the name is not injected: no note.
    let analyzed = Analyzed::new(
        "comptime { show(); }\nfunction show() ~> Unit { later(); }\n\
         comptime { inject(`{ function later() ~> Unit { } }`); inject(`{ }`); }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0005", "E0021"]);
    // Reported once, by the final analysis.
    assert_eq!(diagnostics[0].notes(), Vec::<String>::new());
    assert_eq!(diagnostics[0].secondary_labels(), []);
}

#[test]
fn a_kept_diagnostic_of_several_blocks_is_reported_once() {
    let analyzed = Analyzed::new(
        "comptime { show(); }\ncomptime { show(); }\nfunction show() ~> Unit { later(); }\n\
         comptime { inject(`{ function later() ~> Unit { } }`); }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0005"]);
}

// --- Errors in injected code -------------------------------------------------------------

#[test]
fn errors_in_injected_code_are_ordinary_diagnostics_labeled_by_provenance() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 { answer() }\n\
         comptime {\n    inject(`{ function answer() ~> I32 { missing() } }`);\n}\n",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let [diagnostic] = analyzed.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(analyzed.primary(diagnostic).0, "missing");
    assert_eq!(
        analyzed.secondary(diagnostic),
        [
            (
                "inject(`{ function answer() ~> I32 { missing() } }`)",
                "injected here"
            ),
            ("comptime", "injected by this compile-time block"),
        ]
    );
    // The block commits: errors in injected code don't roll it back.
    assert_eq!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        &BlockResult::Committed
    );
}

#[test]
fn diagnostics_outside_injected_code_get_no_injection_labels() {
    // No `main` and an unresolved name in a declared function, in a program with an injected
    // function.
    let analyzed = Analyzed::new(
        "function helper() ~> I32 { missing() }\n\
         comptime {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0005", "E0001"]);
    for diagnostic in diagnostics {
        assert!(
            diagnostic
                .secondary_labels()
                .iter()
                .all(|label| label.message() != "injected here"),
            "{diagnostic:?}"
        );
    }
    assert_eq!(analyzed.primary(&diagnostics[0]).0, "missing");
    assert_eq!(analyzed.primary(&diagnostics[1]).0, "");
}
