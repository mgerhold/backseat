//! Tests of function parameters in semantic analysis (decision 0017-first-output-slice, §2,
//! §11): the types of parameters, scopes and lookup with shadowing, duplicate parameters
//! (`E0004`), parameters at compile time (`E0054`), the arguments of calls (`E0010`, `E0012`),
//! functions with `TokenSequence` parameters (`E0048`), cascades, and parameters at compile time
//! and in interpreted runs. `E0002` is tested in `entry_point.rs`, the BIR of parameters in
//! `bir.rs`. ASTs are built by parsing and lowering source text; rendered diagnostics are
//! compared with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

mod common;

use backseat_base::Span;
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::{
    CheckedBir, Definition, EvaluationSite, FunctionSignature, InterpretError, Type, Value,
};
use common::Analyzed;

/// A one-based line and column.
type Position = (u32, u32);

impl Analyzed {
    /// Parses and lowers the file `text`, which has no syntax errors.
    fn new(text: &str) -> Self {
        Self::parse("parameters.bs", text)
    }

    /// The source text of `span`.
    fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }

    /// The one-based line and column at which `span` starts.
    fn position(&self, span: Span) -> (u32, u32) {
        let line_col = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        (line_col.line() + 1, line_col.column() + 1)
    }

    /// The position of the primary label of `diagnostic` and the positions of its secondary
    /// labels with their messages.
    fn labels(&self, diagnostic: &Diagnostic) -> (Position, Vec<(Position, String)>) {
        let primary = self.position(diagnostic.primary_label().unwrap().span());
        let secondary = diagnostic
            .secondary_labels()
            .iter()
            .map(|label| (self.position(label.span()), label.message().to_owned()))
            .collect();
        (primary, secondary)
    }

    /// The only diagnostic of the file.
    fn single(&self) -> &Diagnostic {
        let [diagnostic] = self.db.diagnostics().unwrap() else {
            panic!(
                "expected one diagnostic: {:#?}",
                self.db.diagnostics().unwrap()
            );
        };
        diagnostic
    }

    /// The signature of the function named `name`.
    fn signature(&self, name: &str) -> FunctionSignature {
        let Some(Definition::Function(function)) = self.db.lookup(name).unwrap() else {
            panic!("`{name}` is not a function");
        };
        self.db.function_signature(function).unwrap().unwrap()
    }

    /// The result of the interpreted `main`.
    fn interpret_main(&self) -> Result<Value, InterpretError> {
        let Some(Definition::Function(main)) = self.db.lookup("main").unwrap() else {
            panic!("no `main`");
        };
        self.db.interpret(main).unwrap()
    }

    /// The program's BIR, which must exist.
    fn assert_builds(&self) {
        assert_eq!(self.codes(), Vec::<&str>::new(), "{}", self.rendered());
        assert!(
            matches!(self.db.bir().unwrap(), CheckedBir::Built(_)),
            "{:?}",
            self.db.bir().unwrap()
        );
    }
}

/// The differential fixture of decision 0017 (Examples).
const PICK: &str = "\
function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
";

#[test]
fn parameter_types_are_resolved_like_return_types() {
    let analyzed = Analyzed::new(
        "function f(a: I32, b: Unit, c: TokenSequence) ~> I32 { a }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let signature = analyzed.signature("f");
    assert_eq!(
        signature.params(),
        [Type::I32, Type::Unit, Type::TokenSequence]
    );

    // An unknown name is `E0006`, a name that is not a type `E0007`; the signature has errors.
    let analyzed = Analyzed::new(
        "function f(a: Bogus, b: main, c: read_env) ~> I32 { 0 }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0006", "E0007", "E0007"]);
    let positions: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| analyzed.labels(diagnostic).0)
        .collect();
    assert_eq!(positions, [(1, 15), (1, 25), (1, 34)]);
    let signature = analyzed.signature("f");
    assert_eq!(signature.params(), [Type::Error, Type::Error, Type::Error]);
}

