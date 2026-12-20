//! Tests of the unit type and of expression statements at the level of the
//! [`Database`] (decision record 0013-compile-time-blocks, §3, §4 and §7):
//! their types, their compile-time evaluation and interpretation, the BIR
//! of the evaluation units, and every semantic diagnostic that the record
//! adds or changes, with codes, messages and label positions. ASTs are
//! built by parsing and lowering source text.
#![cfg(test)]

use backseat_ast::{ExprId, FunctionId, Stmt, StmtId, lower};
use backseat_base::{SourceMap, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::{CheckedBir, Database, Definition, EvaluationSite, Type, Value};

/// A parsed and lowered file with its database.
struct Analyzed {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The database whose input is the file's AST.
    db: Database,
}

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a
    /// new database.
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

    /// The expression of the statement `statement`.
    fn expr(&self, statement: StmtId) -> ExprId {
        self.db.ast().stmt(statement).map(Stmt::expr).unwrap()
    }

    /// The types of the expressions of the statements of `name`.
    fn statement_types(&self, name: &str) -> Vec<Type> {
        self.statements(name)
            .into_iter()
            .map(|statement| self.db.type_of(self.expr(statement)).unwrap().unwrap())
            .collect()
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

    /// The position and source text of the primary label of `diagnostic`.
    fn primary(&self, diagnostic: &Diagnostic) -> ((u32, u32), &str) {
        let span = diagnostic.primary_label().unwrap().span();
        (self.position(span), self.sources.resolve(span).unwrap())
    }

    /// The position, source text and message of each secondary label of
    /// `diagnostic`.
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

/// A unit function `emit` whose body is an expression statement, called at
/// compile time by a `comptime let` and by a function that a transfer
/// evaluates, and at runtime.
const COMPILE_TIME_UNIT: &str = "\
function emit() ~> Unit {
    answer();
}

function answer() ~> I32 {
    42
}

function after_emit() ~> I32 {
    emit();
    7
}

function main() ~> I32 {
    comptime let done = emit();
    emit();
    comptime after_emit()
}
";

#[test]
fn a_unit_function_called_at_compile_time() {
    let analyzed = Analyzed::error_free(COMPILE_TIME_UNIT);
    let db = &analyzed.db;
    let [binding, statement] = analyzed.statements("main")[..] else {
        panic!("`main` should have two statements");
    };
    // A `comptime let` may bind the unit value.
    assert_eq!(
        db.comptime_value(EvaluationSite::Binding(binding)),
        Ok(Some(Ok(Value::Unit)))
    );
    // The statement `emit();` runs at runtime and is not evaluated.
    assert_eq!(
        db.comptime_value(EvaluationSite::Transfer(analyzed.expr(statement))),
        Ok(None)
    );
    let tail = db
        .ast()
        .block(db.ast().function(analyzed.function("main")).unwrap().body())
        .unwrap()
        .tail()
        .unwrap();
    assert_eq!(
        db.comptime_value(EvaluationSite::Transfer(tail)),
        Ok(Some(Ok(Value::I32(7))))
    );
    // The evaluation unit of the binding returns `Unit`.
    let dumps: Vec<_> = db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.dump())
        .collect();
    assert_eq!(
        dumps,
        [
            "\
function comptime@15:5() ~> Unit {
    local %0: Unit // return place
    bb0:
        %0 = call const fn0() on_return bb1
    bb1:
        return
}
",
            "\
function comptime@17:5() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = call const fn2() on_return bb1
    bb1:
        return
}
"
        ]
    );
    // The interpreter runs unit functions like any other.
    assert_eq!(db.interpret(analyzed.function("emit")), Ok(Ok(Value::Unit)));
    assert_eq!(
        db.interpret(analyzed.function("main")),
        Ok(Ok(Value::I32(7)))
    );
    assert!(matches!(db.bir().unwrap(), CheckedBir::Built(_)));
}

