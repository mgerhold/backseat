//! Tests of type checking: the types of expressions and the diagnostics of
//! function bodies with their messages, codes and label positions. ASTs are
//! built by parsing and lowering source text.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{Block, ExprId, FunctionId, lower};
use backseat_base::{SourceMap, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_sema::{Database, Definition, Type};

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// A parsed and lowered file with its database.
struct Analyzed {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The database whose input is the file's AST.
    db: Database,
    /// The number of syntax diagnostics.
    syntax_errors: usize,
}

impl Analyzed {
    /// Parses and lowers `text` into a new database.
    fn new(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let syntax_errors = parse.diagnostics().len();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        Self {
            sources,
            db,
            syntax_errors,
        }
    }

    /// Analyzes `body` as the body of `main`, after a function `answer`
    /// that returns `I32`.
    fn main_body(body: &str) -> Self {
        Self::new(&format!(
            "function answer() ~> I32 {{ 42 }}\nfunction main() ~> I32 {{ {body} }}"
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

    /// The primary label span of `diagnostic`.
    fn primary(diagnostic: &Diagnostic) -> Span {
        diagnostic.primary_label().unwrap().span()
    }

    /// The source text of the primary label of `diagnostic`.
    fn primary_text(&self, diagnostic: &Diagnostic) -> &str {
        self.text(Self::primary(diagnostic))
    }

    /// The code of `diagnostic`, if any.
    fn code(diagnostic: &Diagnostic) -> Option<&str> {
        diagnostic.code().map(DiagnosticCode::as_str)
    }

    /// The codes of all semantic diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.db
            .semantic_diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| Self::code(diagnostic).unwrap())
            .collect()
    }

    /// The only semantic diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.semantic_diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The declared function with the given name.
    fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The tail expression of the function with the given name.
    fn tail(&self, name: &str) -> ExprId {
        let ast = self.db.ast();
        let function = ast.function(self.function(name)).unwrap();
        ast.block(function.body()).and_then(Block::tail).unwrap()
    }
}

#[test]
fn reference_program_type_checks_without_diagnostics() {
    let analyzed = Analyzed::new(REFERENCE_PROGRAM);
    let db = &analyzed.db;
    assert_eq!(analyzed.syntax_errors, 0);
    assert!(
        db.semantic_diagnostics().unwrap().is_empty(),
        "{:#?}",
        db.semantic_diagnostics().unwrap()
    );
    assert_eq!(
        db.type_of(analyzed.tail("answer")).unwrap(),
        Some(Type::I32)
    );
    let call = analyzed.tail("main");
    assert_eq!(db.type_of(call).unwrap(), Some(Type::I32));
    let backseat_ast::Expr::Call { callee, args } = db.ast().expr(call).unwrap() else {
        panic!("expected a call");
    };
    assert!(args.is_empty());
    assert_eq!(
        db.type_of(*callee).unwrap(),
        Some(Type::Function(analyzed.function("answer")))
    );
}

#[test]
fn the_largest_i32_literal_is_accepted_in_every_base() {
    for literal in ["2147483647", "0x7FFF_FFFF", "0o17777777777", "0", "0b0"] {
        let analyzed = Analyzed::main_body(literal);
        assert_eq!(analyzed.syntax_errors, 0, "{literal}");
        assert!(
            analyzed.db.semantic_diagnostics().unwrap().is_empty(),
            "{literal}: {:#?}",
            analyzed.db.semantic_diagnostics().unwrap()
        );
        assert_eq!(
            analyzed.db.type_of(analyzed.tail("main")).unwrap(),
            Some(Type::I32),
            "{literal}"
        );
    }
}

#[test]
fn a_literal_above_the_i32_maximum_is_rejected_at_the_literal() {
    // The example of decision 0005: primary label at 2:5.
    let analyzed = Analyzed::new("function main() ~> I32 {\n    2147483648\n}\n");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert_eq!(
        diagnostic.message(),
        "integer literal `2147483648` is out of range for `I32`"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0009"));
    assert_eq!(analyzed.primary_text(diagnostic), "2147483648");
    assert_eq!(analyzed.position(Analyzed::primary(diagnostic)), (2, 5));
    assert_eq!(diagnostic.notes(), ["the maximum value is 2147483647"]);
    assert_eq!(diagnostic.secondary_labels(), []);
    // The literal has the error type, so the tail causes no mismatch.
    assert_eq!(
        analyzed.db.type_of(analyzed.tail("main")).unwrap(),
        Some(Type::Error)
    );
}

#[test]
fn the_range_does_not_depend_on_the_base() {
    // There is no reinterpretation as a two's complement bit pattern; the
    // message quotes the literal as written.
    for literal in [
        "0x8000_0000",
        "0xFFFF_FFFF",
        "0b1_0000_0000_0000_0000_0000_0000_0000_0000",
    ] {
        let analyzed = Analyzed::main_body(literal);
        assert_eq!(analyzed.syntax_errors, 0, "{literal}");
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(
            diagnostic.message(),
            format!("integer literal `{literal}` is out of range for `I32`")
        );
        assert_eq!(diagnostic.notes(), ["the maximum value is 2147483647"]);
        assert_eq!(Analyzed::code(diagnostic), Some("E0009"));
        assert_eq!(analyzed.primary_text(diagnostic), literal);
    }
}

#[test]
fn an_arbitrarily_long_literal_is_rejected_without_panicking() {
    let literal = "12345678901234567890123456789012345678901234567890";
    let analyzed = Analyzed::main_body(literal);
    let diagnostic = analyzed.single_diagnostic();
    assert!(diagnostic.message().contains(literal), "{diagnostic:?}");
    assert!(diagnostic.message().contains("out of range for `I32`"));
    assert_eq!(Analyzed::code(diagnostic), Some("E0009"));
    assert_eq!(analyzed.primary_text(diagnostic), literal);
}

#[test]
fn an_out_of_range_literal_causes_no_follow_up_diagnostics() {
    // As the tail and as a callee: only the range error.
    for body in ["2147483648", "2147483648()"] {
        let analyzed = Analyzed::main_body(body);
        assert_eq!(analyzed.codes(), ["E0009"], "{body}");
        assert_eq!(
            analyzed.primary_text(&analyzed.db.semantic_diagnostics().unwrap()[0]),
            "2147483648"
        );
    }
    // As an argument, the argument count is still checked.
    let analyzed = Analyzed::main_body("answer(2147483648)");
    assert_eq!(analyzed.codes(), ["E0010", "E0009"]);
}

#[test]
fn a_bare_function_name_as_tail_is_a_return_type_mismatch() {
    // The example of decision 0005: primary label at 6:5.
    let text = "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer\n}\n";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.syntax_errors, 0);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "mismatched types: expected `I32`, found function `answer`"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0012"));
    assert_eq!(analyzed.primary_text(diagnostic), "answer");
    assert_eq!(analyzed.position(Analyzed::primary(diagnostic)), (6, 5));
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label: {diagnostic:?}");
    };
    assert_eq!(analyzed.text(secondary.span()), "I32");
    assert_eq!(analyzed.position(secondary.span()), (5, 20));
    assert_eq!(secondary.message(), "return type declared here");
    // Calling `answer` returns `I32`, so the help suggests the call.
    assert_eq!(diagnostic.help(), ["call the function: `answer()`"]);

    let answer = analyzed.function("answer");
    assert_eq!(
        analyzed.db.type_of(analyzed.tail("main")).unwrap(),
        Some(Type::Function(answer))
    );
}

#[test]
fn an_empty_body_is_a_missing_tail_expression() {
    // The example of decision 0005: primary label at 3:1 on `}`.
    let analyzed = Analyzed::new("function main() ~> I32 {\n\n}\n");
    assert_eq!(analyzed.syntax_errors, 0);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "missing tail expression: function `main` must return a value of type `I32`"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0013"));
    assert_eq!(analyzed.primary_text(diagnostic), "}");
    assert_eq!(analyzed.position(Analyzed::primary(diagnostic)), (3, 1));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("expected a value of type `I32` before here")
    );
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label: {diagnostic:?}");
    };
    assert_eq!(analyzed.text(secondary.span()), "I32");
    assert_eq!(analyzed.position(secondary.span()), (1, 20));
    assert_eq!(secondary.message(), "return type declared here");
}

