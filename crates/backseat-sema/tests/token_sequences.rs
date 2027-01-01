//! Tests of token sequences at the level of the [`Database`] (decision record
//! 0016-token-sequences-and-inject, §2): the type `TokenSequence` of the built-in scope,
//! the type of literals, their handles and compile-time values, every use that the record
//! rejects, with codes, messages and labels, and the runtime call graph of `E0048`
//! (decision record 0015-capability-gate, §5). ASTs are built by parsing and lowering source
//! text.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{Expr, ExprId, FunctionId, Stmt, StmtId, lower};
use backseat_base::{SourceMap, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::{
    CheckedBir, CheckedFunctionBir, Database, Definition, EvaluationSite, Type, Value,
};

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
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        Self { sources, db }
    }

    /// Analyzes `text`, which must have no diagnostics at all.
    fn error_free(text: &str) -> Self {
        let analyzed = Self::new(text);
        assert_eq!(analyzed.db.diagnostics().unwrap(), [], "{text}");
        analyzed
    }

    /// The function named `name`.
    fn function(&self, name: &str) -> FunctionId {
        let Some(Definition::Function(function)) = self.db.lookup(name).unwrap() else {
            panic!("no function `{name}`");
        };
        function
    }

    /// The statements of the body of the function `name`.
    fn statements(&self, name: &str) -> Vec<StmtId> {
        let function = self.db.ast().function(self.function(name)).unwrap();
        self.db
            .ast()
            .block(function.body())
            .unwrap()
            .statements()
            .to_vec()
    }

    /// The tail expression of the function `name`.
    fn tail(&self, name: &str) -> ExprId {
        let function = self.db.ast().function(self.function(name)).unwrap();
        self.db
            .ast()
            .block(function.body())
            .unwrap()
            .tail()
            .unwrap()
    }

    /// The expression of the statement `statement`.
    fn expr(&self, statement: StmtId) -> ExprId {
        self.db.ast().stmt(statement).map(Stmt::expr).unwrap()
    }

    /// The source text of the expression `expr`.
    fn text(&self, expr: ExprId) -> &str {
        let span = self.db.ast().provenance(expr).unwrap().span().unwrap();
        self.sources.resolve(span).unwrap()
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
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

    /// The one-based line and column at which `span` starts.
    fn position(&self, span: Span) -> (u32, u32) {
        let line_col = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        (line_col.line() + 1, line_col.column() + 1)
    }

    /// The position, source text and message of the primary label of `diagnostic`.
    fn primary(&self, diagnostic: &Diagnostic) -> ((u32, u32), &str, String) {
        let label = diagnostic.primary_label().unwrap();
        (
            self.position(label.span()),
            self.sources.resolve(label.span()).unwrap(),
            label.message().unwrap_or_default().to_owned(),
        )
    }

    /// The position, source text and message of each secondary label of `diagnostic`.
    fn secondary(&self, diagnostic: &Diagnostic) -> Vec<((u32, u32), &str, String)> {
        diagnostic
            .secondary_labels()
            .iter()
            .map(|label| {
                (
                    self.position(label.span()),
                    self.sources.resolve(label.span()).unwrap(),
                    label.message().to_owned(),
                )
            })
            .collect()
    }
}

// --- Types and values ----------------------------------------------------------------------

#[test]
fn token_sequence_is_a_built_in_type() {
    let analyzed = Analyzed::error_free(
        "function make() ~> TokenSequence { `{ x }` }\nfunction main() ~> I32 { 0 }",
    );
    let db = &analyzed.db;
    assert_eq!(
        db.lookup("TokenSequence").unwrap(),
        Some(Definition::BuiltinType(Type::TokenSequence))
    );
    let make = analyzed.function("make");
    assert_eq!(
        db.function_signature(make).unwrap().unwrap().return_type(),
        &Type::TokenSequence
    );
    assert_eq!(
        db.type_of(analyzed.tail("make")).unwrap(),
        Some(Type::TokenSequence)
    );
}

