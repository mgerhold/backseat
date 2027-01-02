//! Tests of name resolution: the queries for declared functions, names,
//! types and signatures, and the diagnostics with their messages and label
//! positions. ASTs are built by parsing and lowering source text.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{Expr, ExprId, FunctionId, lower};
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

    /// The source text of `span`.
    fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }

    /// The source text of the primary label of `diagnostic`.
    fn primary_text(&self, diagnostic: &Diagnostic) -> &str {
        self.text(diagnostic.primary_label().unwrap().span())
    }

    /// The byte offset at which the primary label of `diagnostic` starts.
    fn primary_start(diagnostic: &Diagnostic) -> u32 {
        u32::from(diagnostic.primary_label().unwrap().span().range().start())
    }

    /// The code of `diagnostic`, if any.
    fn code(diagnostic: &Diagnostic) -> Option<&str> {
        diagnostic.code().map(DiagnosticCode::as_str)
    }

    /// The only semantic diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let diagnostics = self.db.semantic_diagnostics().unwrap();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        &diagnostics[0]
    }

    /// The name resolution diagnostics (codes `E0004` to `E0008`), without
    /// those of type checking and entry-point validation.
    fn resolution_diagnostics(&self) -> Vec<&Diagnostic> {
        self.db
            .semantic_diagnostics()
            .unwrap()
            .iter()
            .filter(|diagnostic| {
                Self::code(diagnostic).is_some_and(|code| ("E0004"..="E0008").contains(&code))
            })
            .collect()
    }

    /// The declared function with the given name.
    fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The IDs of all name expressions in the body of `function`, in
    /// source order (callee before arguments).
    fn names_in(&self, function: FunctionId) -> Vec<ExprId> {
        let ast = self.db.ast();
        let body = ast.block(ast.function(function).unwrap().body()).unwrap();
        let mut names = Vec::new();
        let mut stack: Vec<ExprId> = body.tail().into_iter().collect();
        while let Some(id) = stack.pop() {
            match ast.expr(id).unwrap() {
                Expr::Name(_) => names.push(id),
                Expr::Call { callee, args } => {
                    stack.extend(args.iter().rev());
                    stack.push(*callee);
                }
                Expr::IntLiteral(_)
                | Expr::Comptime { .. }
                | Expr::Unsafe { .. }
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Path { .. }
                | Expr::Class(_)
                | Expr::Group { .. }
                | Expr::Operator { .. }
                | Expr::Error => {}
            }
        }
        names
    }
}

#[test]
fn reference_program_resolves_without_diagnostics() {
    let analyzed = Analyzed::new(REFERENCE_PROGRAM);
    let db = &analyzed.db;
    assert_eq!(analyzed.syntax_errors, 0);
    assert!(
        db.semantic_diagnostics().unwrap().is_empty(),
        "{:#?}",
        db.semantic_diagnostics().unwrap()
    );

    let answer = analyzed.function("answer");
    let main = analyzed.function("main");
    assert_eq!(db.declared_functions().unwrap(), [answer, main]);
    for function in [answer, main] {
        let signature = db.function_signature(function).unwrap().unwrap();
        assert_eq!(signature.return_type(), &Type::I32);
    }
    let [callee] = analyzed.names_in(main)[..] else {
        panic!("expected one name in `main`");
    };
    assert_eq!(
        db.resolve_name(callee).unwrap(),
        Some(Definition::Function(answer))
    );
}

#[test]
fn a_call_before_the_definition_resolves() {
    let analyzed =
        Analyzed::new("function main() ~> I32 { answer() }\nfunction answer() ~> I32 { 42 }");
    let db = &analyzed.db;
    assert!(
        db.semantic_diagnostics().unwrap().is_empty(),
        "{:#?}",
        db.semantic_diagnostics().unwrap()
    );
    let main = analyzed.function("main");
    let answer = analyzed.function("answer");
    assert_eq!(db.declared_functions().unwrap(), [main, answer]);
    let [callee] = analyzed.names_in(main)[..] else {
        panic!("expected one name in `main`");
    };
    assert_eq!(
        db.resolve_name(callee).unwrap(),
        Some(Definition::Function(answer))
    );
}

