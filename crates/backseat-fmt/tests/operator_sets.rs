//! Formatting with the operator sets of a project and of a single file (decision 0033, §11, "The
//! formatter"; decision 0032, §17, "Literal contents"): a module's bodies and the contents of its
//! literals are parsed with the set of the module, which the builder makes from the modules'
//! texts without executing code. A module formatted as a single file has the prelude, its own
//! operators and its imports from `core`, so a body that uses an operator imported from another
//! module is kept as written.
//!
//! Most tests use operators that the modules declare themselves; `core`'s operators, active
//! through the prelude or an operator import from `core` (decision 0033, §4, §10), have a test
//! of their own.
#![cfg(test)]

#[path = "support/guarantees.rs"]
#[expect(
    dead_code,
    reason = "these tests format with environments of their own"
)]
mod guarantees;

use backseat_base::{ModulePath, SourceMap};
use backseat_fmt::{OperatorEnvironment, project_operator_sets, single_file_operator_set};
use guarantees::{assert_guarantees_with, format_with};

/// The module `digits`, which exports the operator `<>`.
const DIGITS: &str = "export precedence Joining;\n\nexport infix operator <> (Joining, left) = \
                      join;\n\nexport function join(lhs: TokenSequence, rhs: TokenSequence) ~> \
                      TokenSequence {\n    lhs\n}\n";

/// The module `main`, which imports `<>` from `digits` and uses it in its body and in a literal.
const MAIN: &str = "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1<>2<>3\n}\n\n\
                    function code() ~> TokenSequence {\n    `{ function f() ~> I32 { 1<>(2) } }`\n}\n";

/// `main` formatted with the project's set.
const MAIN_FORMATTED: &str = "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1 <> 2 \
                              <> 3\n}\n\nfunction code() ~> TokenSequence {\n    `{\n        \
                              function f() ~> I32 {\n            1 <> (2)\n        }\n    }`\n}\n";

/// The environments of the project with the modules `digits` and `main`, in that order.
fn project() -> Vec<OperatorEnvironment> {
    let mut sources = SourceMap::new();
    let digits = sources.add("src/digits.bs", DIGITS).unwrap();
    let main = sources.add("src/main.bs", MAIN).unwrap();
    project_operator_sets(&[
        (ModulePath::new(["digits"]), digits, DIGITS),
        (ModulePath::new(["main"]), main, MAIN),
    ])
    .unwrap()
}

/// The environment of `text` formatted as a single file.
fn single_file(text: &str) -> OperatorEnvironment {
    let file = SourceMap::new().add("main.bs", text).unwrap();
    single_file_operator_set(file, text).unwrap()
}

#[test]
fn a_project_module_is_formatted_with_the_project_set() {
    let environments = project();
    let [digits, main] = environments.as_slice() else {
        panic!("one environment per module: {environments:?}");
    };
    let formatted = format_with(MAIN, main);
    assert!(formatted.diagnostics().is_empty(), "{formatted:?}");
    assert_eq!(formatted.text(), MAIN_FORMATTED);
    assert_eq!(formatted.verbatim_regions(), []);
    // Idempotent, and by the guarantees of decision 0008, §9.
    assert_eq!(format_with(MAIN_FORMATTED, main).text(), MAIN_FORMATTED);
    assert_guarantees_with(MAIN, main);
    // The declaring module uses its own operator and `core`'s prelude.
    assert_eq!(format_with(DIGITS, digits).text(), DIGITS);
}

#[test]
fn a_module_formatted_alone_keeps_bodies_with_other_imported_operators() {
    let environment = single_file(MAIN);
    let formatted = format_with(MAIN, &environment);
    // The import of `digits` fails in a single file (`E0065`, an import in a single file),
    // which the formatter does not report; the symbol is known but unresolved, so the parser
    // stops silently in `main`'s body, which is kept as written, and in the literal's contents,
    // which stay as written as well.
    assert!(formatted.diagnostics().is_empty(), "{formatted:?}");
    assert_eq!(formatted.text(), MAIN);
    assert_eq!(formatted.verbatim_regions().len(), 1);
    assert_eq!(format_with(formatted.text(), &environment).text(), MAIN);
    assert_guarantees_with(MAIN, &environment);
}

