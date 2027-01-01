//! Tests of the syntax services with the operator sets of a project (decision
//! 0033-core-library-and-prelude, §11, "The language server"): the workspace keeps the stage-1
//! parses of each project, read from the open documents first and then from disk, refreshes
//! them when a document or a watched file changes, and parses, formats and lists the symbols of
//! each module with its set; a single file uses its own declarations and `core`.

use super::*;
use crate::format::Formatting;
use crate::symbols::{DocumentSymbol, SymbolKind};

/// The module `digits` with the operators `<>` and `><` in two unrelated groups.
const DIGITS: &str = "export precedence Joining;\n\nexport precedence Mixing;\n\nexport infix \
                      operator <> (Joining, left) = join;\n\nexport infix operator >< (Mixing, \
                      left) = join;\n\nexport function join(lhs: TokenSequence, rhs: \
                      TokenSequence) ~> TokenSequence {\n    lhs\n}\n";

/// `digits` without its operators.
const DIGITS_WITHOUT_OPERATORS: &str = "export function join(lhs: TokenSequence, rhs: \
                                        TokenSequence) ~> TokenSequence {\n    lhs\n}\n";

/// The module `main`, which imports `<>` and uses it.
const MAIN_JOINING: &str =
    "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1<>2<>3\n}\n";

/// [`MAIN_JOINING`] formatted with the project's set.
const MAIN_JOINING_FORMATTED: &str =
    "import digits::operator <>;\n\nfunction main() ~> I32 {\n    1 <> 2 <> 3\n}\n";

/// The module `main`, which mixes the unrelated operators `<>` and `><`.
const MAIN_MIXING: &str = "import digits::operator <>;\nimport digits::operator ><;\n\nfunction \
                           main() ~> I32 {\n    1 <> 2 >< 3\n}\n";

/// The open document at `path` in `harness`.
fn document<'h>(harness: &'h Harness, path: &Path) -> &'h Document {
    harness
        .workspace
        .document(&DocumentId::new(uri(path)))
        .unwrap()
}

/// Whether the open document at `path` is parsed with an active infix `symbol`.
fn has_infix(harness: &Harness, path: &Path, symbol: &str) -> bool {
    document(harness, path)
        .operators()
        .is_some_and(|operators| operators.infix(symbol).is_some())
}

/// The formatted text of the open document at `path`.
fn formatted(harness: &Harness, path: &Path) -> String {
    let document = document(harness, path);
    match document.format().unwrap() {
        Formatting::Unchanged => document.text().to_owned(),
        Formatting::Changed(text) => text,
    }
}

#[test]
fn a_module_is_formatted_with_the_set_of_its_project_read_from_disk() {
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let outputs = harness.open(&main, MAIN_JOINING, 1);
    // The syntax diagnostics published at once have none: `<>` is active.
    assert_eq!(
        shown(&tree, &outputs).first(),
        Some(&publication("demo/src/main.bs*", Some(1), &[]))
    );
    assert!(has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING_FORMATTED);
    // The symbols come from the same parse.
    let symbols = document(&harness, &main).symbols();
    let names: Vec<&str> = symbols.iter().map(DocumentSymbol::name).collect();
    assert_eq!(names, ["main"]);
    harness.settle();
}

#[test]
fn syntax_diagnostics_of_a_module_use_the_set_of_its_project() {
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let outputs = harness.open(&main, MAIN_MIXING, 1);
    // Mixing unrelated groups needs parentheses (`E0079`); with the document's own set, the
    // imports from `digits` would fail, and the parser would stop silently instead.
    let syntax = shown(&tree, &outputs);
    let diagnostics = &syntax.first().unwrap().diagnostics;
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].starts_with("E0079 "), "{diagnostics:?}");
    harness.settle();
}

#[test]
fn an_open_document_of_the_project_takes_the_place_of_its_file() {
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS_WITHOUT_OPERATORS);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let digits = tree.path("demo/src/digits.bs");
    harness.open(&main, MAIN_JOINING, 1);
    assert!(!has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING);
    // Opening `digits` with its operators, unsaved, gives `main` the operator.
    harness.open(&digits, DIGITS, 1);
    assert!(has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING_FORMATTED);
    // A change of `digits` refreshes the set of `main`.
    harness.change(&digits, DIGITS_WITHOUT_OPERATORS, 2);
    assert!(!has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING);
    harness.change(&digits, DIGITS, 3);
    assert!(has_infix(&harness, &main, "<>"));
    // Closing `digits` reads its file from disk again.
    harness.close(&digits);
    assert!(!has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING);
}

