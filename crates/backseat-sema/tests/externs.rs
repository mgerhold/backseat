//! Tests of extern declarations and unsafe contexts in semantic analysis (decision
//! 0017-first-output-slice, §3–§7, §11): extern functions in the namespace of the file
//! (`E0004`), extern signatures and names without a C counterpart (`E0053`), the entry point,
//! calls outside an unsafe context (`E0051`), unsafe blocks in type checking, injected extern
//! declarations, and compile-time calls of extern functions (`E0050`). The BIR of
//! extern functions and unsafe blocks is tested in `bir.rs`. ASTs are built by parsing and
//! lowering source text; rendered diagnostics are compared with reviewed `insta` snapshots in
//! `tests/snapshots/`.
#![cfg(test)]

mod common;

use backseat_diagnostics::Diagnostic;
use backseat_ir::{FuncId, TerminatorKind};
use backseat_sema::{
    BlockFailure, BlockResult, CheckedBir, CheckedFunctionBir, Definition, EvaluationErrorKind,
    InterpretError, Refusal, Type, Value,
};
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers the file `text`, which has no syntax errors.
    fn new(text: &str) -> Self {
        Self::parse("externs.bs", text)
    }

    /// The positions of the primary labels of all diagnostics with their codes.
    fn positions(&self) -> Vec<(&str, Position)> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.code().unwrap().as_str(),
                    self.position(diagnostic.primary_label().unwrap().span()),
                )
            })
            .collect()
    }
}

/// The extern declaration of `putchar`, as in the reference program.
const PUTCHAR: &str = "unsafe extern function putchar(c: I32) ~> I32;";

/// The example "A call outside an unsafe block" of decision 0017.
const CALL_OUTSIDE_UNSAFE: &str = "\
unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    putchar(72)
}
";

/// The example "A helper with a parameter" of decision 0017.
const HELPER: &str = "\
unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
";

#[test]
fn a_call_outside_an_unsafe_block_is_e0051() {
    let analyzed = Analyzed::new(CALL_OUTSIDE_UNSAFE);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0051");
    assert_eq!(
        diagnostic.message(),
        "call of the unsafe function `putchar` requires an `unsafe` block"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        ((4, 5), vec![((1, 1), "declared unsafe here".to_owned())])
    );
    let label = diagnostic.primary_label().unwrap();
    assert_eq!(analyzed.text(label.span()), "putchar(72)");
    assert_eq!(label.message(), Some("call of an unsafe function"));
    assert_eq!(
        analyzed.text(diagnostic.secondary_labels()[0].span()),
        "unsafe"
    );
    insta::assert_snapshot!(analyzed.rendered());
    // `E0051` is an error of `main`, so it has no BIR.
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
}

#[test]
fn calls_in_unsafe_contexts_are_valid() {
    for body in [
        // The reference program.
        "unsafe { putchar(72); putchar(105); putchar(10); 0 }",
        // A nested unsafe block.
        "unsafe { unsafe { putchar(72) } }",
        // An argument of a call in an unsafe block.
        "unsafe { putchar(putchar(72)) }",
        // An unsafe block as an argument.
        "id(unsafe { putchar(72) })",
        // A transfer in an unsafe block, which does not call the extern function.
        "unsafe { putchar(comptime id(72)) }",
        // A call of an unsafe block in an unsafe block (decision 0017, §5, amended by #510).
        "unsafe { unsafe { putchar(72); putchar }(10) }",
        "unsafe { (putchar)(72) }",
    ] {
        let text = format!(
            "{PUTCHAR}\nfunction id(x: I32) ~> I32 {{ x }}\nfunction main() ~> I32 {{ {body} }}"
        );
        Analyzed::new(&text).assert_builds();
    }
    // A function containing an unsafe block is not unsafe itself.
    Analyzed::new(HELPER).assert_builds();
}