#[test]
fn a_single_file_has_its_own_operators() {
    let text = "prelude = false;\n\nprecedence Joining;\n\ninfix operator <> (Joining, left) = \
                join;\n\nfunction main() ~> I32 {\n    1<>2<>3\n}\n";
    let formatted = format_with(text, &single_file(text));
    assert!(formatted.diagnostics().is_empty(), "{formatted:?}");
    assert!(
        formatted.text().contains("    1 <> 2 <> 3\n"),
        "{}",
        formatted.text()
    );
    // Without a declaration or an import, `<>` is not active (`E0024`, an operator that is not
    // active), so the body is erroneous and kept as written.
    let text = "function main() ~> I32 {\n    1<>2\n}\n";
    let formatted = format_with(text, &single_file(text));
    let codes: Vec<_> = formatted
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
        .collect();
    assert_eq!(codes, [Some("E0024".to_owned())]);
    assert_eq!(formatted.text(), text);
}

#[test]
fn the_operators_of_core_are_formatted_through_the_prelude_and_imports_from_core() {
    // The prelude activates `core`'s operators in a single file and in a project module.
    let text = "function main() ~> I32 {\n    -1+2*(3-4)|>f\n}\n";
    let formatted_text = "function main() ~> I32 {\n    -1 + 2 * (3 - 4) |> f\n}\n";
    let environment = single_file(text);
    let formatted = format_with(text, &environment);
    assert!(formatted.diagnostics().is_empty(), "{formatted:?}");
    assert_eq!(formatted.text(), formatted_text);
    assert_eq!(
        format_with(formatted_text, &environment).text(),
        formatted_text
    );
    assert_guarantees_with(text, &environment);
    let mut sources = SourceMap::new();
    let main = sources.add("src/main.bs", text).unwrap();
    let environments = project_operator_sets(&[(ModulePath::new(["main"]), main, text)]).unwrap();
    assert_eq!(format_with(text, &environments[0]).text(), formatted_text);
    // Under `prelude = false;`, only the imported `+` is active; the body with `*` is erroneous
    // (`E0024`, an operator that is not active) and kept as written.
    let text = "prelude = false;\n\nimport core::operator +;\n\nfunction main() ~> I32 {\n    \
                1+2\n}\n\nfunction other() ~> I32 {\n    1*2\n}\n";
    let formatted = format_with(text, &single_file(text));
    assert!(
        formatted.text().contains("    1 + 2\n") && formatted.text().contains("    1*2\n"),
        "{}",
        formatted.text()
    );
    let codes: Vec<_> = formatted
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
        .collect();
    assert_eq!(codes, [Some("E0024".to_owned())]);
}

#[test]
fn literal_contents_are_parsed_with_the_set_of_their_module() {
    let text = "precedence Joining;\n\ninfix operator <> (Joining, left) = join;\n\nfunction \
                code() ~> TokenSequence {\n    `{ function f() ~> I32 { 1<>2 } }`\n}\n";
    // With the module's set, the contents parse and are formatted.
    let formatted = format_with(text, &single_file(text));
    assert!(
        formatted.text().ends_with(
            "    `{\n        function f() ~> I32 {\n            1 <> 2\n        }\n    }`\n}\n"
        ),
        "{}",
        formatted.text()
    );
    // Without operators, the contents do not parse without diagnostics and stay as written.
    let formatted = format_with(text, &OperatorEnvironment::new());
    assert!(
        formatted
            .text()
            .ends_with("    `{ function f() ~> I32 { 1<>2 } }`\n}\n")
    );
    // A fragment still does not parse as declarations and stays as written.
    let fragment = "function code() ~> TokenSequence {\n    `{ $(lhs)<>2 }`\n}\n";
    assert_eq!(format_with(fragment, &single_file(text)).text(), fragment);
}

#[test]
fn literal_contents_with_a_silent_stop_are_kept_as_written() {
    // The import makes `<>` known but unresolved in a single file (`E0065`, an import in a
    // single file), so the contents stop silently and are kept as written, though they have no
    // diagnostic.
    let text = "import digits::operator <>;\n\nfunction code() ~> TokenSequence {\n    `{ \
                function f() ~> I32 { 1<>2 } }`\n}\n";
    let environment = single_file(text);
    let formatted = format_with(text, &environment);
    assert!(formatted.diagnostics().is_empty(), "{formatted:?}");
    assert_eq!(formatted.text(), text);
    assert_eq!(formatted.verbatim_regions(), []);
    assert_guarantees_with(text, &environment);
}

#[test]
fn an_empty_project_has_no_environments() {
    assert_eq!(project_operator_sets(&[]).unwrap().len(), 0);
}