#[test]
fn expression_statements_may_have_any_type() {
    let analyzed = Analyzed::error_free(
        "function nothing() ~> Unit { }\n\
         function answer() ~> I32 { 42 }\n\
         function main() ~> I32 {\n\
             answer(); nothing(); 42; answer; unit; comptime answer();\n\
             comptime let value = 1;\n\
             comptime value;\n\
             0\n\
         }\n",
    );
    assert_eq!(
        analyzed.statement_types("main"),
        [
            Type::I32,
            Type::Unit,
            Type::I32,
            Type::Function(analyzed.function("answer")),
            Type::Unit,
            Type::I32,
            Type::I32,
            Type::I32,
        ]
    );
    // The statements are executed for their effects; their values are
    // discarded.
    assert_eq!(
        analyzed.db.interpret(analyzed.function("main")),
        Ok(Ok(Value::I32(0)))
    );
}

#[test]
fn the_type_of_a_body_is_its_tail_or_unit() {
    let analyzed = Analyzed::error_free(
        "function empty() ~> Unit { }\n\
         function explicit() ~> Unit { unit }\n\
         function call() ~> Unit { empty() }\n\
         function statements() ~> Unit { empty(); 42; }\n\
         function main() ~> I32 { 0 }\n",
    );
    for name in ["empty", "explicit", "call", "statements"] {
        assert_eq!(
            analyzed.db.interpret(analyzed.function(name)),
            Ok(Ok(Value::Unit)),
            "{name}"
        );
    }
}

#[test]
fn expressions_in_statements_are_checked_like_tail_expressions() {
    for (body, code) in [
        ("missing(); 0", "E0005"),
        ("I32; 0", "E0008"),
        ("0x8000_0000; 0", "E0009"),
        ("main(1); 0", "E0010"),
        ("42(); 0", "E0011"),
        ("comptime let x = 1; x; 0", "E0038"),
        ("comptime main; 0", "E0039"),
    ] {
        let analyzed = Analyzed::new(&format!("function main() ~> I32 {{ {body} }}"));
        assert_eq!(analyzed.codes(), [code], "{body}");
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors, "{body}");
    }
}

#[test]
fn main_returning_unit_is_rejected() {
    let analyzed = Analyzed::new("function main() ~> Unit { }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0003");
    assert_eq!(diagnostic.message(), "`main` must return `I32`");
    assert_eq!(analyzed.primary(diagnostic), ((1, 20), "Unit"));
    // `main` has an error of its own, so it is not interpreted.
    assert!(
        analyzed
            .db
            .interpret(analyzed.function("main"))
            .unwrap()
            .is_err()
    );
}