#[test]
fn calls_of_unsafe_blocks_and_groups_need_an_unsafe_context() {
    // Decision 0017, §5, amended by #510: a call of an unsafe block calls its value outside the
    // block, so the call itself needs an unsafe context. A group calls its contents (decision
    // 0032, §11); regression test: `(putchar)(72)` was accepted outside an unsafe block.
    for body in [
        "unsafe { putchar }(72)",
        "unsafe { putchar(65); (putchar) }(72)",
        "(putchar)(72)",
        "((putchar))(72)",
    ] {
        let text = format!("{PUTCHAR}\nfunction main() ~> I32 {{ {body} }}");
        let analyzed = Analyzed::new(&text);
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0051", "{body}");
        assert_eq!(
            diagnostic.message(),
            "call of the unsafe function `putchar` requires an `unsafe` block",
            "{body}"
        );
        let label = diagnostic.primary_label().unwrap();
        assert_eq!(analyzed.text(label.span()), body, "{body}");
        assert_eq!(analyzed.positions(), [("E0051", (2, 26))], "{body}");
    }
}

#[test]
fn unsafe_contexts_are_lexical() {
    // The unsafe block of `main` does not extend into `f`, and a compile-time block is no unsafe
    // context.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\n\
         function f() ~> I32 {{ putchar(1) }}\n\
         function main() ~> I32 {{ unsafe {{ f() }} }}\n\
         comptime {{ putchar(2); }}"
    ));
    assert_eq!(analyzed.codes(), ["E0051", "E0051"]);
    assert_eq!(
        analyzed.positions(),
        [("E0051", (2, 23)), ("E0051", (4, 12))]
    );
}

#[test]
fn naming_an_extern_function_without_calling_it_is_safe() {
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ comptime let p = putchar; putchar; 0 }}"
    ));
    analyzed.assert_builds();
    let Some(Definition::ExternFunction(putchar)) = analyzed.db.lookup("putchar").unwrap() else {
        panic!("`putchar` is no extern function");
    };
    let body = analyzed
        .db
        .program()
        .unwrap()
        .function(analyzed.function("main"))
        .unwrap()
        .body();
    let block = analyzed.db.program().unwrap().block(body).unwrap();
    let statement = analyzed
        .db
        .program()
        .unwrap()
        .stmt(block.statements()[1])
        .unwrap()
        .expr();
    assert_eq!(
        analyzed.db.type_of(statement).unwrap(),
        Some(Type::ExternFunction(putchar))
    );

    // A transfer of it is not: only `I32` values can be transferred.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ comptime putchar; 0 }}"
    ));
    assert_eq!(analyzed.codes(), ["E0039"]);
    assert_eq!(
        analyzed.single().message(),
        "cannot transfer a value of type function `putchar` to runtime"
    );
}

#[test]
fn a_call_through_a_binding_of_an_extern_function_is_e0040() {
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ comptime let p = putchar; comptime p(1) }}"
    ));
    assert_eq!(analyzed.codes(), ["E0040"]);
}

#[test]
fn the_contents_of_an_unsafe_block_are_checked_like_a_body() {
    // The type of an unsafe block is its tail's type, or `Unit` without a tail.
    let analyzed = Analyzed::new(
        "function main() ~> I32 { unsafe { 1; } }\nfunction f() ~> Unit { unsafe { 1 } }",
    );
    assert_eq!(analyzed.codes(), ["E0012", "E0012"]);
    let messages: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "mismatched types: expected `I32`, found `Unit`",
            "mismatched types: expected `Unit`, found `I32`"
        ]
    );
    // The rules of compile-time contexts apply unchanged inside an unsafe block, and the names
    // of the enclosing body are in scope.
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { comptime let b = 1; unsafe { b; comptime x; missing; x } }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0038", "E0054", "E0005"]);
    // Calls in an unsafe block are checked against the callee's signature.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ unsafe {{ putchar(); putchar(unit) }} }}"
    ));
    assert_eq!(analyzed.codes(), ["E0010", "E0012"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0010_labels_an_extern_function_as_declared() {
    // An extern function is declared, not defined, as in `E0007` and `E0051`; a function with a
    // body keeps "function defined here".
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction one() ~> I32 {{ 1 }}\n\
         function main() ~> I32 {{ unsafe {{ putchar(); }}; one(2) }}"
    ));
    assert_eq!(analyzed.codes(), ["E0010", "E0010"]);
    let labels: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| analyzed.labels(diagnostic))
        .collect();
    assert_eq!(
        labels,
        [
            (
                (3, 42),
                vec![((1, 24), "function declared here".to_owned())]
            ),
            ((3, 52), vec![((2, 10), "function defined here".to_owned())]),
        ]
    );
}