#[test]
fn parameter_names_are_not_visible_in_types() {
    // Both types resolve to the built-in type, and the body's `I32` is the parameter.
    let analyzed =
        Analyzed::new("function f(I32: I32) ~> I32 { I32 }\nfunction main() ~> I32 { f(42) }");
    analyzed.assert_builds();
    assert_eq!(analyzed.signature("f").params(), [Type::I32]);
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(42)));
    // A later parameter's name does not shadow the type of an earlier or later one.
    let analyzed = Analyzed::new(
        "function f(a: Unit, Unit: I32, b: Unit) ~> I32 { Unit }\n\
         function main() ~> I32 { f(unit, 7, unit) }",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(7)));
}

#[test]
fn a_parameter_shadows_functions_and_built_in_names() {
    let analyzed = Analyzed::new(
        "function g() ~> I32 { 1 }\n\
         function f(g: I32, read_env: I32, inject: I32) ~> I32 { g; inject; read_env }\n\
         function main() ~> I32 { f(10, 20, 30) }",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(20)));
    // A parameter is not callable like the function it shadows.
    let analyzed = Analyzed::new(
        "function g() ~> I32 { 1 }\n\
         function f(g: I32) ~> I32 { g() }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0011"]);
    assert_eq!(
        analyzed.single().message(),
        "`g` of type `I32` is not callable"
    );
    // A parameter with the name of its function is no duplicate; in the body, the name is the
    // parameter.
    let analyzed =
        Analyzed::new("function f(f: I32) ~> I32 { f }\nfunction main() ~> I32 { f(5) }");
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(5)));
}

#[test]
fn a_comptime_let_shadows_a_parameter() {
    // After the binding, `x` is the binding: at compile time its value, at runtime `E0038`.
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { comptime let x = 5; comptime x }\n\
         function main() ~> I32 { f(1) }",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(5)));
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { comptime let x = 5; x }\n\
         function main() ~> I32 { f(1) }",
    );
    assert_eq!(analyzed.codes(), ["E0038"]);
    // Before the binding, and in its own initializer, `x` is the parameter.
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { x; comptime let x = 5; comptime x }\n\
         function main() ~> I32 { f(1) }",
    );
    analyzed.assert_builds();
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { comptime let x = x; 0 }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0054"]);
}

#[test]
fn a_parameter_is_visible_only_in_its_own_body() {
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 { x }\nfunction main() ~> I32 { x }\ncomptime { x; }",
    );
    // The second `E0005` is the block's, reported by its outcome, which rolls it back.
    assert_eq!(analyzed.codes(), ["E0005", "E0005"]);
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert_eq!(outcomes.len(), 1);
    let codes: Vec<_> = outcomes[0]
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str))
        .collect();
    assert_eq!(codes, [Some("E0005")]);
}

#[test]
fn duplicate_parameters_are_reported_at_the_duplicate() {
    // Decision 0017 §11: `E0004` at 1:20, with the secondary label on the first.
    let analyzed =
        Analyzed::new("function f(a: I32, a: I32) ~> Unit { }\nfunction main() ~> I32 { 0 }");
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0004");
    assert_eq!(
        diagnostic.message(),
        "parameter `a` is declared more than once"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        ((1, 20), vec![((1, 12), "first declared here".to_owned())])
    );
    // Each later duplicate is reported once, pointing at the first; the name resolves to the
    // first parameter.
    let analyzed = Analyzed::new(
        "function f(a: I32, b: Unit, a: Unit, a: I32) ~> I32 { a }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0004", "E0004"]);
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(analyzed.labels(diagnostic).1[0].0, (1, 12));
    }
}