#[test]
fn a_change_of_a_document_refreshes_its_own_set() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(&main, MAIN, 1);
    assert!(!has_infix(&harness, &main, "<>"));
    // A new module that is only open: an unsaved module is a module.
    let digits = tree.path("demo/src/digits.bs");
    harness.open(&digits, DIGITS, 1);
    harness.change(&main, MAIN_JOINING, 2);
    assert!(has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING_FORMATTED);
    // A module's own declarations are in its set.
    assert!(has_infix(&harness, &digits, "<>"));
    assert!(has_infix(&harness, &digits, "><"));
}

#[test]
fn a_watched_change_refreshes_the_sets_of_the_project() {
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS_WITHOUT_OPERATORS);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(&main, MAIN_JOINING, 1);
    assert!(!has_infix(&harness, &main, "<>"));
    tree.file("demo/src/digits.bs", DIGITS);
    harness
        .workspace
        .files_changed([tree.path("demo/src/digits.bs")]);
    assert!(has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING_FORMATTED);
    // A deleted module takes its operators with it.
    std::fs::remove_file(tree.path("demo/src/digits.bs")).unwrap();
    harness
        .workspace
        .files_changed([tree.path("demo/src/digits.bs")]);
    assert!(!has_infix(&harness, &main, "<>"));
}

#[test]
fn a_single_file_uses_only_its_own_declarations_and_core() {
    let tree = Tree::new();
    tree.file("other/digits.bs", DIGITS);
    let mut harness = Harness::new();
    let single = tree.path("other/main.bs");
    harness.open(&single, MAIN_JOINING, 1);
    // `digits` next to it is no module: the import fails (`E0065`, an import in a single
    // file), so `<>` is known but unresolved, and the body is kept as written.
    assert!(!has_infix(&harness, &single, "<>"));
    assert_eq!(formatted(&harness, &single), MAIN_JOINING);
    // Its own declarations are active.
    let own = "precedence Joining;\n\ninfix operator <> (Joining, left) = join;\n\nfunction \
               main() ~> I32 {\n    1<>2\n}\n";
    harness.change(&single, own, 2);
    assert!(has_infix(&harness, &single, "<>"));
    assert!(formatted(&harness, &single).ends_with("    1 <> 2\n}\n"));
    // So is it for a document without a path and for one outside `src/` of a project.
    let untitled = DocumentId::new("untitled:Untitled-1");
    harness
        .workspace
        .open(&untitled, None, own, DocumentVersion::new(1))
        .unwrap();
    let document = harness.workspace.document(&untitled).unwrap();
    assert!(document.operators().unwrap().infix("<>").is_some());
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS);
    let outside = tree.path("demo/tests/a.bs");
    harness.open(&outside, MAIN_JOINING, 1);
    assert!(!has_infix(&harness, &outside, "<>"));
}

#[test]
fn a_document_that_leaves_its_project_gets_its_own_set() {
    let tree = demo();
    tree.file("demo/src/digits.bs", DIGITS);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(&main, MAIN_JOINING, 1);
    assert!(has_infix(&harness, &main, "<>"));
    harness.settle();
    std::fs::remove_file(tree.path("demo/project.bs")).unwrap();
    harness
        .workspace
        .files_changed([tree.path("demo/project.bs")]);
    assert!(!has_infix(&harness, &main, "<>"));
    assert_eq!(formatted(&harness, &main), MAIN_JOINING);
}

#[test]
fn document_symbols_list_operators_and_groups_of_a_module() {
    let tree = demo();
    let mut harness = Harness::new();
    let digits = tree.path("demo/src/digits.bs");
    harness.open(&digits, DIGITS, 1);
    let symbols = document(&harness, &digits).symbols();
    let listed: Vec<(&str, SymbolKind, Option<&str>)> = symbols
        .iter()
        .map(|symbol| (symbol.name(), symbol.kind(), symbol.detail()))
        .collect();
    assert_eq!(
        listed,
        [
            ("Joining", SymbolKind::Operator, Some("precedence group")),
            ("Mixing", SymbolKind::Operator, Some("precedence group")),
            ("infix <>", SymbolKind::Operator, None),
            ("infix ><", SymbolKind::Operator, None),
            ("join", SymbolKind::Function, None),
        ]
    );
}