#[test]
fn a_body_with_only_a_comment_is_a_missing_tail_expression() {
    let text =
        "function answer() ~> I32 { /* none */ }\nfunction main() ~> I32 {\n    // nothing\n}";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.syntax_errors, 0);
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0013", "E0013"]);
    let positions: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| analyzed.position(Analyzed::primary(diagnostic)))
        .collect();
    assert_eq!(positions, [(1, 39), (4, 1)]);
    assert!(diagnostics[0].message().contains("function `answer`"));
    assert!(diagnostics[1].message().contains("function `main`"));
    for diagnostic in diagnostics {
        assert_eq!(analyzed.primary_text(diagnostic), "}");
    }
}

#[test]
fn a_missing_tail_expression_of_a_function_without_a_name() {
    // The missing name is a syntax error; the empty body is reported as
    // well, without a name.
    let analyzed = Analyzed::new("function () ~> I32 {}\nfunction main() ~> I32 { 0 }");
    assert_eq!(analyzed.syntax_errors, 1);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "missing tail expression: the function must return a value of type `I32`"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "}");
}

#[test]
fn a_call_with_arguments_has_the_wrong_argument_count() {
    for (body, list, supplied) in [
        ("answer(1)", "(1)", "1 argument was supplied"),
        ("answer(1,)", "(1,)", "1 argument was supplied"),
        (
            "answer(1, answer, answer())",
            "(1, answer, answer())",
            "3 arguments were supplied",
        ),
        // The label covers the argument list from `(` to `)`, without the
        // trivia before it.
        ("answer /* x */ ( 1 )", "( 1 )", "1 argument was supplied"),
        // Arguments of the error type are counted as well.
        ("answer(missing)", "(missing)", "1 argument was supplied"),
        ("answer(0x)", "(0x)", "1 argument was supplied"),
    ] {
        let analyzed = Analyzed::main_body(body);
        let diagnostic = analyzed
            .db
            .semantic_diagnostics()
            .unwrap()
            .iter()
            .find(|diagnostic| Analyzed::code(diagnostic) == Some("E0010"))
            .unwrap_or_else(|| {
                panic!("{body}: {:#?}", analyzed.db.semantic_diagnostics().unwrap())
            });
        assert_eq!(
            diagnostic.message(),
            format!("function `answer` takes 0 arguments but {supplied}")
        );
        assert_eq!(analyzed.primary_text(diagnostic), list, "{body}");
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some("expected no arguments")
        );
        let [secondary] = diagnostic.secondary_labels() else {
            panic!("expected one secondary label: {diagnostic:?}");
        };
        assert_eq!(analyzed.text(secondary.span()), "answer");
        assert_eq!(analyzed.position(secondary.span()), (1, 10));
        assert_eq!(secondary.message(), "function defined here");
        // The call still has the return type of `answer`.
        assert_eq!(
            analyzed.db.type_of(analyzed.tail("main")).unwrap(),
            Some(Type::I32)
        );
    }
}