#[test]
fn a_function_named_token_sequence_shadows_the_type() {
    // The function returns `Type`, so its uppercase name follows the naming convention (`E0055`).
    let analyzed = Analyzed::new(
        "function TokenSequence() ~> Type { I32 }\n\
         function make() ~> TokenSequence { `{ x }` }\n\
         function main() ~> I32 { 0 }",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0007");
    assert_eq!(
        diagnostic.message(),
        "expected a type, found function `TokenSequence`"
    );
    assert_eq!(
        diagnostic.notes(),
        ["the function `TokenSequence` shadows the built-in type `TokenSequence`"]
    );
}

#[test]
fn literals_have_the_type_token_sequence_in_every_position() {
    // A literal may appear wherever an expression may (decision 0016 §1): as a statement, a
    // tail, an initializer and the operand of `comptime`.
    let analyzed = Analyzed::new(
        "function f() ~> TokenSequence {\n    `{ a }`;\n    comptime let t = `{ b }`;\n    `{ c }`\n}\n",
    );
    let statements = analyzed.statements("f");
    assert_eq!(
        analyzed.db.type_of(analyzed.expr(statements[0])).unwrap(),
        Some(Type::TokenSequence)
    );
    assert_eq!(
        analyzed.db.type_of(analyzed.expr(statements[1])).unwrap(),
        Some(Type::TokenSequence)
    );
    assert_eq!(
        analyzed.db.type_of(analyzed.tail("f")).unwrap(),
        Some(Type::TokenSequence)
    );
}

/// Helpers that create and pass on token sequences, used only by compile-time code.
const COMPILE_TIME_HELPERS: &str = "\
function make() ~> TokenSequence {
    `{ function answer() ~> I32 { 42 } }`
}

function again() ~> TokenSequence {
    make()
}

function main() ~> I32 {
    comptime let tokens = again();
    comptime let copy = tokens;
    0
}
";

#[test]
fn a_literal_evaluates_to_a_handle_that_sema_resolves_to_the_literal() {
    let analyzed = Analyzed::error_free(COMPILE_TIME_HELPERS);
    let db = &analyzed.db;
    let statements = analyzed.statements("main");
    let value = db
        .comptime_value(EvaluationSite::Binding(statements[0]))
        .unwrap()
        .unwrap()
        .unwrap();
    let Value::TokenSequence(handle) = value else {
        panic!("expected a token sequence, found {value:?}");
    };
    let literal = db.token_sequence(handle).unwrap().unwrap();
    assert!(matches!(
        db.ast().expr(literal),
        Some(Expr::TokenSequence(_))
    ));
    assert_eq!(literal, analyzed.tail("make"));
    assert_eq!(
        analyzed.text(literal),
        "`{ function answer() ~> I32 { 42 } }`"
    );
    // The binding holds the same handle: a literal denotes one sequence.
    assert_eq!(
        db.comptime_value(EvaluationSite::Binding(statements[1])),
        Ok(Some(Ok(value)))
    );
    // Interpreting the helpers gives the handle too.
    assert_eq!(db.interpret(analyzed.function("make")), Ok(Ok(value)));
    assert_eq!(db.interpret(analyzed.function("again")), Ok(Ok(value)));
}

#[test]
fn helpers_that_only_compile_time_code_calls_are_built_but_not_lowered() {
    let analyzed = Analyzed::error_free(COMPILE_TIME_HELPERS);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should be built");
    };
    // Only `main` is reached at runtime (decision 0033-core-library-and-prelude, §14); the
    // helpers have checked BIR, which the compile-time evaluations called.
    assert_eq!(program.functions().count(), 1);
    let called: Vec<String> = analyzed
        .db
        .functions_called_at_compile_time()
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|(_, function)| function.name().to_owned())
        .collect();
    assert_eq!(called, ["make", "again"]);
}