#[test]
fn bare_function_names_and_arguments_resolve() {
    // Bare names and call arguments are resolved; whether they type-check is
    // decided by type checking.
    let analyzed = Analyzed::new(
        "function f() ~> I32 { g(f, g()(h), 1) }\nfunction g() ~> I32 { 0 }\nfunction h() ~> I32 { h }",
    );
    let db = &analyzed.db;
    assert_eq!(analyzed.syntax_errors, 0);
    let resolution = analyzed.resolution_diagnostics();
    assert!(resolution.is_empty(), "{resolution:#?}");
    let [f, g, h] = ["f", "g", "h"].map(|name| analyzed.function(name));
    let resolved: Vec<_> = analyzed
        .names_in(f)
        .into_iter()
        .map(|name| db.resolve_name(name).unwrap())
        .collect();
    let expected = [g, f, g, h].map(|id| Some(Definition::Function(id)));
    assert_eq!(resolved, expected);
}

#[test]
fn unresolved_name_is_reported_once_at_the_name() {
    let text = "function main() ~> I32 { missing() }";
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert!(diagnostic.message().contains("`missing`"), "{diagnostic:?}");
    assert_eq!(Analyzed::code(diagnostic), Some("E0005"));
    assert_eq!(analyzed.primary_text(diagnostic), "missing");
    assert_eq!(Analyzed::primary_start(diagnostic), 25);
    assert_eq!(diagnostic.secondary_labels(), []);

    let main = analyzed.function("main");
    let [callee] = analyzed.names_in(main)[..] else {
        panic!("expected one name in `main`");
    };
    assert_eq!(analyzed.db.resolve_name(callee).unwrap(), None);
}

#[test]
fn every_use_of_an_unresolved_name_is_one_diagnostic() {
    // Two uses, two diagnostics; the call around them and its argument
    // produce nothing more.
    let analyzed = Analyzed::new("function main() ~> I32 { missing(missing(), 1) }");
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    assert_eq!(diagnostics.len(), 2, "{diagnostics:#?}");
    let starts: Vec<_> = diagnostics.iter().map(Analyzed::primary_start).collect();
    assert_eq!(starts, [25, 33]);
    for diagnostic in diagnostics {
        assert_eq!(analyzed.primary_text(diagnostic), "missing");
    }
}

