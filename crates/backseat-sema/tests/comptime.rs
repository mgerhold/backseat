//! Tests of the semantic analysis of compile-time code (decision
//! 0009-compile-time-expressions, §5–§8): body scopes with compile-time-only
//! bindings, shadowing, compile-time contexts, transfers to runtime, the
//! diagnostics `E0038`–`E0040`, and the internal "not supported yet" outcome
//! of BIR construction until compile-time evaluation exists (#134). ASTs are
//! built by parsing and lowering source text.
#![cfg(test)]

use backseat_ast::{BindingId, Block, Expr, ExprId, FunctionId, NodeId, Stmt, lower};
use backseat_base::{SourceMap, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_sema::{BirBuildError, CheckedBir, CheckedFunctionBir, Database, Definition, Type};

/// The first reference program of Milestone 2 (`comptime answer()`).
const COMPTIME_ANSWER: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer()\n}\n";

/// The second reference program of Milestone 2 (`comptime let`).
const COMPTIME_LET: &str = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n";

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

    /// Analyzes `body` as the body of `main`, on the line after a function
    /// `answer` that returns `I32`; `body` starts at line 2, column 5.
    fn main_body(body: &str) -> Self {
        Self::new(&format!(
            "function answer() ~> I32 {{ 42 }}\nfunction main() ~> I32 {{\n    {body}\n}}\n"
        ))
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

    /// The codes of the syntax diagnostics.
    fn syntax_codes(&self) -> Vec<&str> {
        self.db
            .syntax_diagnostics()
            .iter()
            .map(|diagnostic| code(diagnostic).unwrap())
            .collect()
    }

    /// The codes of all semantic diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.db
            .semantic_diagnostics()
            .iter()
            .map(|diagnostic| code(diagnostic).unwrap())
            .collect()
    }

    /// Asserts that the file has no diagnostics at all.
    fn assert_no_diagnostics(&self) {
        assert!(
            self.db.diagnostics().is_empty(),
            "{:#?}",
            self.db.diagnostics()
        );
    }

    /// Asserts that the only semantic diagnostic has the code `expected`
    /// and that there are no syntax diagnostics.
    fn assert_no_diagnostics_except(&self, expected: &str) {
        assert_eq!(self.syntax_codes(), Vec::<&str>::new());
        assert_eq!(self.codes(), [expected]);
    }

    /// The only semantic diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.semantic_diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The source text of the primary label of `diagnostic`.
    fn primary_text(&self, diagnostic: &Diagnostic) -> &str {
        self.text(diagnostic.primary_label().unwrap().span())
    }

    /// The position of the primary label of `diagnostic`.
    fn primary_position(&self, diagnostic: &Diagnostic) -> (u32, u32) {
        self.position(diagnostic.primary_label().unwrap().span())
    }

    /// The declared function with the given name.
    fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name) {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The body of the function `function`.
    fn body(&self, function: FunctionId) -> &Block {
        let ast = self.db.ast();
        ast.block(ast.function(function).unwrap().body()).unwrap()
    }

    /// The tail expression of `main`.
    fn tail(&self) -> ExprId {
        self.body(self.function("main")).tail().unwrap()
    }

    /// The binding and the initializer of the `index`-th statement of `main`.
    fn statement(&self, index: usize) -> (BindingId, ExprId) {
        let statement = self.body(self.function("main")).statements()[index];
        let Stmt::ComptimeLet {
            binding,
            initializer,
        } = self.db.ast().stmt(statement).unwrap();
        (*binding, *initializer)
    }

    /// The operand of the compile-time expression `expr`.
    fn operand(&self, expr: ExprId) -> ExprId {
        let Expr::Comptime { operand } = self.db.ast().expr(expr).unwrap() else {
            panic!("expected a compile-time expression");
        };
        *operand
    }

    /// The callee of the call `expr`.
    fn callee(&self, expr: ExprId) -> ExprId {
        let Expr::Call { callee, .. } = self.db.ast().expr(expr).unwrap() else {
            panic!("expected a call");
        };
        *callee
    }

    /// The source text of the node `node`.
    fn node_text(&self, node: NodeId) -> &str {
        self.text(self.db.ast().provenance(node).unwrap().span().unwrap())
    }
}

/// The code of `diagnostic`, if any.
fn code(diagnostic: &Diagnostic) -> Option<&str> {
    diagnostic.code().map(DiagnosticCode::as_str)
}

#[test]
fn the_reference_programs_check_without_diagnostics() {
    for text in [COMPTIME_ANSWER, COMPTIME_LET] {
        Analyzed::new(text).assert_no_diagnostics();
    }
}