#[test]
fn a_call_of_a_call_result_is_not_callable() {
    let analyzed = Analyzed::main_body("answer()()");
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "`answer()` of type `I32` is not callable"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0011"));
    assert_eq!(analyzed.primary_text(diagnostic), "answer()");
    assert_eq!(
        analyzed.db.type_of(analyzed.tail("main")).unwrap(),
        Some(Type::Error)
    );
}

#[test]
fn a_call_of_a_literal_is_not_callable() {
    // The message quotes the callee as written.
    for (body, callee) in [("42()", "42"), ("0x2A(1)", "0x2A")] {
        let analyzed = Analyzed::main_body(body);
        let diagnostic = analyzed.single_diagnostic();
        assert_eq!(
            diagnostic.message(),
            format!("`{callee}` of type `I32` is not callable")
        );
        assert_eq!(Analyzed::code(diagnostic), Some("E0011"));
        assert_eq!(analyzed.primary_text(diagnostic), callee);
    }
}

#[test]
fn not_callable_and_argument_count_are_reported_in_source_order() {
    let analyzed = Analyzed::main_body("answer(1,  2)()");
    assert_eq!(analyzed.codes(), ["E0011", "E0010"]);
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].message(),
        "`answer(1,  2)` of type `I32` is not callable"
    );
    assert_eq!(analyzed.primary_text(&diagnostics[0]), "answer(1,  2)");
    assert_eq!(analyzed.primary_text(&diagnostics[1]), "(1,  2)");
}