#[test]
fn unknown_type_name_is_reported_at_the_type_name() {
    let text = "function main() ~> i32 { 42 }";
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert!(
        diagnostic.message().contains("unknown type `i32`"),
        "{diagnostic:?}"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0006"));
    assert_eq!(analyzed.primary_text(diagnostic), "i32");
    assert_eq!(Analyzed::primary_start(diagnostic), 19);

    let main = analyzed.function("main");
    let signature = analyzed.db.function_signature(main).unwrap().unwrap();
    assert_eq!(signature.return_type(), &Type::Error);
}

#[test]
fn function_name_in_type_position_is_not_a_type() {
    let text = "function main() ~> answer { 42 }\nfunction answer() ~> I32 { 42 }";
    let analyzed = Analyzed::new(text);
    let diagnostic = analyzed.single_diagnostic();
    assert!(
        diagnostic
            .message()
            .contains("expected a type, found function `answer`"),
        "{diagnostic:?}"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0007"));
    assert_eq!(analyzed.primary_text(diagnostic), "answer");
    assert_eq!(Analyzed::primary_start(diagnostic), 19);
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label: {diagnostic:?}");
    };
    assert_eq!(analyzed.text(secondary.span()), "answer");
    assert_eq!(u32::from(secondary.span().range().start()), 42);
    assert_eq!(diagnostic.notes(), Vec::<String>::new());

    let main = analyzed.function("main");
    let signature = analyzed.db.function_signature(main).unwrap().unwrap();
    assert_eq!(signature.return_type(), &Type::Error);
}

#[test]
fn a_function_named_i32_shadows_the_built_in_type() {
    let text = "function I32() ~> I32 { 42 }\nfunction main() ~> I32 { I32() }";
    let analyzed = Analyzed::new(text);
    let db = &analyzed.db;
    let shadowing = analyzed.function("I32");
    let main = analyzed.function("main");

    // Both return types name the function, which is not a type.
    let diagnostics = db.semantic_diagnostics().unwrap();
    assert_eq!(diagnostics.len(), 2, "{diagnostics:#?}");
    let starts: Vec<_> = diagnostics.iter().map(Analyzed::primary_start).collect();
    assert_eq!(starts, [18, 48]);
    for diagnostic in diagnostics {
        assert!(
            diagnostic
                .message()
                .contains("expected a type, found function `I32`"),
            "{diagnostic:?}"
        );
        assert_eq!(Analyzed::code(diagnostic), Some("E0007"));
        assert_eq!(analyzed.primary_text(diagnostic), "I32");
        let [secondary] = diagnostic.secondary_labels() else {
            panic!("expected one secondary label: {diagnostic:?}");
        };
        assert_eq!(u32::from(secondary.span().range().start()), 9);
        assert!(diagnostic.notes()[0].contains("shadows the built-in type `I32`"));
    }

    // In expression position, `I32` resolves to the function as well.
    assert_eq!(
        db.lookup("I32").unwrap(),
        Some(Definition::Function(shadowing))
    );
    let [callee] = analyzed.names_in(main)[..] else {
        panic!("expected one name in `main`");
    };
    assert_eq!(
        db.resolve_name(callee).unwrap(),
        Some(Definition::Function(shadowing))
    );
    assert_eq!(
        db.function_signature(main).unwrap().unwrap().return_type(),
        &Type::Error
    );
}

#[test]
fn a_type_used_as_a_value_resolves_to_the_type() {
    // A bare type name and a called type name: both are values of type `Type`
    // (decision 0020-classes-and-type-values, §6), so name resolution reports
    // neither. (Type checking reports the call of the type, and the uses at
    // runtime are `E0048`.)
    let text = "function main() ~> I32 { f(I32, I32()) }\nfunction f() ~> I32 { 0 }";
    let analyzed = Analyzed::new(text);
    let db = &analyzed.db;
    assert_eq!(analyzed.resolution_diagnostics(), Vec::<&Diagnostic>::new());
    assert_eq!(
        db.lookup("I32").unwrap(),
        Some(Definition::BuiltinType(Type::I32))
    );
    let main = analyzed.function("main");
    let resolved: Vec<_> = analyzed
        .names_in(main)
        .into_iter()
        .map(|name| db.resolve_name(name).unwrap())
        .collect();
    let f = analyzed.function("f");
    let i32 = Some(Definition::BuiltinType(Type::I32));
    assert_eq!(resolved, [Some(Definition::Function(f)), i32.clone(), i32]);
}

#[test]
fn duplicate_function_is_reported_at_the_duplicate() {
    let text =
        "function f() ~> I32 { 1 }\nfunction main() ~> I32 { f() }\nfunction f() ~> I32 { 2 }";
    let analyzed = Analyzed::new(text);
    let db = &analyzed.db;
    let diagnostic = analyzed.single_diagnostic();
    assert!(
        diagnostic
            .message()
            .contains("function `f` is defined more than once"),
        "{diagnostic:?}"
    );
    assert_eq!(Analyzed::code(diagnostic), Some("E0004"));
    assert_eq!(analyzed.primary_text(diagnostic), "f");
    assert_eq!(Analyzed::primary_start(diagnostic), 66);
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("expected one secondary label: {diagnostic:?}");
    };
    assert_eq!(analyzed.text(secondary.span()), "f");
    assert_eq!(u32::from(secondary.span().range().start()), 9);
    assert_eq!(secondary.message(), "first defined here");

    // The name refers to the first definition; the duplicate is not declared
    // but still has a signature.
    let module = db.ast().modules().next().unwrap();
    let functions: Vec<_> = db.ast().functions(module).map(|(id, _)| id).collect();
    let [first, main, duplicate] = functions[..] else {
        panic!("expected three functions");
    };
    assert_eq!(db.declared_functions().unwrap(), [first, main]);
    assert_eq!(db.lookup("f").unwrap(), Some(Definition::Function(first)));
    assert_eq!(
        db.function_signature(duplicate)
            .unwrap()
            .unwrap()
            .return_type(),
        &Type::I32
    );
}

#[test]
fn each_duplicate_is_reported_against_the_first_definition() {
    let text =
        "function main() ~> I32 { 1 }\nfunction main() ~> I32 { 2 }\nfunction main() ~> I32 { 3 }";
    let analyzed = Analyzed::new(text);
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    assert_eq!(diagnostics.len(), 2, "{diagnostics:#?}");
    let starts: Vec<_> = diagnostics.iter().map(Analyzed::primary_start).collect();
    assert_eq!(starts, [38, 67]);
    for diagnostic in diagnostics {
        assert!(diagnostic.message().contains("`main`"));
        assert_eq!(Analyzed::code(diagnostic), Some("E0004"));
        let [secondary] = diagnostic.secondary_labels() else {
            panic!("expected one secondary label: {diagnostic:?}");
        };
        assert_eq!(u32::from(secondary.span().range().start()), 9);
    }
}

