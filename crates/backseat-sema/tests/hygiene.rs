//! Hygiene (decision 0035-hygiene-bound-names): the labels, notes and helps of the errors in
//! marked names, which the fixtures under `tests/hygiene/` cannot pin, and the literal with a
//! marker and no splices, which stays a constant of the BIR.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_sema::CheckedBir;
use common::Analyzed;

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
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    let dump = program.dump();
    assert!(dump.contains("const tokens0"), "{dump}");
    assert!(!dump.contains("splice"), "{dump}");
}