#[test]
fn a_malformed_argument_list_suppresses_the_argument_count() {
    // The number of arguments may be wrong, so it is not checked; the
    // callee is still a function returning `I32`, so the outer call is
    // reported.
    let analyzed = Analyzed::main_body("answer(1 2)()");
    assert_eq!(analyzed.syntax_errors, 1);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.message(),
        "`answer(1 2)` of type `I32` is not callable"
    );
    assert_eq!(analyzed.primary_text(diagnostic), "answer(1 2)");

    for body in ["answer(,)", "answer(1,,2)", "answer(1 + 2, 3)"] {
        let analyzed = Analyzed::main_body(body);
        assert_eq!(analyzed.syntax_errors, 1, "{body}");
        assert_eq!(analyzed.codes(), Vec::<&str>::new(), "{body}");
    }
}

#[test]
fn an_unresolved_argument_and_the_argument_count_are_both_reported() {
    let analyzed = Analyzed::main_body("answer(missing)");
    assert_eq!(analyzed.codes(), ["E0010", "E0005"]);
    let texts: Vec<_> = analyzed
        .db
        .semantic_diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| analyzed.primary_text(diagnostic))
        .collect();
    assert_eq!(texts, ["(missing)", "missing"]);
}

#[test]
fn the_error_type_suppresses_follow_up_diagnostics() {
    for (text, codes) in [
        // An unresolved callee with arguments: only the name.
        ("function main() ~> I32 { missing(1, 2) }", &["E0005"][..]),
        // A type used as a callee: the call of a value of type `Type`, which
        // is used at runtime, and nothing for the outer call.
        ("function main() ~> I32 { I32(1)() }", &["E0011", "E0048"]),
        // An erroneous return type: no mismatch and no missing tail.
        ("function main() ~> i32 { main }", &["E0006"]),
        ("function main() ~> i32 {}", &["E0006"]),
        // A call of a function with an erroneous return type has the error
        // type: no mismatch.
        (
            "function f() ~> X { 1 }\nfunction main() ~> I32 { f()() }",
            &["E0006"],
        ),
        // Error nodes have been reported by the lexer or the parser.
        ("function main() ~> I32 { 0x }", &[]),
        ("function main() ~> I32 { 0x() }", &[]),
        // A function without a body has an error tail.
        ("function main() ~> I32", &[]),
    ] {
        let analyzed = Analyzed::new(text);
        assert_eq!(analyzed.codes(), codes, "{text}");
    }
}

#[test]
fn diagnostics_of_a_body_are_in_source_order() {
    let analyzed = Analyzed::main_body("answer(missing, 4294967296, answer(1)(), I32)");
    let texts: Vec<_> = analyzed
        .db
        .semantic_diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| analyzed.primary_text(diagnostic))
        .collect();
    assert_eq!(
        texts,
        [
            "(missing, 4294967296, answer(1)(), I32)",
            "missing",
            "4294967296",
            "answer(1)",
            "(1)",
            "I32"
        ]
    );
    assert_eq!(
        analyzed.codes(),
        ["E0010", "E0005", "E0009", "E0011", "E0010", "E0048"]
    );
}