#[test]
fn each_literal_has_its_own_handle_in_source_order() {
    let analyzed = Analyzed::error_free(
        "function a() ~> TokenSequence { `{ x }` }\n\
         function b() ~> TokenSequence { `{ x }` }\n\
         function main() ~> I32 {\n    comptime let first = a();\n    comptime let second = b();\n    0\n}",
    );
    let statements = analyzed.statements("main");
    let value = |index: usize| {
        analyzed
            .db
            .comptime_value(EvaluationSite::Binding(statements[index]))
            .unwrap()
            .unwrap()
            .unwrap()
    };
    let (Value::TokenSequence(first), Value::TokenSequence(second)) = (value(0), value(1)) else {
        panic!("expected token sequences");
    };
    // Equal texts, different literals.
    assert_eq!((first.index(), second.index()), (0, 1));
    assert_eq!(
        analyzed.db.token_sequence(first).unwrap(),
        Some(analyzed.tail("a"))
    );
    assert_eq!(
        analyzed.db.token_sequence(second).unwrap(),
        Some(analyzed.tail("b"))
    );
}

// --- Rejected uses -------------------------------------------------------------------------

#[test]
fn the_type_is_a_type_value_only_at_compile_time() {
    // A type name used as an expression is a value of type `Type` (decision
    // 0020-classes-and-type-values, §6), which exists only at compile time.
    let analyzed = Analyzed::new("function main() ~> I32 { TokenSequence; 0 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(
        diagnostic.message(),
        "a type can only be used as a value at compile time"
    );
    assert_eq!(
        diagnostic.help(),
        ["a type can be used in a type position or inside `comptime`"]
    );
}

#[test]
fn a_token_sequence_is_not_an_i32_and_vice_versa() {
    let analyzed = Analyzed::new(
        "function f() ~> I32 { `{ x }` }\nfunction g() ~> TokenSequence { 1 }\nfunction main() ~> I32 { 0 }",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0012", "E0012"]);
    assert_eq!(
        diagnostics[0].message(),
        "mismatched types: expected `I32`, found `TokenSequence`"
    );
    assert_eq!(
        analyzed.primary(&diagnostics[0]),
        (
            (1, 23),
            "`{ x }`",
            "expected `I32`, found `TokenSequence`".to_owned()
        )
    );
    assert_eq!(
        diagnostics[1].message(),
        "mismatched types: expected `TokenSequence`, found `I32`"
    );
}

#[test]
fn a_token_sequence_is_not_callable() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    comptime let t = `{ x }`;\n    comptime t()\n}",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0011");
    assert_eq!(
        diagnostic.message(),
        "`t` of type `TokenSequence` is not callable"
    );
}

#[test]
fn transferring_a_token_sequence_to_runtime_is_rejected() {
    // Decision 0016 §10: `E0039` on the `comptime` expression.
    let analyzed = Analyzed::new(
        "function make() ~> TokenSequence { `{ x }` }\n\
         function main() ~> I32 {\n    comptime make();\n    comptime `{ y }`;\n    0\n}",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0039", "E0039"]);
    for (diagnostic, (position, text)) in diagnostics
        .iter()
        .zip([((3, 5), "comptime make()"), ((4, 5), "comptime `{ y }`")])
    {
        assert_eq!(
            diagnostic.message(),
            "cannot transfer a value of type `TokenSequence` to runtime"
        );
        assert_eq!(
            analyzed.primary(diagnostic),
            (position, text, "evaluated at compile time".to_owned())
        );
        assert_eq!(
            diagnostic.notes(),
            ["only values of type `I32` can be transferred to runtime"]
        );
    }
}

#[test]
fn a_binding_of_a_token_sequence_cannot_be_used_at_runtime() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    comptime let tokens = `{ x }`;\n    tokens;\n    0\n}",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0038");
}