#[test]
fn a_transfer_has_the_type_of_its_operand() {
    let analyzed = Analyzed::new(COMPTIME_ANSWER);
    let db = &analyzed.db;
    let tail = analyzed.tail();
    let call = analyzed.operand(tail);
    assert_eq!(db.type_of(tail), Some(Type::I32));
    assert_eq!(db.type_of(call), Some(Type::I32));
    assert_eq!(
        db.resolve_name(analyzed.callee(call)),
        Some(Definition::Function(analyzed.function("answer")))
    );
}

#[test]
fn a_binding_has_the_type_of_its_initializer_and_names_resolve_to_it() {
    let analyzed = Analyzed::new(COMPTIME_LET);
    let db = &analyzed.db;
    let (binding, initializer) = analyzed.statement(0);
    assert_eq!(analyzed.node_text(binding.into()), "value");
    assert_eq!(db.type_of(initializer), Some(Type::I32));
    let tail = analyzed.tail();
    let name = analyzed.operand(tail);
    assert_eq!(db.resolve_name(name), Some(Definition::Binding(binding)));
    assert_eq!(db.type_of(name), Some(Type::I32));
    assert_eq!(db.type_of(tail), Some(Type::I32));
    // The file's namespace has no bindings.
    assert_eq!(db.lookup("value"), None);
    assert!(!Definition::Binding(binding).is_type());
}

#[test]
fn a_binding_may_hold_a_function() {
    let analyzed = Analyzed::main_body("comptime let f = answer;\n    comptime f()");
    analyzed.assert_no_diagnostics_except("E0040");
    let (_, initializer) = analyzed.statement(0);
    assert_eq!(
        analyzed.db.type_of(initializer),
        Some(Type::Function(analyzed.function("answer")))
    );
    // Unused bindings of any type are valid.
    Analyzed::main_body("comptime let f = answer;\n    42").assert_no_diagnostics();
}

#[test]
fn runtime_use_of_a_binding_is_reported() {
    // The example of decision 0009, §7.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    value\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert_eq!(code(diagnostic), Some("E0038"));
    assert_eq!(
        diagnostic.message(),
        "`value` is a compile-time-only binding and cannot be used at runtime"
    );
    let primary = diagnostic.primary_label().unwrap();
    assert_eq!(analyzed.primary_text(diagnostic), "value");
    assert_eq!(analyzed.primary_position(diagnostic), (7, 5));
    assert_eq!(primary.message(), Some("used at runtime here"));
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label: {diagnostic:#?}");
    };
    assert_eq!(analyzed.text(secondary.span()), "value");
    assert_eq!(analyzed.position(secondary.span()), (6, 18));
    assert_eq!(secondary.message(), "bound at compile time here");
    assert_eq!(
        diagnostic.help(),
        ["transfer its value to runtime with `comptime value`"]
    );
    // The name still resolves to the binding, but it has the error type, so
    // no return type mismatch is reported.
    let (binding, _) = analyzed.statement(0);
    let tail = analyzed.tail();
    assert_eq!(
        analyzed.db.resolve_name(tail),
        Some(Definition::Binding(binding))
    );
    assert_eq!(analyzed.db.type_of(tail), Some(Type::Error));
}

#[test]
fn every_runtime_use_of_a_binding_is_reported_once() {
    for (body, codes) in [
        // As a callee: not also "not callable".
        ("comptime let value = 1;\n    value()", vec!["E0038"]),
        // A binding of a function, called at runtime.
        ("comptime let f = answer;\n    f()", vec!["E0038"]),
        // As an argument: the argument count is still known.
        (
            "comptime let value = 1;\n    answer(value)",
            vec!["E0010", "E0038"],
        ),
        // A binding whose initializer has an error is still a binding.
        (
            "comptime let value = missing;\n    value",
            vec!["E0005", "E0038"],
        ),
    ] {
        let analyzed = Analyzed::main_body(body);
        assert_eq!(analyzed.syntax_codes(), Vec::<&str>::new(), "{body}");
        assert_eq!(analyzed.codes(), codes, "{body}");
    }
}

#[test]
fn transfers_of_functions_are_reported() {
    // The example of decision 0009, §8.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0039"));
    assert_eq!(
        diagnostic.message(),
        "cannot transfer a value of type function `answer` to runtime"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "comptime answer");
    assert_eq!(analyzed.primary_position(diagnostic), (6, 5));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("evaluated at compile time")
    );
    assert_eq!(diagnostic.secondary_labels(), []);
    assert_eq!(
        diagnostic.notes(),
        ["only values of type `I32` can be transferred to runtime"]
    );
    // The transfer has the error type: no return type mismatch.
    assert_eq!(analyzed.db.type_of(analyzed.tail()), Some(Type::Error));

    // A binding of a function cannot be transferred either.
    let analyzed = Analyzed::main_body("comptime let f = answer;\n    comptime f");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0039"));
    assert_eq!(
        diagnostic.message(),
        "cannot transfer a value of type function `answer` to runtime"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "comptime f");
}