#[test]
fn a_parameter_at_compile_time_is_e0054() {
    // Decision 0017, Examples: `E0054` at 2:14 with the secondary label at 2:5.
    let analyzed = Analyzed::new(
        "function twice(x: I32) ~> I32 {\n    comptime x\n}\nfunction main() ~> I32 { 0 }",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0054");
    assert_eq!(
        diagnostic.message(),
        "parameter `x` cannot be used at compile time"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 14),
            vec![((2, 5), "compile-time context starts here".to_owned())]
        )
    );
    assert_eq!(
        analyzed.text(diagnostic.secondary_labels()[0].span()),
        "comptime"
    );
    assert_eq!(
        diagnostic.notes(),
        ["a parameter has a value only while its function runs"]
    );
    assert_eq!(
        diagnostic.help(),
        ["pass the value as an argument of the function that is called at compile time"]
    );
    // Decision 0017 §11: the one-line example, primary at 1:38, secondary at 1:29.
    let analyzed =
        Analyzed::new("function f(x: I32) ~> I32 { comptime x }\nfunction main() ~> I32 { 0 }");
    assert_eq!(
        analyzed.labels(analyzed.single()),
        (
            (1, 38),
            vec![((1, 29), "compile-time context starts here".to_owned())]
        )
    );
}

#[test]
fn every_compile_time_context_rejects_parameters() {
    // The initializer of a `comptime let`, with the label on its `comptime`; an argument inside a
    // `comptime` operand; the operand of the outermost `comptime`.
    let analyzed = Analyzed::new(
        "function id(v: I32) ~> I32 { v }\n\
         function f(x: I32, y: I32) ~> I32 {\n\
         \x20   comptime let a = id(x);\n\
         \x20   id(comptime id(y))\n\
         }\n\
         function main() ~> I32 { 0 }",
    );
    assert_eq!(analyzed.codes(), ["E0054", "E0054"]);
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
                (3, 25),
                vec![((3, 5), "compile-time context starts here".to_owned())]
            ),
            (
                (4, 20),
                vec![((4, 8), "compile-time context starts here".to_owned())]
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_comptime_let_starts_the_context_of_a_nested_comptime() {
    // A `comptime` nested in the initializer of a `comptime let` (`E0037`) does not start the
    // context: the secondary label of `E0054` is on the `comptime let` at 2:5, as for `E0037`.
    for (body, primary) in [
        ("comptime let y = comptime x;", (2, 31)),
        ("comptime let y = unsafe { comptime x };", (2, 40)),
    ] {
        let analyzed = Analyzed::parse_allowing_syntax_errors(
            "parameters.bs",
            &format!(
                "function f(x: I32) ~> I32 {{\n    {body}\n    0\n}}\nfunction main() ~> I32 {{ 0 }}"
            ),
        );
        assert_eq!(analyzed.codes(), ["E0037", "E0054"], "{body}");
        let diagnostics = analyzed.db.diagnostics().unwrap();
        let start = ((2, 5), "compile-time context starts here".to_owned());
        assert_eq!(
            analyzed.labels(&diagnostics[1]),
            (primary, vec![start]),
            "{body}"
        );
        assert_eq!(
            analyzed.position(diagnostics[0].secondary_labels()[0].span()),
            (2, 5),
            "{body}"
        );
    }
}

#[test]
fn wrong_argument_counts_are_e0010_only() {
    // Owner preference on #252: no `E0012` for the arguments of a call with the wrong count.
    let analyzed = Analyzed::new(
        "function pick(first: I32, second: I32) ~> I32 { second }\n\
         function one(x: I32) ~> I32 { x }\n\
         function main() ~> I32 {\n\
         \x20   pick(unit);\n\
         \x20   one();\n\
         \x20   one(1, unit);\n\
         \x20   pick(1, 2, 3)\n\
         }",
    );
    assert_eq!(analyzed.codes(), ["E0010", "E0010", "E0010", "E0010"]);
    let messages: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.message(),
                diagnostic.primary_label().unwrap().message().unwrap(),
                analyzed.labels(diagnostic),
            )
        })
        .collect();
    let defined = |line| vec![((line, 10), "function defined here".to_owned())];
    assert_eq!(
        messages,
        [
            (
                "function `pick` takes 2 arguments but 1 argument was supplied",
                "expected 2 arguments",
                ((4, 9), defined(1))
            ),
            (
                "function `one` takes 1 argument but 0 arguments were supplied",
                "expected 1 argument",
                ((5, 8), defined(2))
            ),
            (
                "function `one` takes 1 argument but 2 arguments were supplied",
                "expected 1 argument",
                ((6, 8), defined(2))
            ),
            (
                "function `pick` takes 2 arguments but 3 arguments were supplied",
                "expected 2 arguments",
                ((7, 9), defined(1))
            ),
        ]
    );
    // A malformed argument list is a syntax error only: its number of arguments may be wrong.
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "parameters.bs",
        "function pick(first: I32, second: I32) ~> I32 { second }\n\
         function main() ~> I32 { pick(1,, unit) }",
    );
    assert_eq!(analyzed.codes(), ["E0021"]);
    // The arguments' own errors are still reported.
    let analyzed = Analyzed::new(
        "function pick(first: I32, second: I32) ~> I32 { second }\n\
         function main() ~> I32 { pick(missing) }",
    );
    assert_eq!(analyzed.codes(), ["E0010", "E0005"]);
}