#[test]
fn main_cannot_return_a_token_sequence() {
    // `main` is reachable at runtime, so its literal is `E0048` as well.
    let analyzed = Analyzed::new("function main() ~> TokenSequence { `{ x }` }");
    assert_eq!(analyzed.codes(), ["E0003", "E0048"]);
    assert_eq!(
        analyzed.db.diagnostics().unwrap()[0].message(),
        "`main` must return `I32`"
    );
}

// --- E0048 ---------------------------------------------------------------------------------

/// The reference program "Runtime use" of decision 0016.
const RUNTIME_USE: &str = "\
function make() ~> TokenSequence {
    `{ function answer() ~> I32 { 42 } }`
}

function main() ~> I32 {
    make();
    0
}
";

#[test]
fn calling_a_compile_time_only_function_at_runtime_is_rejected() {
    let analyzed = Analyzed::new(RUNTIME_USE);
    // The graph does not continue into `make`, so its literal is not reported again.
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(
        diagnostic.message(),
        "`make` can only be called at compile time"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ((6, 5), "make()", "called at runtime here".to_owned())
    );
    assert_eq!(analyzed.secondary(diagnostic), []);
    assert_eq!(
        diagnostic.notes(),
        [
            "runtime call chain: main",
            "`make` returns a `TokenSequence`, which exists only at compile time",
        ]
    );
    assert_eq!(
        diagnostic.help(),
        [
            "call it from a compile-time block or a `comptime let` initializer, \
             e.g. `comptime let tokens = make();`"
        ]
    );
}

