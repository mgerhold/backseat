//! Tests of entry-point validation (decision 0006-entry-point-and-linking,
//! §2): the diagnostics with their messages, codes and label positions,
//! and their place among the diagnostics of the file.
#![cfg(test)]

use backseat_ast::lower;
use backseat_base::{SourceMap, TextSize};
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::Database;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// Parses and lowers `text` into a new database; also returns the source
/// map and the number of syntax diagnostics.
fn analyze(text: &str) -> (SourceMap, Database, usize) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    let syntax_errors = parse.diagnostics().len();
    (
        sources,
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone()),
        syntax_errors,
    )
}

/// The codes of `diagnostics`.
fn codes(diagnostics: &[Diagnostic]) -> Vec<&str> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str).unwrap())
        .collect()
}

#[test]
fn the_reference_program_has_a_valid_entry_point() {
    let (_, db, _) = analyze(REFERENCE_PROGRAM);
    assert_eq!(db.entry_point_diagnostics().unwrap(), []);
}

#[test]
fn a_file_without_main_is_reported_at_the_end_of_the_file() {
    let text = "function answer() ~> I32 {\n    42\n}\n";
    let (sources, db, syntax_errors) = analyze(text);
    assert_eq!(syntax_errors, 0);
    let [diagnostic] = db.entry_point_diagnostics().unwrap() else {
        panic!(
            "expected one diagnostic: {:#?}",
            db.entry_point_diagnostics().unwrap()
        );
    };
    assert_eq!(diagnostic.message(), "no `main` function found");
    assert_eq!(codes(db.entry_point_diagnostics().unwrap()), ["E0001"]);
    assert_eq!(diagnostic.help(), ["add `function main() ~> I32 { … }`"]);
    let span = diagnostic.primary_label().unwrap().span();
    assert!(span.range().is_empty());
    assert_eq!(span.range().start(), TextSize::of(text));
    let line_col = sources.line_col(span.file(), span.range().start()).unwrap();
    assert_eq!((line_col.line() + 1, line_col.column() + 1), (4, 1));
    // `diagnostics` includes the entry-point diagnostics.
    assert_eq!(
        db.diagnostics().unwrap(),
        db.entry_point_diagnostics().unwrap()
    );
}

#[test]
fn entry_point_diagnostics_follow_the_other_diagnostics() {
    let (_, db, _) = analyze("function answer() ~> I32 { missing }");
    assert_eq!(codes(db.diagnostics().unwrap()), ["E0005", "E0001"]);
}

#[test]
fn an_erroneous_return_type_of_main_is_not_reported_again() {
    // Unknown type, a function as type and a missing return type (a syntax
    // error): no entry-point diagnostic.
    for text in [
        "function main() ~> i32 { 42 }",
        "function main() ~> main { 42 }",
        "function main() { 42 }",
    ] {
        let (_, db, _) = analyze(text);
        assert_eq!(db.entry_point_diagnostics().unwrap(), [], "{text}");
    }
}

#[test]
fn a_duplicate_main_is_reported_by_the_duplicate_check() {
    let (_, db, _) = analyze("function main() ~> I32 { 1 }\nfunction main() ~> I32 { 2 }");
    assert_eq!(db.entry_point_diagnostics().unwrap(), []);
    assert_eq!(codes(db.diagnostics().unwrap()), ["E0004"]);
}

#[test]
fn a_function_without_a_name_may_be_main() {
    // The missing name is a syntax error; the function may be the intended
    // `main`, so a missing `main` is not reported.
    let (_, db, syntax_errors) = analyze("function () ~> I32 { 1 }");
    assert_eq!(syntax_errors, 1);
    assert_eq!(db.semantic_diagnostics().unwrap(), []);
    assert_eq!(
        db.diagnostics().unwrap(),
        db.syntax_diagnostics().as_slice()
    );
}

#[test]
fn parameters_of_main_are_reported_at_the_parameter_list() {
    // Decision 0017 §11: `E0002` at 1:14, the `(`.
    let (sources, db, syntax_errors) = analyze("function main(x: I32) ~> I32 { x }");
    assert_eq!(syntax_errors, 0);
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic: {:#?}", db.diagnostics().unwrap());
    };
    assert_eq!(diagnostic.message(), "`main` must not have parameters");
    assert_eq!(codes(db.entry_point_diagnostics().unwrap()), ["E0002"]);
    let span = diagnostic.primary_label().unwrap().span();
    assert_eq!(sources.resolve(span).unwrap(), "(x: I32)");
    let line_col = sources.line_col(span.file(), span.range().start()).unwrap();
    assert_eq!((line_col.line() + 1, line_col.column() + 1), (1, 14));
    // `main` has no BIR, since the diagnostic is its own.
    let main = db.declared_functions().unwrap()[0];
    assert_eq!(
        db.function_bir(main).unwrap(),
        backseat_sema::CheckedFunctionBir::HasErrors
    );
}

#[test]
fn parameters_of_main_are_reported_with_the_other_entry_point_diagnostics() {
    for (text, expected) in [
        // A `TokenSequence` parameter gives only `E0002`, no `E0048` (owner preference on #252).
        (
            "function main(t: TokenSequence) ~> I32 { 0 }",
            &["E0002"][..],
        ),
        ("function main(u: Unit) ~> Unit { u }", &["E0002", "E0003"]),
        // An erroneous parameter is still a parameter.
        ("function main(x: Bogus) ~> I32 { 0 }", &["E0002", "E0006"]),
        ("function main(x, ) ~> I32 { 0 }", &["E0002"]),
        ("function main(x) ~> I32 { 0 }", &["E0002"]),
    ] {
        let (_, db, _) = analyze(text);
        assert_eq!(
            codes(db.semantic_diagnostics().unwrap()),
            expected,
            "{text}"
        );
    }
}

#[test]
fn a_parameter_list_of_main_without_closing_paren_is_only_a_syntax_error() {
    // Regression test for #311: the parser's recovery turns `~> I32` into an
    // erroneous parameter, but only the missing `)` is reported (decision
    // 0005, §10), not `E0002`.
    let (_, db, syntax_errors) =
        analyze("function answer()~>I32{42}\nfunction main( ~> I32 {answer()}");
    assert_eq!(syntax_errors, 1);
    assert_eq!(codes(db.diagnostics().unwrap()), ["E0021"]);
    assert_eq!(
        db.diagnostics().unwrap()[0].message(),
        "expected `)`, found `{`"
    );
    // The same with a real parameter before the missing `)`.
    for text in [
        "function main(x ~> I32 { 0 }",
        "function main(x: I32 ~> I32 { 0 }",
        "function main(x: I32, ~> I32 { 0 }",
    ] {
        let (_, db, syntax_errors) = analyze(text);
        assert_eq!(syntax_errors, 1, "{text}");
        assert_eq!(db.entry_point_diagnostics().unwrap(), [], "{text}");
        assert_eq!(codes(db.diagnostics().unwrap()), ["E0021"], "{text}");
    }
}