#[test]
fn transfers_of_erroneous_values_are_not_reported_again() {
    for (body, codes) in [
        ("comptime missing", vec!["E0005"]),
        ("comptime I32", vec!["E0008"]),
        ("comptime 0x8000_0000", vec!["E0009"]),
        ("comptime 1()", vec!["E0011"]),
        ("comptime let x = missing;\n    comptime x", vec!["E0005"]),
        // The call of a function still has its return type.
        ("comptime answer(1)", vec!["E0010"]),
    ] {
        let analyzed = Analyzed::main_body(body);
        assert_eq!(analyzed.syntax_codes(), Vec::<&str>::new(), "{body}");
        assert_eq!(analyzed.codes(), codes, "{body}");
    }
}

#[test]
fn calls_through_bindings_are_reported() {
    // The example of decision 0009, §8.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let f = answer;\n    comptime f()\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0040"));
    assert_eq!(
        diagnostic.message(),
        "calling a function through the compile-time binding `f` is not supported yet"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "f");
    assert_eq!(analyzed.primary_position(diagnostic), (7, 14));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("a binding of function `answer`")
    );

    // Also in an initializer, and through a binding of a binding.
    for body in [
        "comptime let f = answer;\n    comptime let x = f();\n    comptime x",
        "comptime let f = answer;\n    comptime let g = f;\n    comptime g()",
    ] {
        Analyzed::main_body(body).assert_no_diagnostics_except("E0040");
    }

    // Calling a binding of type `I32` is the existing "not callable" error.
    let analyzed = Analyzed::main_body("comptime let x = 1;\n    comptime x()");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0011"));
    assert_eq!(diagnostic.message(), "`x` of type `I32` is not callable");
}

#[test]
fn bindings_shadow_earlier_bindings_of_the_same_body() {
    let analyzed =
        Analyzed::main_body("comptime let x = answer;\n    comptime let x = 2;\n    comptime x");
    analyzed.assert_no_diagnostics();
    let (second, _) = analyzed.statement(1);
    let name = analyzed.operand(analyzed.tail());
    assert_eq!(
        analyzed.db.resolve_name(name),
        Some(Definition::Binding(second))
    );
    assert_eq!(analyzed.db.type_of(name), Some(Type::I32));

    // An initializer sees the earlier binding of the same name.
    let analyzed =
        Analyzed::main_body("comptime let x = 1;\n    comptime let x = x;\n    comptime x");
    analyzed.assert_no_diagnostics();
    let (first, _) = analyzed.statement(0);
    let (_, initializer) = analyzed.statement(1);
    assert_eq!(
        analyzed.db.resolve_name(initializer),
        Some(Definition::Binding(first))
    );
}

#[test]
fn bindings_shadow_functions() {
    // The example of decision 0009, §6: the initializer calls the function,
    // and afterwards `answer` denotes the binding.
    let analyzed = Analyzed::main_body("comptime let answer = answer();\n    comptime answer");
    analyzed.assert_no_diagnostics();
    let (binding, initializer) = analyzed.statement(0);
    assert_eq!(
        analyzed.db.resolve_name(analyzed.callee(initializer)),
        Some(Definition::Function(analyzed.function("answer")))
    );
    let name = analyzed.operand(analyzed.tail());
    assert_eq!(
        analyzed.db.resolve_name(name),
        Some(Definition::Binding(binding))
    );
    // The function is still declared in the file.
    assert_eq!(
        analyzed.db.lookup("answer"),
        Some(Definition::Function(analyzed.function("answer")))
    );
}

#[test]
fn bindings_shadow_built_in_names_inside_the_body_only() {
    let analyzed = Analyzed::main_body("comptime let I32 = 1;\n    comptime I32");
    analyzed.assert_no_diagnostics();
    let (binding, _) = analyzed.statement(0);
    let name = analyzed.operand(analyzed.tail());
    assert_eq!(
        analyzed.db.resolve_name(name),
        Some(Definition::Binding(binding))
    );
    // Return types are outside the body.
    let main = analyzed.db.function_signature(analyzed.function("main"));
    assert_eq!(main.unwrap().return_type(), &Type::I32);
    assert_eq!(
        analyzed.db.lookup("I32"),
        Some(Definition::BuiltinType(Type::I32))
    );

    // At runtime, the shadowing binding is reported as a binding, not as a
    // type used as a value.
    let analyzed = Analyzed::main_body("comptime let I32 = 1;\n    I32");
    analyzed.assert_no_diagnostics_except("E0038");
}