#[test]
fn a_runtime_use_is_not_an_error_of_its_function() {
    // `E0048` makes the file erroneous, but `main` keeps its BIR, so compile-time code could
    // still call it (decision 0015 §5).
    let analyzed = Analyzed::new(RUNTIME_USE);
    let db = &analyzed.db;
    assert!(db.has_errors().unwrap());
    assert_eq!(db.bir().unwrap(), CheckedBir::HasErrors);
    assert!(matches!(
        db.function_bir(analyzed.function("main")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    // The interpreter runs it: the token sequence is created and discarded.
    assert_eq!(
        db.interpret(analyzed.function("main")),
        Ok(Ok(Value::I32(0)))
    );
}

#[test]
fn creating_a_token_sequence_at_runtime_is_rejected() {
    let analyzed = Analyzed::new("function main() ~> I32 {\n    `{ x }`;\n    0\n}");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(
        diagnostic.message(),
        "a token sequence can only be created at compile time"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ((2, 5), "`{ x }`", "created at runtime here".to_owned())
    );
    assert_eq!(diagnostic.notes(), ["runtime call chain: main"]);
    assert_eq!(
        diagnostic.help(),
        ["create it in a function that only compile-time code calls"]
    );
}

#[test]
fn runtime_uses_are_labeled_with_the_shortest_runtime_chain() {
    // `main → middle → emit` is shorter than `main → long → longer → emit`; the literal in
    // `emit` is reported once, with one label per call of the chain, innermost first.
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    long();\n    middle();\n    0\n}\n\
         function long() ~> Unit { longer(); }\n\
         function longer() ~> Unit { emit(); }\n\
         function middle() ~> Unit { emit(); }\n\
         function emit() ~> Unit { `{ x }`; }\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(analyzed.primary(diagnostic).0, (9, 27));
    assert_eq!(
        analyzed.secondary(diagnostic),
        [
            (
                (8, 29),
                "emit()",
                "`emit` is called at runtime here".to_owned()
            ),
            (
                (3, 5),
                "middle()",
                "`middle` is called at runtime here".to_owned()
            ),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        ["runtime call chain: main → middle → emit"]
    );
}

#[test]
fn functions_of_one_level_are_searched_in_declaration_order() {
    // `x` and `y` are on the same level (breadth-first, decision 0015 §5); `y` is declared
    // first, so it reaches `emit` first, although `main` calls `x` first.
    let analyzed = Analyzed::new(
        "function y() ~> Unit { emit(); }\n\
         function x() ~> Unit { emit(); }\n\
         function emit() ~> Unit { `{ x }`; }\n\
         function main() ~> I32 {\n    x();\n    y();\n    0\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.notes(), ["runtime call chain: main → y → emit"]);
}

#[test]
fn long_chains_show_eight_labels_and_a_shortened_note() {
    let mut text = String::from("function main() ~> I32 {\n    f1();\n    0\n}\n");
    for index in 1..10 {
        writeln!(text, "function f{index}() ~> Unit {{ f{}(); }}", index + 1).unwrap();
    }
    text.push_str("function f10() ~> Unit { `{ x }`; }\n");
    let analyzed = Analyzed::new(&text);
    let diagnostic = analyzed.single_diagnostic();
    let labels = analyzed.secondary(diagnostic);
    assert_eq!(labels.len(), 8);
    assert_eq!(labels[0].2, "`f10` is called at runtime here");
    assert_eq!(labels[7].2, "`f3` is called at runtime here");
    assert_eq!(
        diagnostic.notes(),
        ["runtime call chain: main → f1 → f2 → … → f10"]
    );
}

#[test]
fn compile_time_contexts_and_unreachable_functions_are_not_runtime() {
    // `make` and `unused` are never called at runtime; the uses in `main` are all in
    // compile-time contexts, and `helper` is called only at compile time.
    Analyzed::error_free(
        "function make() ~> TokenSequence { `{ x }` }\n\
         function unused() ~> Unit { make(); `{ y }`; }\n\
         function helper() ~> I32 { `{ z }`; make(); 1 }\n\
         function main() ~> I32 {\n    comptime let t = make();\n    comptime let u = `{ w }`;\n    comptime helper()\n}\n",
    );
}

#[test]
fn operations_in_the_arguments_of_a_reported_operation_are_not_reported() {
    // `make(`{ x }`, inner())` is one `E0048` (and an argument count error); neither the
    // literal nor `inner`, which is not reached through it, is reported.
    let analyzed = Analyzed::new(
        "function make() ~> TokenSequence { `{ x }` }\n\
         function inner() ~> Unit { `{ y }`; }\n\
         function main() ~> I32 {\n    make(`{ z }`, inner());\n    0\n}\n",
    );
    assert_eq!(analyzed.codes(), ["E0048", "E0010"]);
}

#[test]
fn operations_in_the_arguments_of_runtime_calls_are_reported() {
    // The argument of `f(…)` is evaluated at runtime (and is an argument count error).
    let analyzed =
        Analyzed::new("function f() ~> I32 { 0 }\nfunction main() ~> I32 { f(`{ x }`) }\n");
    assert_eq!(analyzed.codes(), ["E0010", "E0048"]);
}

#[test]
fn each_runtime_use_is_reported_once() {
    // `emit` is called twice at runtime, but its operations are reported once each.
    let analyzed = Analyzed::new(
        "function make() ~> TokenSequence { `{ x }` }\n\
         function emit() ~> Unit { make(); `{ y }`; }\n\
         function main() ~> I32 {\n    emit();\n    emit();\n    0\n}\n",
    );
    assert_eq!(analyzed.codes(), ["E0048", "E0048"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.primary(&diagnostics[0]).1, "make()");
    assert_eq!(analyzed.primary(&diagnostics[1]).1, "`{ y }`");
}

#[test]
fn without_main_nothing_is_reachable_at_runtime() {
    let analyzed = Analyzed::new("function f() ~> Unit { `{ x }`; }\n");
    assert_eq!(analyzed.codes(), ["E0001"]);
}

#[test]
fn recursion_reaches_each_function_once() {
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    loop();\n    0\n}\n\
         function loop() ~> Unit {\n    loop();\n    main();\n    `{ x }`;\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.notes(), ["runtime call chain: main → loop"]);
}