#[test]
fn unit_as_a_value_is_a_type_used_as_a_value() {
    let analyzed = Analyzed::new("function f() ~> Unit { Unit }\nfunction main() ~> I32 { 0 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0008");
    assert_eq!(diagnostic.message(), "`Unit` is a type, not a value");
    assert_eq!(analyzed.primary(diagnostic), ((1, 24), "Unit"));
    assert_eq!(diagnostic.help(), ["the unit value is written `unit`"]);

    // The help is specific to `Unit`.
    let analyzed = Analyzed::new("function main() ~> I32 { I32 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0008");
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn calling_the_unit_value_is_not_callable() {
    let analyzed = Analyzed::new("function main() ~> I32 { unit(); 0 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0011");
    assert_eq!(
        diagnostic.message(),
        "`unit` of type `Unit` is not callable"
    );
    assert_eq!(analyzed.primary(diagnostic), ((1, 26), "unit"));
}

#[test]
fn unit_and_other_types_mismatch() {
    let analyzed = Analyzed::new("function f() ~> Unit { 42 }\nfunction main() ~> I32 { 0 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0012");
    assert_eq!(
        diagnostic.message(),
        "mismatched types: expected `Unit`, found `I32`"
    );
    assert_eq!(analyzed.primary(diagnostic), ((1, 24), "42"));

    let analyzed =
        Analyzed::new("function nothing() ~> Unit { }\nfunction main() ~> I32 { nothing() }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0012");
    assert_eq!(
        diagnostic.message(),
        "mismatched types: expected `I32`, found `Unit`"
    );
    assert_eq!(analyzed.primary(diagnostic), ((2, 26), "nothing()"));
}

#[test]
fn a_missing_tail_expression_points_to_a_removable_semicolon() {
    let analyzed = Analyzed::new("function main() ~> I32 { 42; }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0013");
    assert_eq!(
        diagnostic.message(),
        "missing tail expression: function `main` must return a value of type `I32`"
    );
    assert_eq!(analyzed.primary(diagnostic), ((1, 30), "}"));
    assert_eq!(
        analyzed.secondary(diagnostic),
        [
            ((1, 20), "I32", "return type declared here".to_owned()),
            (
                (1, 28),
                ";",
                "remove this `;` to return the value".to_owned()
            ),
        ]
    );
}

#[test]
fn only_a_last_statement_of_the_return_type_gets_the_semicolon_label() {
    for body in [
        // A statement of another type.
        "unit;",
        // The statement of the return type is not the last one.
        "42; unit;",
        // A binding is not an expression statement.
        "comptime let x = 42;",
        // A statement with the error type.
        "missing();",
    ] {
        let analyzed = Analyzed::new(&format!("function main() ~> I32 {{ {body} }}"));
        let diagnostic = analyzed
            .db
            .diagnostics()
            .unwrap()
            .iter()
            .find(|diagnostic| diagnostic.code().unwrap().as_str() == "E0013")
            .unwrap();
        assert_eq!(
            analyzed.secondary(diagnostic),
            [((1, 20), "I32", "return type declared here".to_owned())],
            "{body}"
        );
    }
}

#[test]
fn a_unit_function_without_a_tail_expression_is_valid() {
    // E0013 is reported only for functions that do not return `Unit`.
    Analyzed::error_free("function f() ~> Unit { 42; }\nfunction main() ~> I32 { 0 }");
}

#[test]
fn transferring_a_unit_value_is_rejected() {
    let analyzed =
        Analyzed::new("function emit() ~> Unit { }\nfunction main() ~> I32 { comptime emit(); 0 }");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0039");
    assert_eq!(
        diagnostic.message(),
        "cannot transfer a value of type `Unit` to runtime"
    );
    assert_eq!(analyzed.primary(diagnostic), ((2, 26), "comptime emit()"));
    assert_eq!(
        diagnostic.notes(),
        ["only values of type `I32` can be transferred to runtime"]
    );

    // A binding of the unit value cannot be transferred either.
    let analyzed = Analyzed::new(
        "function emit() ~> Unit { }\n\
         function main() ~> I32 { comptime let done = emit(); comptime done }",
    );
    assert_eq!(analyzed.codes(), ["E0039"]);
}

#[test]
fn a_function_named_unit_shadows_the_unit_type() {
    let analyzed = Analyzed::new(
        "function Unit() ~> I32 { 1 }\nfunction f() ~> Unit { }\nfunction main() ~> I32 { 0 }",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0007");
    assert_eq!(diagnostic.message(), "`Unit` is not a type");
    assert_eq!(analyzed.primary(diagnostic), ((2, 17), "Unit"));
    assert_eq!(
        diagnostic.notes(),
        ["the function `Unit` shadows the built-in type `Unit`"]
    );
}

#[test]
fn a_unit_type_resolves_to_the_built_in_type() {
    let analyzed = Analyzed::error_free("function f() ~> Unit { }\nfunction main() ~> I32 { 0 }");
    let signature = analyzed
        .db
        .function_signature(analyzed.function("f"))
        .unwrap()
        .unwrap();
    assert_eq!(signature.return_type(), &Type::Unit);
    assert_eq!(
        analyzed.db.lookup("Unit").unwrap(),
        Some(Definition::BuiltinType(Type::Unit))
    );
}