#[test]
fn extern_signatures_without_a_c_counterpart_are_e0053() {
    // The examples of decision 0017, §11.
    let analyzed = Analyzed::new(
        "unsafe extern function main() ~> I32;\nunsafe extern function f(u: Unit) ~> I32;",
    );
    assert_eq!(
        analyzed.positions(),
        [("E0053", (1, 24)), ("E0053", (2, 29))]
    );
    insta::assert_snapshot!(analyzed.rendered());

    // `TokenSequence` as a parameter type or the return type.
    let analyzed = Analyzed::new(
        "unsafe extern function f(t: TokenSequence) ~> TokenSequence;\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(
        analyzed.positions(),
        [("E0053", (1, 29)), ("E0053", (1, 47))]
    );
    let [first, _] = analyzed.db.diagnostics().unwrap() else {
        panic!("unexpected result")
    };
    assert_eq!(
        first.message(),
        "type `TokenSequence` cannot be used in an extern function"
    );
    assert_eq!(
        first.notes(),
        ["token sequences exist only at compile time"]
    );

    // `Unit` as the return type is C `void`, and `I32` is C `int`.
    Analyzed::new(
        "unsafe extern function exit(status: I32) ~> Unit;\nfunction main() ~> I32 { 0 }",
    )
    .assert_builds();
}

#[test]
fn erroneous_extern_signatures_make_their_callers_lack_bir() {
    // The parameter of `f` has the error type, so `main`'s call of it cannot be checked: `main`
    // has no BIR, without a diagnostic of its own, and the argument is not reported.
    let analyzed = Analyzed::new(
        "unsafe extern function f(u: Unit) ~> I32;\n\
         function g() ~> I32 { unsafe { f(1) } }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0053"]);
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("g")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    // Unknown types and names that are no types are reported as for functions.
    let analyzed = Analyzed::new(
        "unsafe extern function f(a: Bogus, b: main) ~> putchar;\n\
         unsafe extern function putchar(c: I32) ~> I32;\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0006", "E0007", "E0007"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        analyzed.labels(&diagnostics[2]),
        (
            (1, 48),
            vec![(
                (2, 24),
                "`putchar` is declared here as a function".to_owned()
            )]
        )
    );
}

#[test]
fn extern_functions_share_the_namespace_with_functions() {
    // An extern function and a function with the same name, in either order, and two extern
    // functions.
    for (text, duplicate, first) in [
        (
            "unsafe extern function f() ~> I32;\nfunction f() ~> I32 { 0 }",
            (2, 10),
            (1, 24),
        ),
        (
            "function f() ~> I32 { 0 }\nunsafe extern function f() ~> I32;",
            (2, 24),
            (1, 10),
        ),
        (
            "unsafe extern function f() ~> I32;\nunsafe extern function f() ~> Unit;",
            (2, 24),
            (1, 24),
        ),
    ] {
        let analyzed = Analyzed::new(&format!("{text}\nfunction main() ~> I32 {{ 0 }}"));
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0004", "{text}");
        assert_eq!(
            diagnostic.message(),
            "function `f` is defined more than once"
        );
        assert_eq!(
            analyzed.labels(diagnostic),
            (duplicate, vec![(first, "first defined here".to_owned())]),
            "{text}"
        );
    }
    // Duplicate parameter names are `E0004` too.
    let analyzed = Analyzed::new(
        "unsafe extern function f(a: I32, a: I32) ~> I32;\nfunction main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.positions(), [("E0004", (1, 34))]);
    // A name resolves to the first declaration, also for a call.
    let analyzed = Analyzed::new(
        "unsafe extern function f() ~> I32;\nfunction f() ~> I32 { 0 }\n\
         function main() ~> I32 { f() }",
    );
    assert_eq!(
        analyzed.positions(),
        [("E0004", (2, 10)), ("E0051", (3, 26))]
    );
}

#[test]
fn an_injected_duplicate_names_the_first_declaration_in_the_file() {
    // Owner decision on PR #282: with an extern function and a function of the same name
    // (`E0004`), the "first defined here" label of an injected duplicate is on the declaration
    // that comes first in the file, here the extern `f`, as for `E0004` itself.
    let analyzed = Analyzed::new(
        "unsafe extern function f() ~> I32;\n\
         function f() ~> I32 { 0 }\n\
         function main() ~> I32 { 0 }\n\
         comptime { inject(`{ function f() ~> I32 { 1 } }`); }",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0004", "E0004"],
        "{}",
        analyzed.rendered()
    );
    let first = |diagnostic: &Diagnostic| {
        let label = diagnostic
            .secondary_labels()
            .iter()
            .find(|label| label.message() == "first defined here")
            .unwrap();
        analyzed.position(label.span())
    };
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics
            .iter()
            .map(|diagnostic| (analyzed.labels(diagnostic).0, first(diagnostic)))
            .collect::<Vec<_>>(),
        [((2, 10), (1, 24)), ((4, 31), (1, 24))]
    );
}