#[test]
fn error_nodes_and_missing_names_yield_no_semantic_diagnostics() {
    // A malformed literal, a missing name, a missing return type, a missing
    // body, an unknown operator and an unsupported parameter: all are
    // syntax errors, lowered to error nodes or absent names.
    let text = "function a() ~> I32 { 0x }\nfunction () ~> I32 { 1 }\nfunction b() { 2 }\nfunction c() ~> I32\nfunction d() ~> I32 { 1 + 2 }\nfunction e(x) ~> I32 { 3 }";
    let analyzed = Analyzed::new(text);
    assert!(analyzed.syntax_errors >= 6, "{}", analyzed.syntax_errors);
    assert!(
        analyzed.db.semantic_diagnostics().unwrap().is_empty(),
        "{:#?}",
        analyzed.db.semantic_diagnostics().unwrap()
    );

    let b = analyzed.function("b");
    let signature = analyzed.db.function_signature(b).unwrap().unwrap();
    assert_eq!(signature.return_type(), &Type::Error);
}

#[test]
fn a_function_without_a_name_is_still_resolved() {
    // The function is not declared, but its return type and body are
    // resolved.
    let text = "function () ~> Missing { missing() }";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.syntax_errors, 1);
    assert_eq!(analyzed.db.declared_functions().unwrap(), []);
    let messages: Vec<_> = analyzed
        .db
        .semantic_diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "unknown type `Missing`",
            "cannot find `missing` in this file"
        ]
    );
}

#[test]
fn diagnostics_are_in_source_order() {
    let text = "function main() ~> T { x(y) }\nfunction main() ~> U { z }";
    let analyzed = Analyzed::new(text);
    let diagnostics = analyzed.db.semantic_diagnostics().unwrap();
    let texts: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| analyzed.primary_text(diagnostic))
        .collect();
    assert_eq!(texts, ["T", "x", "y", "main", "U", "z"]);
    let starts: Vec<_> = diagnostics.iter().map(Analyzed::primary_start).collect();
    assert!(starts.is_sorted(), "{starts:?}");
}

/// A hundred functions placed before a program whose node IDs must not exist in a smaller one: every
/// database also holds the `core` library (decision 0033-core-library-and-prelude, §2), whose
/// nodes follow the program's, so a smaller program's store has the low IDs of `core`.
fn padded(text: &str) -> String {
    let mut padded = String::new();
    for index in 0..100 {
        writeln!(padded, "function pad{index}() ~> I32 {{ 0 }}").unwrap();
    }
    padded.push_str(text);
    padded
}

#[test]
fn queries_on_ids_of_other_nodes_return_nothing() {
    // IDs that do not exist in the input, or name the wrong kind of
    // expression, resolve to nothing.
    let large = Analyzed::new(&padded(
        "function a() ~> I32 { b(c(d), 1) }\nfunction b() ~> I32 { 1 }",
    ));
    let small = Analyzed::new("function a() ~> I32 { 1 }");
    let a = large.function("a");
    let b = large.function("b");
    let ast = large.db.ast();
    let types: Vec<_> = [a, b]
        .into_iter()
        .map(|function| ast.function(function).unwrap().return_type())
        .collect();
    let call = ast
        .block(ast.function(a).unwrap().body())
        .unwrap()
        .tail()
        .unwrap();
    let Expr::Call { args, .. } = ast.expr(call).unwrap() else {
        panic!("expected a call");
    };
    let literal = args.as_slice()[1];

    assert_eq!(large.db.resolve_name(call).unwrap(), None);
    assert_eq!(large.db.resolve_name(literal).unwrap(), None);
    assert_eq!(small.db.resolve_name(call).unwrap(), None);
    assert_eq!(small.db.function_signature(b).unwrap(), None);
    assert_eq!(small.db.resolve_type(types[1]).unwrap(), Type::Error);
    assert_eq!(large.db.resolve_type(types[1]).unwrap(), Type::I32);
}

#[test]
fn lookup_uses_the_file_then_the_built_in_scope() {
    let analyzed = Analyzed::new(REFERENCE_PROGRAM);
    let db = &analyzed.db;
    assert_eq!(
        db.lookup("answer").unwrap(),
        Some(Definition::Function(analyzed.function("answer")))
    );
    assert_eq!(
        db.lookup("I32").unwrap(),
        Some(Definition::BuiltinType(Type::I32))
    );
    assert_eq!(db.lookup("i32").unwrap(), None);
    assert_eq!(db.lookup("missing").unwrap(), None);
}