#[test]
fn arguments_of_the_wrong_type_are_e0012() {
    let analyzed = Analyzed::new(
        "function pick(first: I32, second: I32) ~> I32 { second }\n\
         function main() ~> I32 { pick(unit, main) }",
    );
    assert_eq!(analyzed.codes(), ["E0012", "E0012"]);
    let labels: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| (diagnostic.message(), analyzed.labels(diagnostic)))
        .collect();
    assert_eq!(
        labels,
        [
            (
                "mismatched types: expected `I32`, found `Unit`",
                (
                    (2, 31),
                    vec![((1, 22), "parameter declared here".to_owned())]
                )
            ),
            (
                "mismatched types: expected `I32`, found function `main`",
                (
                    (2, 37),
                    vec![((1, 35), "parameter declared here".to_owned())]
                )
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn erroneous_types_cause_no_further_diagnostics() {
    // A parameter with an erroneous type is in scope with the error type: neither its uses nor the
    // arguments passed to it are reported again, and neither is the argument of the error type.
    let analyzed = Analyzed::new(
        "function f(x: Bogus, y: I32) ~> I32 { x; x() }\n\
         function main() ~> I32 { f(unit, missing) }",
    );
    assert_eq!(analyzed.codes(), ["E0006", "E0005"]);
    // The caller of a function whose signature has errors has no BIR, without a diagnostic of
    // its own.
    let analyzed =
        Analyzed::new("function f(x: Bogus) ~> I32 { 0 }\nfunction main() ~> I32 { f(1) }");
    assert_eq!(analyzed.codes(), ["E0006"]);
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    assert_eq!(analyzed.interpret_main(), Err(InterpretError::NotPerformed));
}

#[test]
fn the_call_help_of_e0012_is_given_only_without_parameters() {
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\n\
         function id(x: I32) ~> I32 { x }\n\
         function f() ~> I32 { answer }\n\
         function g() ~> I32 { id }\n\
         function main() ~> I32 { 0 }",
    );
    let helps: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::help)
        .collect();
    assert_eq!(
        helps,
        [&["call the function: `answer()`".to_owned()][..], &[]]
    );
}

#[test]
fn calls_of_functions_with_token_sequence_parameters_at_runtime_are_e0048() {
    let analyzed = Analyzed::new(
        "function make(t: TokenSequence) ~> I32 { 0 }\n\
         function count(t: TokenSequence) ~> TokenSequence { t }\n\
         function main() ~> I32 {\n\
         \x20   count(`{ a }`);\n\
         \x20   make(`{ x }`)\n\
         }",
    );
    assert_eq!(analyzed.codes(), ["E0048", "E0048"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[1].message(),
        "`make` can only be called at compile time"
    );
    assert_eq!(analyzed.labels(&diagnostics[1]).0, (5, 5));
    assert_eq!(
        diagnostics[1].notes(),
        [
            "runtime call chain: main",
            "`make` has the parameter `t` of type `TokenSequence`, which exists only at compile \
             time"
        ]
    );
    assert_eq!(
        diagnostics[1].help(),
        [
            "call it from a compile-time block or a `comptime let` initializer, e.g. `comptime let \
          value = make(…);`"
        ]
    );
    assert_eq!(diagnostics[0].notes().len(), 3, "{:?}", diagnostics[0]);
    insta::assert_snapshot!(analyzed.rendered());
    // At compile time, such a function can be called.
    let analyzed = Analyzed::new(
        "function make(t: TokenSequence) ~> I32 { 7 }\n\
         function main() ~> I32 {\n\
         \x20   comptime let seven = make(`{ x }`);\n\
         \x20   comptime make(`{ y }`)\n\
         }",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(7)));
}

#[test]
fn the_intrinsic_help_of_e0048_names_the_function_only_without_parameters() {
    let analyzed = Analyzed::new(
        "function port(p: I32) ~> I32 { read_env(`{ PORT }`) }\n\
         function main() ~> I32 { port(1) }",
    );
    assert_eq!(analyzed.codes(), ["E0048"]);
    assert_eq!(
        analyzed.single().help(),
        [
            "call it from a compile-time block or a `comptime` expression, e.g. `comptime \
          read_env(`{ PORT }`)`"
        ]
    );
}

#[test]
fn functions_with_parameters_run_at_runtime_and_at_compile_time() {
    let analyzed = Analyzed::new(PICK);
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(42)));
    // The binding's site is evaluated once, by calling `pick` with 1 and 42.
    let Some(Definition::Function(main)) = analyzed.db.lookup("main").unwrap() else {
        panic!("no `main`");
    };
    let units = analyzed.db.evaluation_units().unwrap();
    assert_eq!(units.len(), 2);
    let body = analyzed
        .db
        .program()
        .unwrap()
        .function(main)
        .unwrap()
        .body();
    let statement = analyzed
        .db
        .program()
        .unwrap()
        .block(body)
        .unwrap()
        .statements()[0];
    assert_eq!(
        analyzed
            .db
            .comptime_value(EvaluationSite::Binding(statement))
            .unwrap(),
        Some(Ok(Value::I32(42)))
    );
}

