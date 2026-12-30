//! Hygiene (decision 0035-hygiene-bound-names): the labels, notes and helps of the errors in
//! marked names, which the fixtures under `tests/hygiene/` cannot pin, the paths that a marked
//! name can take, bound built-in names, and the literal with a marker and no splices, which
//! stays a constant of the BIR.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_base::{ModulePath, SourceMap};
use backseat_diagnostics::{Diagnostic, DiagnosticCode};
use backseat_sema::{CheckedFunctionBir, Database, Project, ProjectModule};
use common::Analyzed;

/// The code, message and labeled text of each diagnostic of `diagnostics`, whose
/// files `sources` holds.
fn reported(sources: &SourceMap, diagnostics: &[Diagnostic]) -> Vec<(String, String, String)> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let labeled = diagnostic
                .primary_label()
                .and_then(|label| sources.resolve(label.span()).ok())
                .unwrap_or_default();
            (
                diagnostic
                    .code()
                    .map_or("", DiagnosticCode::as_str)
                    .to_owned(),
                diagnostic.message().to_owned(),
                labeled.to_owned(),
            )
        })
        .collect()
}

/// The [`reported`] diagnostics of the project with the modules `modules`, each a module
/// path written as `a::b` and its text.
fn project(modules: &[(&str, &str)]) -> Vec<(String, String, String)> {
    let mut sources = SourceMap::new();
    let mut parses = Vec::new();
    for &(path, text) in modules {
        let path = ModulePath::new(path.split("::"));
        let name = format!("src/{}.bs", path.segments().join("/"));
        let file = sources.add(name, text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        parses.push((path, text, parse));
    }
    let ast =
        backseat_ast::lower_project(parses.iter().map(|(path, _, parse)| (path.clone(), parse)))
            .unwrap();
    let mut project = Project::new(ast);
    for (path, text, parse) in &parses {
        project = project.with_module(ProjectModule::new(
            path.clone(),
            parse.file(),
            *text,
            parse.diagnostics().clone(),
        ));
    }
    let db = Database::from_project(project);
    reported(&sources, db.diagnostics().unwrap())
}

/// The expected [`reported`] diagnostics `expected`.
fn expect(expected: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    expected
        .iter()
        .map(|&(code, message, labeled)| (code.to_owned(), message.to_owned(), labeled.to_owned()))
        .collect()
}

#[test]
fn a_marked_parameter_is_e0086_with_its_label_note_and_help() {
    // The example of `E0086` (a marker on something that cannot be bound) of §16.
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function emit(T: Type) ~> TokenSequence {\n    `{ #T }`\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0086");
    assert_eq!(diagnostic.message(), "the parameter `T` cannot be bound");
    let primary = diagnostic.primary_label().unwrap();
    assert_eq!(analyzed.text(primary.span()), "#T");
    assert_eq!(primary.message(), Some("cannot be bound"));
    let (_, secondary) = analyzed.labels(diagnostic);
    assert_eq!(secondary, [((1, 15), "declared here".to_owned())]);
    assert_eq!(
        diagnostic.notes(),
        ["a parameter has no meaning where the code is inserted"]
    );
    assert_eq!(diagnostic.help(), ["insert its value with `$(T)`"]);
}

#[test]
fn a_marked_dependent_path_is_e0086_on_the_whole_path() {
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function emit(T: Type) ~> TokenSequence {\n    `{ #T::Make() }`\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    // A dependent path: the parameter on its left cannot be bound, labeled on the whole path.
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0086");
    assert_eq!(
        analyzed.text(diagnostic.primary_label().unwrap().span()),
        "#T::Make"
    );
}

#[test]
fn an_undeclared_marked_name_is_e0005_also_if_the_literal_never_runs() {
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function never_called() ~> TokenSequence {\n    `{ #helpr(1, 2) }`\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(diagnostic.message(), "cannot find `helpr` in this file");
    assert_eq!(
        analyzed.text(diagnostic.primary_label().unwrap().span()),
        "#helpr"
    );
}

#[test]
fn self_of_an_anonymous_class_is_not_supported_yet() {
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function Wrap() ~> Type {\n    class {\n        function emit() ~> TokenSequence {\n            \
         `{ #Self }`\n        }\n    }\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0023");
    assert_eq!(
        diagnostic.message(),
        "binding `Self` of an anonymous class is not supported yet"
    );
    assert_eq!(
        analyzed.text(diagnostic.primary_label().unwrap().span()),
        "#Self"
    );
}

#[test]
fn a_literal_with_a_marker_and_no_splices_stays_a_constant() {
    // §3: the result of the resolution belongs to the literal, which stays a
    // `Constant::TokenSequence`.
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function helper() ~> I32 {\n    1\n}\n\n\
         function emit() ~> TokenSequence {\n    `{ #helper() }`\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    analyzed.assert_builds();
    // `main` does not reach `emit` at runtime, so its checked BIR is asked for directly (decision
    // 0033-core-library-and-prelude, §14).
    let CheckedFunctionBir::Built(emit) = analyzed
        .db
        .function_bir(analyzed.function("emit"))
        .unwrap()
    else {
        panic!("`emit` should have BIR");
    };
    let dump = emit.dump();
    assert!(dump.contains("const tokens0"), "{dump}");
    assert!(!dump.contains("splice"), "{dump}");
}

#[test]
fn a_path_on_a_built_in_type_a_function_or_an_intrinsic_is_reported_as_written() {
    // §3: the same errors as the same path written at the literal's position.
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function wrap() ~> I32 {\n    0\n}\n\n\
         function emit() ~> TokenSequence {\n    `{ #I32::x #wrap::x #field_count::x }`\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(
        reported(&analyzed.sources, analyzed.db.diagnostics().unwrap()),
        expect(&[
            ("E0059", "type `I32` has no static functions", "x"),
            ("E0007", "expected a type, found function `wrap`", "wrap"),
            (
                "E0007",
                "expected a type, found intrinsic `field_count`",
                "field_count"
            ),
        ])
    );
}

#[test]
fn bound_built_in_types_and_classes_denote_their_referents() {
    // §6: `#Type`, `#Unit` and `#TokenSequence` in injected types; a bound class as a callee
    // is named by its referent in the message (§7).
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "class Point {\n    x: I32;\n}\n\n\
         comptime {\n    inject(`{ function f(T: #Type) ~> #Unit { } \
         function g() ~> #TokenSequence { `{ }` } function h() ~> I32 { #Point() } }`);\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(
        reported(&analyzed.sources, analyzed.db.diagnostics().unwrap()),
        expect(&[("E0011", "`Point` of type `Type` is not callable", "#Point")])
    );
}

#[test]
fn module_qualified_marked_paths_are_resolved_as_written() {
    // §3, §5: a nested module path names a declaration; a path that ends at a module, a
    // missing module, a relative path and a path through the literal's own module; a name of
    // an unresolved import reports only the import's error.
    let reported = project(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "tools",
            "import missing::thing;\n\n\
             function helper() ~> I32 {\n    1\n}\n\n\
             function emit() ~> TokenSequence {\n    \
             `{ #geometry::shapes::Point #geometry::shapes #geometry::nothing::x #self::x \
             #tools::helper #thing }`\n}\n",
        ),
        ("geometry::shapes", "export class Point {\n    x: I32;\n}\n"),
    ]);
    assert_eq!(
        reported,
        expect(&[
            ("E0066", "no module `missing` in this project", "missing"),
            (
                "E0086",
                "the module `geometry::shapes` cannot be bound",
                "#geometry::shapes"
            ),
            (
                "E0066",
                "no module `geometry::nothing` in this project",
                "nothing"
            ),
            ("E0023", "relative paths are not supported yet", "self"),
        ])
    );
}

#[test]
fn a_bound_attribute_path_is_parsed_and_resolved() {
    // §6: `[[#add_fields]]` in an injected class is a bound name as the attribute's path, with
    // its referent; the shadowing `add_fields` of the class has no effect. Running the handler
    // is task 9b (#498); until then the attribute has the interim `E0023` (not supported yet)
    // of decision 0036 §18, labeled on the attribute in the literal.
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "function add_fields(T: Type) ~> Unit {\n}\n\n\
         comptime {\n    inject(`{ [[#add_fields]] class Box { x: I32; } }`);\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(
        reported(&analyzed.sources, analyzed.db.diagnostics().unwrap()),
        expect(&[(
            "E0023",
            "attribute handlers are not supported yet",
            "[[#add_fields]]"
        )])
    );
    let ast = analyzed.db.program().unwrap();
    let dump = ast.dump(&backseat_base::LineIndex::new(analyzed.db.source_text()).unwrap());
    assert!(
        // The attributes of `core` (decision 0033-core-library-and-prelude, §2) are
        // `attr0`–`attr15`; the injected attribute follows them.
        dump.contains("attribute: attr16 #add_fields → add_fields @ 67..82"),
        "{dump}"
    );
}

#[test]
fn a_marked_attribute_path_that_names_nothing_is_reported_where_it_is_written() {
    let analyzed = Analyzed::parse(
        "hygiene.bs",
        "comptime {\n    inject(`{ [[#nothing]] class Box { x: I32; } }`);\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(
        reported(&analyzed.sources, analyzed.db.diagnostics().unwrap()),
        expect(&[("E0005", "cannot find `nothing` in this file", "#nothing")])
    );
}