#[test]
fn parameters_and_bindings_shadow_extern_functions() {
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction f(putchar: I32) ~> I32 {{ putchar }}\n\
         function main() ~> I32 {{ comptime let putchar = 1; comptime putchar }}"
    ));
    analyzed.assert_builds();
}

#[test]
fn an_extern_main_is_no_entry_point_but_reports_no_e0001() {
    let analyzed = Analyzed::new("unsafe extern function main() ~> I32;");
    assert_eq!(analyzed.codes(), ["E0053"]);
    assert_eq!(analyzed.db.entry_point_diagnostics().unwrap(), []);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "an extern function cannot be named `main`"
    );
    assert_eq!(
        diagnostic.notes(),
        ["the symbol `main` is generated by the compiler and calls the Backseat `main`"]
    );

    // With a function `main` after it, that function is the duplicate.
    let analyzed =
        Analyzed::new("unsafe extern function main() ~> I32;\nfunction main() ~> I32 { 0 }");
    assert_eq!(
        analyzed.positions(),
        [("E0053", (1, 24)), ("E0004", (2, 10))]
    );
    // With a function `main` before it, the extern declaration is the duplicate as well.
    let analyzed =
        Analyzed::new("function main() ~> I32 { 0 }\nunsafe extern function main() ~> I32;");
    assert_eq!(
        analyzed.positions(),
        [("E0004", (2, 24)), ("E0053", (2, 24))]
    );
}

#[test]
fn an_extern_declaration_without_unsafe_is_still_unsafe() {
    // The example "An extern declaration without `unsafe`" of decision 0017: the declaration is
    // parsed as if `unsafe` were present, so the call is `E0051`, without the secondary label.
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "externs.bs",
        "extern function putchar(c: I32) ~> I32;\nfunction main() ~> I32 { putchar(72) }",
    );
    assert_eq!(analyzed.codes(), ["E0052", "E0051"]);
    let diagnostic = &analyzed.db.diagnostics().unwrap()[1];
    assert_eq!(analyzed.labels(diagnostic), ((2, 26), Vec::new()));
}

/// The example "A call at compile time" of decision 0017.
const SHOUT: &str = "\
unsafe extern function putchar(c: I32) ~> I32;

function shout() ~> I32 {
    unsafe { putchar(33) }
}

function main() ~> I32 {
    comptime shout()
}
";

/// The labels of `E0050` for `putchar` in `shout`, which is called at `call` and evaluated at the
/// site `site`.
fn shout_labels(call: Position, site: Position) -> (Position, Vec<(Position, String)>) {
    (
        (4, 14),
        vec![
            (call, "in `shout`, called here".to_owned()),
            (site, "evaluated at compile time here".to_owned()),
        ],
    )
}