#[test]
fn a_function_with_parameters_is_no_entry_of_a_run() {
    let analyzed = Analyzed::new(PICK);
    let Some(Definition::Function(pick)) = analyzed.db.lookup("pick").unwrap() else {
        panic!("no `pick`");
    };
    assert_eq!(
        analyzed.db.interpret(pick).unwrap(),
        Err(InterpretError::NotPerformed)
    );
    // A unit parameter is a parameter too.
    let analyzed =
        Analyzed::new("function f(u: Unit) ~> I32 { 1 }\nfunction main() ~> I32 { f(unit) }");
    let Some(Definition::Function(f)) = analyzed.db.lookup("f").unwrap() else {
        panic!("no `f`");
    };
    assert_eq!(
        analyzed.db.interpret(f).unwrap(),
        Err(InterpretError::NotPerformed)
    );
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(1)));
}

#[test]
fn arguments_are_evaluated_from_left_to_right_before_the_call() {
    // Each argument that is a call runs before the next argument and before the call (the order
    // of the blocks is checked by the BIR snapshot `parameters_dump`); here the values are.
    let analyzed = Analyzed::new(
        "function sub(a: I32, b: I32) ~> I32 { b }\n\
         function first() ~> I32 { 1 }\n\
         function second() ~> I32 { 2 }\n\
         function main() ~> I32 { sub(comptime sub(first(), second()), sub(second(), 40)) }",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.interpret_main(), Ok(Value::I32(40)));
}
