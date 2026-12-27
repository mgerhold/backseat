//! Tests of the database itself: revisions, invalidation of derived results
//! when the input is replaced, and robustness against deeply nested
//! expressions.
#![cfg(test)]

use backseat_ast::{
    ArgumentList, Ast, Block, Expr, Function, Ident, ParamList, Provenance, TypeExpr, lower,
};
use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use backseat_sema::{Database, Definition, Type};

/// Parses and lowers `text` as a file named `test.bs`; returns the AST and
/// the syntax diagnostics.
fn lower_text(text: &str) -> (Ast, Diagnostics) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    (lower(&parse).unwrap(), parse.diagnostics().clone())
}

/// A database whose input is the file `text`.
fn database(text: &str) -> Database {
    let (ast, syntax_diagnostics) = lower_text(text);
    Database::new(text, ast, syntax_diagnostics)
}

/// Replaces the input of `db` with the file `text`.
fn set_input(db: &mut Database, text: &str) {
    let (ast, syntax_diagnostics) = lower_text(text);
    db.set_input(text, ast, syntax_diagnostics);
}

#[test]
fn replacing_the_input_invalidates_derived_results() {
    let mut db = database("function main() ~> I32 { answer() }");
    let first_revision = db.revision();

    // Query (and thereby memoize) results for the first input.
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert!(diagnostic.message().contains("`answer`"));
    assert_eq!(db.lookup("answer").unwrap(), None);
    let [main] = db.declared_functions().unwrap() else {
        panic!("expected one function");
    };
    let main = *main;

    // The new input declares `answer` before `main`.
    set_input(
        &mut db,
        "function answer() ~> I32 { 42 }\nfunction main() ~> I32 { answer() }",
    );
    assert!(db.revision() > first_revision);
    assert!(
        db.diagnostics().unwrap().is_empty(),
        "{:#?}",
        db.diagnostics().unwrap()
    );
    let [answer, new_main] = db.declared_functions().unwrap() else {
        panic!("expected two functions");
    };
    assert_eq!(
        db.lookup("answer").unwrap(),
        Some(Definition::Function(*answer))
    );
    assert_eq!(
        db.lookup("main").unwrap(),
        Some(Definition::Function(*new_main))
    );
    assert_ne!(main, *new_main);

    // A third input brings the error back, in a new revision.
    let second_revision = db.revision();
    set_input(&mut db, "function main() ~> i32 { 42 }");
    assert!(db.revision() > second_revision);
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert!(diagnostic.message().contains("unknown type `i32`"));
    assert_eq!(db.lookup("answer").unwrap(), None);
}

#[test]
fn queries_within_a_revision_are_stable() {
    let db = database("function main() ~> I32 { missing }");
    let revision = db.revision();
    let first = db.diagnostics().unwrap().to_vec();
    assert_eq!(db.diagnostics().unwrap(), first);
    assert_eq!(db.revision(), revision);
    assert_eq!(db.diagnostics().unwrap().len(), 1);
}

#[test]
fn an_empty_file_has_no_functions_and_lacks_only_main() {
    let db = database("");
    assert_eq!(db.declared_functions().unwrap(), []);
    assert_eq!(
        db.lookup("I32").unwrap(),
        Some(Definition::BuiltinType(Type::I32))
    );
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0001");
    assert_eq!(
        db.entry_point_diagnostics().unwrap(),
        db.diagnostics().unwrap()
    );
}