#[test]
fn a_compile_time_call_of_an_extern_function_is_e0050() {
    // The example "A call at compile time" of decision 0017: the host refuses the request for
    // `putchar`, so the site fails and `main` has no BIR; `shout` itself is fine.
    let analyzed = Analyzed::new(SHOUT);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0050");
    assert_eq!(
        diagnostic.message(),
        "`putchar` can't be called at compile time"
    );
    assert_eq!(analyzed.labels(diagnostic), shout_labels((8, 14), (8, 5)));
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    assert!(matches!(
        analyzed
            .db
            .function_bir(analyzed.function("shout"))
            .unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());

    // A `comptime let` fails in the same way, at the statement.
    let analyzed = Analyzed::new(&SHOUT.replace(
        "    comptime shout()\n",
        "    comptime let c = shout();\n    comptime c\n",
    ));
    assert_eq!(
        analyzed.labels(analyzed.single()),
        shout_labels((8, 22), (8, 5))
    );
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::HasErrors
    );

    // A call of the extern function in the unit itself has no call-stack label.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ comptime unsafe {{ putchar(33) }} }}"
    ));
    assert_eq!(
        analyzed.labels(analyzed.single()),
        (
            (2, 44),
            vec![((2, 26), "evaluated at compile time here".to_owned())]
        )
    );
}

#[test]
fn a_compile_time_call_inside_an_unsafe_block_is_only_e0050() {
    // The `comptime` inside the unsafe block is in its unsafe context, so the call is no
    // `E0051`; the host refuses it at compile time.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ unsafe {{ comptime putchar(1) }} }}"
    ));
    assert_eq!(analyzed.codes(), ["E0050"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.labels(analyzed.single()),
        (
            (2, 44),
            vec![((2, 35), "evaluated at compile time here".to_owned())]
        )
    );
}

#[test]
fn a_compile_time_block_that_calls_an_extern_function_is_rolled_back() {
    // The block variant of the example "A call at compile time" of decision 0017.
    let analyzed = Analyzed::new(&SHOUT.replace(
        "    comptime shout()\n}\n",
        "    0\n}\n\ncomptime { shout(); }\n",
    ));
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0050");
    assert_eq!(analyzed.labels(diagnostic), shout_labels((11, 12), (11, 1)));
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert!(
        matches!(
            outcomes[0].result(),
            BlockResult::RolledBack {
                failure: BlockFailure::Failed,
                ..
            }
        ),
        "{:?}",
        outcomes[0].result()
    );
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());

    // The block's injection is rolled back with it. While the program is constructed, an extern
    // function keeps its ID when a block injects a function: the block's unit, built before the
    // injection, still calls `putchar`.
    let analyzed = Analyzed::new(&format!(
        "{PUTCHAR}\nfunction main() ~> I32 {{ 0 }}\n\
         comptime {{ inject(`{{ function g() ~> Unit {{ }} }}`); unsafe {{ putchar(33); }}; }}"
    ));
    assert_eq!(analyzed.codes(), ["E0050"]);
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert!(
        matches!(outcomes[0].result(), BlockResult::RolledBack { .. }),
        "{:?}",
        outcomes[0].result()
    );
    assert_eq!(analyzed.db.lookup("g").unwrap(), None);
}

#[test]
fn runtime_calls_of_a_function_that_calls_an_extern_function_are_unaffected() {
    let analyzed = Analyzed::new(&SHOUT.replace("comptime shout()", "shout()"));
    analyzed.assert_builds();
    // Next to the failed compile-time call, a runtime call of `shout` is unaffected.
    let analyzed = Analyzed::new(&format!("{SHOUT}\nfunction later() ~> I32 {{ shout() }}"));
    assert_eq!(analyzed.codes(), ["E0050"]);
    assert!(matches!(
        analyzed
            .db
            .function_bir(analyzed.function("later"))
            .unwrap(),
        CheckedFunctionBir::Built(_)
    ));
}