#[test]
fn an_initializer_does_not_see_its_own_binding() {
    let analyzed = Analyzed::main_body("comptime let x = x;\n    comptime x");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0005"));
    assert_eq!(diagnostic.message(), "cannot find `x` in this file");
    assert_eq!(analyzed.primary_position(diagnostic), (3, 22));
}

#[test]
fn a_binding_is_visible_only_after_its_statement_and_in_its_body() {
    // An earlier initializer does not see a later binding.
    let analyzed =
        Analyzed::main_body("comptime let a = b;\n    comptime let b = 1;\n    comptime a");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0005"));
    assert_eq!(analyzed.primary_text(diagnostic), "b");

    // Bindings of one function are not visible in another.
    let analyzed = Analyzed::new(
        "function f() ~> I32 {\n    comptime let x = 1;\n    comptime x\n}\nfunction main() ~> I32 {\n    comptime x\n}\n",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0005"));
    assert_eq!(analyzed.primary_position(diagnostic), (6, 14));
}

#[test]
fn a_body_of_only_statements_has_no_tail_expression() {
    let analyzed = Analyzed::main_body("comptime let x = answer();");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0013"));
    assert_eq!(
        diagnostic.message(),
        "missing tail expression: function `main` must return a value of type `I32`"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "}");
    // The statement is still checked.
    let analyzed = Analyzed::main_body("comptime let x = missing;");
    assert_eq!(analyzed.codes(), ["E0005", "E0013"]);
}

#[test]
fn nested_comptime_is_transparent() {
    // The parser reports the nested `comptime` (`E0037`); semantic analysis
    // gives it its operand's type and reports nothing for it.
    let analyzed =
        Analyzed::main_body("comptime let value = comptime answer();\n    comptime value");
    assert_eq!(analyzed.syntax_codes(), ["E0037"]);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let (_, initializer) = analyzed.statement(0);
    assert_eq!(analyzed.db.type_of(initializer), Some(Type::I32));

    // A nested `comptime` of a function is not a transfer.
    let analyzed = Analyzed::main_body("comptime let f = comptime answer;\n    42");
    assert_eq!(analyzed.syntax_codes(), ["E0037"]);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let (_, initializer) = analyzed.statement(0);
    assert_eq!(
        analyzed.db.type_of(initializer),
        Some(Type::Function(analyzed.function("answer")))
    );

    // Only the outer `comptime` transfers, so only it is reported.
    let analyzed = Analyzed::main_body("comptime comptime answer");
    assert_eq!(analyzed.syntax_codes(), ["E0037"]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(code(diagnostic), Some("E0039"));
    assert_eq!(
        analyzed.primary_text(diagnostic),
        "comptime comptime answer"
    );

    // A nested `comptime` around a binding is not a runtime use.
    let analyzed = Analyzed::main_body("comptime let x = 1;\n    comptime comptime x");
    assert_eq!(analyzed.syntax_codes(), ["E0037"]);
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    assert_eq!(analyzed.db.type_of(analyzed.tail()), Some(Type::I32));
}

/// The internal error of the function `name` of `analyzed`, which must have
/// one.
fn internal_error(analyzed: &Analyzed, name: &str) -> BirBuildError {
    match analyzed.db.function_bir(analyzed.function(name)) {
        CheckedFunctionBir::InternalError(error) => error,
        other @ (CheckedFunctionBir::Built(_) | CheckedFunctionBir::HasErrors) => {
            panic!("`{name}` should be an internal error: {other:?}")
        }
    }
}

#[test]
fn compile_time_code_has_no_bir_until_evaluation_is_supported() {
    for (text, node) in [
        (COMPTIME_ANSWER, "comptime answer()"),
        (COMPTIME_LET, "comptime let value = answer();"),
    ] {
        let analyzed = Analyzed::new(text);
        analyzed.assert_no_diagnostics();
        let error = internal_error(&analyzed, "main");
        let BirBuildError::CompileTimeNotSupported { node: id } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(analyzed.node_text(id), node);
        assert_eq!(
            error.to_string(),
            "internal error: compile-time evaluation is not supported yet (#134)"
        );
        // Functions without compile-time code still have BIR.
        assert!(matches!(
            analyzed.db.function_bir(analyzed.function("answer")),
            CheckedFunctionBir::Built(_)
        ));
        assert_eq!(analyzed.db.bir(), CheckedBir::InternalError(error));
    }

    // A function with errors has no BIR because of them.
    let analyzed = Analyzed::main_body("comptime let value = 1;\n    value");
    assert_eq!(
        analyzed.db.function_bir(analyzed.function("main")),
        CheckedFunctionBir::HasErrors
    );
    assert_eq!(analyzed.db.bir(), CheckedBir::HasErrors);
}