#[test]
fn deeply_nested_calls_do_not_overflow_the_stack() {
    // `main(main(…main(missing)…))()`, deeper than the parser accepts:
    // built directly in the AST.
    const DEPTH: usize = 100_000;
    let mut sources = SourceMap::new();
    let file = sources.add("deep.bs", "").unwrap();
    let source = Provenance::Source(Span::new(file, TextRange::empty(TextSize::new(0))));

    let mut ast = Ast::new();
    let module = ast
        .add_module(backseat_base::ModulePath::empty(), source.clone())
        .unwrap();
    let mut expr = ast
        .alloc_expr(Expr::Name("missing".into()), source.clone())
        .unwrap();
    for _ in 0..DEPTH {
        let callee = ast
            .alloc_expr(Expr::Name("main".into()), source.clone())
            .unwrap();
        expr = ast
            .alloc_expr(
                Expr::Call {
                    callee,
                    args: ArgumentList::new(vec![expr], source.clone()),
                },
                source.clone(),
            )
            .unwrap();
    }
    let nested = expr;
    let tail = ast
        .alloc_expr(
            Expr::Call {
                callee: nested,
                args: ArgumentList::new(Vec::new(), source.clone()),
            },
            source.clone(),
        )
        .unwrap();
    let body = ast
        .alloc_block(Block::new(Some(tail)), source.clone())
        .unwrap();
    let params = ast
        .alloc_param_list(ParamList::new(), source.clone())
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.clone())
        .unwrap();
    let name = Ident::new("main", source.clone());
    ast.add_function(
        module,
        Function::new(Some(name), params, return_type, body),
        source,
    )
    .unwrap();

    let db = Database::new("", ast, Diagnostics::new());
    assert_eq!(db.type_of(nested).unwrap(), Some(Type::I32));
    assert_eq!(db.type_of(tail).unwrap(), Some(Type::Error));

    // The outer call is not callable, every call has too many arguments,
    // and the innermost argument is not declared. All labels start at 0, so
    // the order is the order in which the walk finds them.
    let diagnostics = db.diagnostics().unwrap();
    assert_eq!(diagnostics.len(), DEPTH + 2);
    let codes: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str())
        .collect();
    assert_eq!(codes[0], "E0011");
    assert!(codes[1..=DEPTH].iter().all(|&code| code == "E0010"));
    assert_eq!(codes[DEPTH + 1], "E0005");
    assert!(
        diagnostics[0]
            .message()
            .ends_with("of type `I32` is not callable")
    );
}

#[test]
fn the_source_text_is_part_of_the_input() {
    let text = "function main() ~> I32 { 0x2A() }";
    let mut db = database(text);
    assert_eq!(db.source_text(), text);
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert_eq!(diagnostic.message(), "`0x2A` of type `I32` is not callable");

    // A text that does not cover the AST's spans cannot be quoted.
    let (ast, syntax_diagnostics) = lower_text(text);
    db.set_input("", ast, syntax_diagnostics);
    assert_eq!(db.source_text(), "");
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert_eq!(diagnostic.message(), "`…` of type `I32` is not callable");
}

#[test]
fn diagnostics_merge_syntax_and_semantic_diagnostics_in_source_order() {
    // The syntax error `;` (at 34) follows the unresolved name (at 25).
    let db = database("function main() ~> I32 { missing(1;) }");
    let messages: Vec<_> = db
        .diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "cannot find `missing` in this file",
            "expected `,` or `)`, found `;`",
        ]
    );
    assert_eq!(db.syntax_diagnostics().len(), 1);
    assert_eq!(db.semantic_diagnostics().unwrap().len(), 1);
    assert!(db.has_errors().unwrap());
}

#[test]
fn syntax_diagnostics_precede_semantic_diagnostics_at_the_same_position() {
    // Both the missing body and the missing `main` are reported at the end
    // of the file.
    let db = database("function f() ~> I32");
    let messages: Vec<_> = db
        .diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "expected `{`, found end of file",
            "no `main` function found"
        ]
    );
}

#[test]
fn diagnostics_without_a_primary_label_come_last() {
    // A syntax diagnostic without a label, given with the input.
    let text = "function main() ~> I32 { missing }";
    let (ast, _) = lower_text(text);
    let unlabeled = Diagnostic::error("unlabeled");
    let db = Database::new(text, ast, std::iter::once(unlabeled.clone()).collect());
    assert_eq!(db.diagnostics().unwrap().len(), 2);
    assert_eq!(db.diagnostics().unwrap()[1], unlabeled);
}

#[test]
fn a_file_without_diagnostics_has_no_errors() {
    let db = database("function main() ~> I32 { 0 }");
    assert_eq!(db.diagnostics().unwrap(), []);
    assert!(!db.has_errors().unwrap());
}