#[test]
fn interpreting_a_function_that_reaches_an_extern_call_fails_with_the_refusal() {
    // `Database::interpret` reports the stop at the extern call as a failed run with
    // `Refusal::Extern`; the innermost stack entry is the call of `putchar` in `shout`.
    let analyzed = Analyzed::new(&SHOUT.replace("comptime shout()", "shout()"));
    let result = analyzed.db.interpret(analyzed.function("main")).unwrap();
    let Err(InterpretError::Failed(error)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(
        error.kind,
        EvaluationErrorKind::Host(Refusal::Extern(FuncId::new(0)))
    );
    let functions: Vec<_> = error.stack.iter().map(|frame| frame.function).collect();
    assert_eq!(
        functions,
        [Some(FuncId::new(0)), Some(FuncId::new(1)), None]
    );
    assert_eq!(
        analyzed.position(error.stack[0].call_span.unwrap()),
        (4, 14)
    );
    assert!(
        analyzed
            .db
            .extern_function_of(FuncId::new(0))
            .unwrap()
            .is_some()
    );

    // An extern call that `main` never reaches does not stop the run.
    let analyzed = Analyzed::new(&SHOUT.replace("comptime shout()", "7"));
    analyzed.assert_builds();
    assert_eq!(
        analyzed.db.interpret(analyzed.function("main")).unwrap(),
        Ok(Value::I32(7))
    );
}

#[test]
fn an_injected_extern_declaration_is_checked_like_a_declaration_of_the_file() {
    let analyzed = Analyzed::new(
        "comptime { inject(`{ unsafe extern function putchar(c: I32) ~> I32; }`); }\n\
         function main() ~> I32 { unsafe { putchar(72); 0 } }",
    );
    analyzed.assert_builds();
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("unexpected result")
    };
    let putchar = program.extern_function(FuncId::new(0)).unwrap();
    assert_eq!(putchar.name(), "putchar");
    let main = program.function(FuncId::new(1)).unwrap();
    let callees: Vec<_> = main
        .blocks()
        .filter_map(|(_, block)| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Call { callee, .. } => Some(callee.to_string()),
            TerminatorKind::Return
            | TerminatorKind::Intrinsic { .. }
            | TerminatorKind::Splice { .. }
            | TerminatorKind::Class { .. }
            | TerminatorKind::PathCall { .. } => None,
        })
        .collect();
    assert_eq!(callees, ["const fn0"]);

    // Its problems are reported with the injection labels, and a call of it outside an unsafe
    // block is `E0051`.
    let analyzed = Analyzed::new(
        "comptime { inject(`{ unsafe extern function putchar(c: Unit) ~> I32; }`); }\n\
         function main() ~> I32 { putchar(unit) }",
    );
    assert_eq!(analyzed.codes(), ["E0053", "E0051"]);
    let [unit, _] = analyzed.db.diagnostics().unwrap() else {
        panic!("unexpected result")
    };
    assert_eq!(
        analyzed.labels(unit),
        (
            (1, 56),
            vec![
                ((1, 12), "injected here".to_owned()),
                ((1, 1), "injected by this compile-time block".to_owned())
            ]
        )
    );
    // A duplicate of an attached function is rejected.
    let analyzed = Analyzed::new(
        "function putchar() ~> I32 { 0 }\n\
         comptime { inject(`{ unsafe extern function putchar(c: I32) ~> I32; }`); }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_problems_of_an_extern_declaration_injected_by_a_failed_block_are_reported() {
    // The block injects an extern declaration with an error and a function that calls it, then
    // calls that function through `run`, which sees the injection: the injected function has no
    // BIR, so the block is rolled back, and the problem of the detached extern declaration is
    // reported by the block's outcome. `run` itself cannot find `g` in the program.
    let analyzed = Analyzed::new(
        "function run() ~> Unit { g(); }\n\
         comptime {\n    inject(`{\n        unsafe extern function f(u: Unit) ~> I32;\n        \
         function g() ~> I32 { unsafe { f(unit) } }\n    }`);\n    run();\n}\n\
         function main() ~> I32 { 0 }",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert!(matches!(
        analyzed.db.block_outcomes().unwrap()[0].result(),
        BlockResult::RolledBack { .. }
    ));
    assert_eq!(analyzed.codes(), ["E0005", "E0053"]);
}