/// Forty functions placed before a program whose node IDs must not exist in a smaller one: every
/// database also holds the `core` library (decision 0033-core-library-and-prelude, §2), whose
/// nodes follow the program's, so a smaller program's store has the low IDs of `core`.
fn padded(text: &str) -> String {
    let mut padded = String::new();
    for index in 0..40 {
        writeln!(padded, "function pad{index}() ~> I32 {{ 0 }}").unwrap();
    }
    padded.push_str(text);
    padded
}

#[test]
fn type_of_is_none_for_expressions_outside_the_input() {
    let large = Analyzed::new(&padded(
        "function answer() ~> I32 { 42 }\nfunction main() ~> I32 { answer(answer, 1) }",
    ));
    let small = Analyzed::new("function main() ~> I32 { 1 }");
    let call = large.tail("main");
    assert_eq!(large.db.type_of(call).unwrap(), Some(Type::I32));
    assert_eq!(small.db.type_of(call).unwrap(), None);
}

#[test]
fn a_bare_function_name_with_another_return_type_gets_no_help() {
    // `f` returns an erroneous type, so calling it would not help.
    let analyzed = Analyzed::new("function f() ~> X { 1 }\nfunction main() ~> I32 { f }");
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0006", "E0012"]);
    assert_eq!(
        diagnostics[1].message(),
        "mismatched types: expected `I32`, found function `f`"
    );
    assert_eq!(diagnostics[1].help(), Vec::<String>::new());
}

#[test]
fn diagnostics_are_sorted_by_position_across_functions() {
    // The out-of-range literal in `a` comes before the duplicate `a`.
    let text = "function a() ~> I32 { 2147483648 }\nfunction a() ~> I32 { a }\nfunction main() ~> I32 { 0 }";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.codes(), ["E0009", "E0004", "E0012"]);
    let starts: Vec<_> = analyzed
        .db
        .semantic_diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| Analyzed::primary(diagnostic).range().start())
        .collect();
    assert!(starts.is_sorted(), "{starts:?}");
}

#[test]
fn compile_time_arguments_count_and_are_checked() {
    // A compile-time argument counts as an argument (decision 0009, §4), and
    // its operand is checked like any other expression.
    let analyzed = Analyzed::main_body("answer(comptime missing)");
    assert_eq!(analyzed.syntax_errors, 0);
    assert_eq!(analyzed.codes(), ["E0010", "E0005"]);
}

#[test]
fn an_operator_use_without_a_declaration_is_an_internal_error() {
    // The parser applies only the operators of a module's operator set, so
    // every use names a declaration (decision 0034, §1); an operator node
    // without one is a compiler bug (`E0034`, an internal compiler error),
    // labeled on the operator. No source program reaches it, so the AST is
    // built with an environment of its own, with operators that `core`
    // does not declare.
    let mut environment = backseat_syntax::OperatorEnvironment::new();
    let joining = environment.add_group("Joining");
    let tilde = environment.add_group("Tilde");
    environment.add_relation(tilde, joining).unwrap();
    environment.add_infix("<>", joining, backseat_syntax::Associativity::Left);
    environment.add_prefix("~", tilde);
    for (text, operator) in [
        ("function main() ~> I32 { 1 <> 2 }", "<>"),
        ("function main() ~> I32 { ~(1) }", "~"),
        ("function main() ~> I32 { comptime 1 <> 2 }", "<>"),
        (
            "function f(x: I32) ~> I32 { x }\nfunction main() ~> I32 { f(~1) }",
            "~",
        ),
    ] {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse_with_environment(file, text, &environment).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        let diagnostics: Vec<Diagnostic> = db.diagnostics().unwrap().to_vec();
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected one diagnostic for {text}, got {diagnostics:#?}");
        };
        assert_eq!(
            diagnostic.message(),
            format!(
                "internal compiler error: the operator `{operator}` of this use has no declaration"
            )
        );
        assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0034"));
        let label = diagnostic.primary_label().unwrap();
        assert_eq!(label.message(), Some("no declaration of this operator"));
        assert_eq!(
            usize::from(label.span().range().start()),
            text.rfind(operator).unwrap(),
            "{text}"
        );
    }
}
