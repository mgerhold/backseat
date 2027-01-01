//! Tests of the workspace with projects in temporary directories and the test-only hooks of
//! the worker (decision 0028-ide-semantic-services, §1–§7, §16).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;

use super::*;
use crate::testing::{Hooks, PausePoint};
use crate::worker::Answer;

mod operators;

/// The longest time a test waits for a worker.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A temporary directory with files.
struct Tree {
    /// The directory, removed when the tree is dropped.
    root: TempDir,
}

impl Tree {
    /// An empty directory.
    fn new() -> Self {
        Self {
            root: TempDir::new().unwrap(),
        }
    }

    /// The path `relative` in the directory.
    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    /// Writes the file `relative` with `text`, creating its directories.
    fn file(&self, relative: &str, text: &str) -> &Self {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }
}

/// A workspace with hooks, and the hooks.
struct Harness {
    /// The workspace.
    workspace: Workspace,
    /// The hooks of its workers.
    hooks: Hooks,
    /// The workers' events.
    events: Receiver<Event>,
}

/// A publication in a readable form: the file (relative to the tree, or the document), the
/// version and each diagnostic as `code message @ line:column` with its related locations.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Shown {
    /// The file.
    file: String,
    /// The version.
    version: Option<i32>,
    /// The diagnostics.
    diagnostics: Vec<String>,
}

impl Harness {
    /// A new workspace.
    fn new() -> Self {
        let hooks = Hooks::new();
        let workspace = Workspace::with_hooks(hooks.clone());
        let events = workspace.events();
        Self {
            workspace,
            hooks,
            events,
        }
    }

    /// Opens the file `path` of `tree` with `text` at `version`; returns the outputs.
    fn open(&mut self, path: &Path, text: &str, version: i32) -> Vec<Output> {
        self.workspace
            .open(
                &DocumentId::new(uri(path)),
                Some(path.to_owned()),
                text,
                DocumentVersion::new(version),
            )
            .unwrap()
    }

    /// Changes the open file `path` to `text` at `version`.
    fn change(&mut self, path: &Path, text: &str, version: i32) -> Vec<Output> {
        self.workspace
            .change(
                &DocumentId::new(uri(path)),
                text,
                DocumentVersion::new(version),
            )
            .unwrap()
    }

    /// Closes the open file `path`.
    fn close(&mut self, path: &Path) -> Vec<Output> {
        self.workspace.close(&DocumentId::new(uri(path))).unwrap()
    }

    /// Waits for the next event of a worker and handles it.
    fn next(&mut self) -> Vec<Output> {
        let event = self
            .events
            .recv_timeout(TIMEOUT)
            .expect("a worker should report");
        self.workspace.handle(event)
    }

    /// Waits until a worker's event produces outputs, and returns them.
    fn settle(&mut self) -> Vec<Output> {
        loop {
            let outputs = self.next();
            if !outputs.is_empty() {
                return outputs;
            }
        }
    }

    /// Whether no event arrives within a short time.
    fn quiet(&self) -> bool {
        self.events
            .recv_timeout(Duration::from_millis(300))
            .is_err()
    }
}

/// The `file:` URI of `path` (without percent-encoding; the tests' paths need none).
fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// The publications of `outputs`, shown relative to `tree`.
fn shown(tree: &Tree, outputs: &[Output]) -> Vec<Shown> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Publish(publication) => Some(show(tree, publication)),
            Output::Answer { .. } | Output::Log(_) => None,
        })
        .collect()
}

/// `publication` in a readable form.
fn show(tree: &Tree, publication: &Publication) -> Shown {
    Shown {
        file: name(tree, publication.file()),
        version: publication.version().map(DocumentVersion::get),
        diagnostics: publication
            .diagnostics()
            .iter()
            .map(|diagnostic| {
                let mut text = format!(
                    "{} {} @ {}",
                    diagnostic.code().map_or("-", |code| code.as_str()),
                    diagnostic.message(),
                    position(publication.text(), diagnostic.range())
                );
                for related in diagnostic.related() {
                    write!(
                        text,
                        " [{} @ {}: {}]",
                        name(tree, related.file()),
                        position(related.text(), Some(related.range())),
                        related.message()
                    )
                    .unwrap();
                }
                text
            })
            .collect(),
    }
}

/// How the tests name `file`: relative to the tree, `*` marking an open document.
fn name(tree: &Tree, file: &FileName) -> String {
    let path = file.path().map_or_else(
        || file.document().map(ToString::to_string).unwrap_or_default(),
        |path| {
            path.strip_prefix(tree.root.path())
                .unwrap_or(path)
                .display()
                .to_string()
        },
    );
    if file.document().is_some() {
        format!("{path}*")
    } else {
        path
    }
}

/// The 1-based line and column of the start of `range` in `text`, `-` without a range.
fn position(text: &str, range: Option<backseat_base::TextRange>) -> String {
    let Some(range) = range else {
        return "-".to_owned();
    };
    let offset = usize::try_from(u32::from(range.start())).unwrap();
    let before = text.get(..offset).unwrap();
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() + 1;
    format!("{line}:{column}")
}

/// A shown publication.
fn publication(file: &str, version: Option<i32>, diagnostics: &[&str]) -> Shown {
    Shown {
        file: file.to_owned(),
        version,
        diagnostics: diagnostics.iter().map(|&text| text.to_owned()).collect(),
    }
}

/// The logs of `outputs`.
fn logs(outputs: &[Output]) -> Vec<String> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Log(message) => Some(message.clone()),
            Output::Publish(_) | Output::Answer { .. } => None,
        })
        .collect()
}

/// The publications of `outputs` by file, sorted.
fn by_file(tree: &Tree, outputs: &[Output]) -> BTreeMap<String, Shown> {
    shown(tree, outputs)
        .into_iter()
        .map(|shown| (shown.file.clone(), shown))
        .collect()
}

/// The project file of the demo project.
const PROJECT: &str = "project shapes_demo;\n";

/// A valid entry module.
const MAIN: &str = "function main() ~> I32 {\n    0\n}\n";

/// A tree with the project `demo`: `project.bs` and `src/main.bs`.
fn demo() -> Tree {
    let tree = Tree::new();
    tree.file("demo/project.bs", PROJECT)
        .file("demo/src/main.bs", MAIN);
    tree
}

#[test]
fn opening_a_module_analyzes_its_project_and_publishes_for_every_file() {
    let tree = demo();
    tree.file(
        "demo/src/shapes.bs",
        "export function area() ~> I32 {\n    6\n}\n",
    );
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let outputs = harness.open(&main, MAIN, 1);
    // The syntax diagnostics at once.
    assert_eq!(
        shown(&tree, &outputs),
        [publication("demo/src/main.bs*", Some(1), &[])]
    );
    assert_eq!(
        harness.workspace.membership(&DocumentId::new(uri(&main))),
        Some(&Membership::Project {
            directory: tree.path("demo")
        })
    );
    assert_eq!(
        harness.workspace.projects().collect::<Vec<_>>(),
        [&ProjectId::Directory(tree.path("demo"))]
    );
    // The full set for every file of the project on completion: the open one with its version,
    // the others without.
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/project.bs", None, &[]),
            publication("demo/src/main.bs*", Some(1), &[]),
            publication("demo/src/shapes.bs", None, &[]),
        ]
    );
}

#[test]
fn diagnostics_are_placed_in_the_file_of_their_primary_label_with_related_locations_elsewhere() {
    let tree = demo();
    tree.file("demo/src/census.bs", "function helper() ~> I32 { 1 }\n");
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let text = "import census::helper;\n\nfunction main() ~> I32 {\n    helper()\n}\n";
    harness.open(&main, text, 1);
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    let main_diagnostics = &files["demo/src/main.bs*"];
    assert_eq!(main_diagnostics.version, Some(1));
    assert_eq!(
        main_diagnostics.diagnostics.len(),
        1,
        "{main_diagnostics:?}"
    );
    let diagnostic = &main_diagnostics.diagnostics[0];
    assert!(
        diagnostic.starts_with("E0067 ") && diagnostic.contains("@ 1:16"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("[demo/src/census.bs @ 1:10: declared here without `export`]"),
        "{diagnostic}"
    );
    // Nothing is published for it on `census.bs`.
    assert_eq!(
        files["demo/src/census.bs"],
        publication("demo/src/census.bs", None, &[])
    );
}

#[test]
fn diagnostics_without_location_are_published_on_project_bs() {
    let tree = demo();
    tree.file("demo/src/My-Shapes.bs", "function f() ~> I32 { 0 }\n");
    let mut harness = Harness::new();
    let bad = tree.path("demo/src/My-Shapes.bs");
    // A document that the walk does not make a module belongs to the project, but gets only
    // its syntax diagnostics.
    let outputs = harness.open(&bad, "function f() ~> I32 { 0 ", 1);
    assert_eq!(shown(&tree, &outputs).len(), 1);
    assert_eq!(shown(&tree, &outputs)[0].diagnostics.len(), 1);
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["demo/project.bs", "demo/src/main.bs"]
    );
    assert_eq!(
        files["demo/project.bs"].diagnostics,
        ["E0064 the file name `My-Shapes.bs` is not a valid module name @ -"]
    );
}

#[test]
fn a_load_error_is_published_on_project_bs_and_logged() {
    let tree = demo();
    tree.file("demo/src/bad.bs", "");
    std::fs::write(tree.path("demo/src/bad.bs"), [0xFF]).unwrap();
    let mut harness = Harness::new();
    harness.open(&tree.path("demo/src/main.bs"), MAIN, 1);
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [publication(
            "demo/project.bs",
            None,
            &[
                "E0028 the source file src/bad.bs is not valid UTF-8: invalid utf-8 sequence of 1 bytes from index 0 @ -"
            ]
        )]
    );
    let logs = logs(&outputs);
    assert_eq!(logs.len(), 1);
    assert!(
        logs[0].starts_with("cannot load the project in ")
            && logs[0].contains("[E0028] the source file src/bad.bs"),
        "{logs:?}"
    );
}

#[test]
fn diagnostics_in_injected_code_land_in_the_file_of_the_literal() {
    let tree = demo();
    let mut harness = Harness::new();
    let text = "comptime {\n    inject(`{\n        function answer() ~> I32 {\n            missing()\n        }\n    }`);\n}\n\nfunction main() ~> I32 {\n    0\n}\n";
    harness.open(&tree.path("demo/src/main.bs"), text, 1);
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    let diagnostics = &files["demo/src/main.bs*"].diagnostics;
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].starts_with("E0005 cannot find `missing` in this file @ 4:13"),
        "{diagnostics:?}"
    );
    // The injection labels are related information in the same file.
    assert!(
        diagnostics[0].ends_with(
            "[demo/src/main.bs* @ 2:5: injected here] [demo/src/main.bs* @ 1:1: injected by \
             this compile-time block]"
        ),
        "{diagnostics:?}"
    );
}

#[test]
fn an_open_document_takes_the_place_of_its_file_and_an_unsaved_module_is_a_module() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let shapes = tree.path("demo/src/shapes.bs");
    let text = "import shapes::area;\n\nfunction main() ~> I32 {\n    area()\n}\n";
    harness.open(&main, text, 1);
    let outputs = harness.settle();
    // `shapes` does not exist yet: `E0066` (no module of that path).
    let files = by_file(&tree, &outputs);
    assert!(
        files["demo/src/main.bs*"].diagnostics[0].starts_with("E0066 "),
        "{files:?}"
    );
    // A new file, not saved yet, is a module.
    harness.open(&shapes, "export function area() ~> I32 {\n    6\n}\n", 1);
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/project.bs", None, &[]),
            publication("demo/src/main.bs*", Some(1), &[]),
            publication("demo/src/shapes.bs*", Some(1), &[]),
        ]
    );
}

#[test]
fn fixed_files_get_an_empty_list_and_semantic_diagnostics_of_other_files_stay_until_replaced() {
    let tree = demo();
    tree.file(
        "demo/src/census.bs",
        "function helper() ~> I32 {\n    unknown\n}\n",
    );
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(&main, MAIN, 1);
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(files["demo/src/census.bs"].diagnostics.len(), 1);
    // An edit publishes the edited document's syntax diagnostics at once, nothing for
    // `census.bs`, whose diagnostics stay.
    let outputs = harness.change(&main, "function main() ~> I32 {\n    1\n}\n", 2);
    assert_eq!(
        shown(&tree, &outputs),
        [publication("demo/src/main.bs*", Some(2), &[])]
    );
    // The file is fixed on disk: a watched change analyzes the project again, and its list
    // is empty.
    tree.file(
        "demo/src/census.bs",
        "function helper() ~> I32 {\n    1\n}\n",
    );
    harness.settle();
    let outputs = harness
        .workspace
        .files_changed([tree.path("demo/src/census.bs")]);
    assert_eq!(outputs, []);
    let outputs = harness.settle();
    assert_eq!(
        by_file(&tree, &outputs)["demo/src/census.bs"],
        publication("demo/src/census.bs", None, &[])
    );
    // A deleted file that had diagnostics gets an empty list.
    tree.file(
        "demo/src/census.bs",
        "function helper() ~> I32 {\n    unknown\n}\n",
    );
    harness
        .workspace
        .files_changed([tree.path("demo/src/census.bs")]);
    let outputs = harness.settle();
    assert_eq!(
        by_file(&tree, &outputs)["demo/src/census.bs"]
            .diagnostics
            .len(),
        1
    );
    std::fs::remove_file(tree.path("demo/src/census.bs")).unwrap();
    harness
        .workspace
        .files_changed([tree.path("demo/src/census.bs")]);
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/src/census.bs", None, &[]),
            publication("demo/project.bs", None, &[]),
            publication("demo/src/main.bs*", Some(2), &[]),
        ]
    );
}

#[test]
fn a_watched_change_of_an_open_file_or_outside_the_project_is_ignored() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(&main, MAIN, 1);
    harness.settle();
    assert_eq!(harness.workspace.files_changed([main.clone()]), []);
    assert_eq!(
        harness
            .workspace
            .files_changed([tree.path("other/src/a.bs")]),
        []
    );
    assert!(harness.quiet());
    // A change below the project directory, also outside `src/`, analyzes it again.
    harness.workspace.files_changed([tree.path("demo/src")]);
    assert_eq!(harness.settle().len(), 2);
}

#[test]
fn closing_the_last_document_clears_the_diagnostics_and_stops_the_worker() {
    let tree = demo();
    tree.file(
        "demo/src/census.bs",
        "function helper() ~> I32 {\n    unknown\n}\n",
    );
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let census = tree.path("demo/src/census.bs");
    harness.open(&main, MAIN, 1);
    harness.settle();
    harness.open(&census, "function helper() ~> I32 {\n    unknown\n}\n", 1);
    harness.settle();
    // Closing one document analyzes the project again; the closed file is read from disk and
    // keeps its diagnostics until the analysis replaces them.
    let outputs = harness.close(&census);
    assert!(outputs.is_empty(), "{outputs:?}");
    let outputs = harness.settle();
    assert_eq!(
        by_file(&tree, &outputs)["demo/src/census.bs"]
            .diagnostics
            .len(),
        1
    );
    // Closing the last one clears every file that has diagnostics.
    let outputs = harness.close(&main);
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/src/census.bs", None, &[]),
            publication("demo/src/main.bs*", None, &[]),
        ]
    );
    assert_eq!(harness.workspace.projects().count(), 0);
    assert!(harness.quiet());
}

#[test]
fn a_document_inside_a_project_directory_but_outside_src_gets_syntax_diagnostics_only() {
    let tree = demo();
    let mut harness = Harness::new();
    let readme = tree.path("demo/tests/a.bs");
    let outputs = harness.open(&readme, "import x;\nfunction f() ~> I32 { ", 1);
    let shown_outputs = shown(&tree, &outputs);
    assert_eq!(shown_outputs.len(), 1);
    assert_eq!(shown_outputs[0].diagnostics.len(), 1, "{shown_outputs:?}");
    assert_eq!(
        harness.workspace.membership(&DocumentId::new(uri(&readme))),
        Some(&Membership::SyntaxOnly)
    );
    assert_eq!(harness.workspace.projects().count(), 0);
    assert!(harness.quiet());
    assert_eq!(
        shown(&tree, &harness.close(&readme)),
        [publication("demo/tests/a.bs*", None, &[])]
    );
}

#[test]
fn a_file_outside_every_project_is_a_single_file_with_its_own_worker() {
    let tree = Tree::new();
    let mut harness = Harness::new();
    let scratch = tree.path("notes/scratch.bs");
    harness.open(
        &scratch,
        "import shapes::Point;\n\nfunction main() ~> I32 {\n    0\n}\n",
        3,
    );
    assert_eq!(
        harness.workspace.projects().collect::<Vec<_>>(),
        [&ProjectId::SingleFile(DocumentId::new(uri(&scratch)))]
    );
    let outputs = harness.settle();
    let shown_outputs = shown(&tree, &outputs);
    assert_eq!(shown_outputs.len(), 1);
    assert_eq!(shown_outputs[0].version, Some(3));
    assert!(
        shown_outputs[0].diagnostics[0].starts_with("E0065 "),
        "{shown_outputs:?}"
    );
    assert_eq!(
        shown(&tree, &harness.close(&scratch)),
        [publication("notes/scratch.bs*", None, &[])]
    );
    assert_eq!(harness.workspace.projects().count(), 0);
}

#[test]
fn the_operator_set_builder_diagnostics_are_published_with_the_module() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.open(
        &main,
        "import digits::operator <>;\n\nfunction main() ~> I32 {\n    0\n}\n",
        1,
    );
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    let diagnostics = &files["demo/src/main.bs*"].diagnostics;
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.starts_with("E0066 no module `digits` in this project")),
        "{diagnostics:?}"
    );
}

#[test]
fn an_untitled_document_is_a_single_file_named_by_its_identifier() {
    let mut harness = Harness::new();
    let id = DocumentId::new("untitled:Untitled-1");
    harness
        .workspace
        .open(
            &id,
            None,
            "function main() ~> I32 {\n    x\n}\n",
            DocumentVersion::new(1),
        )
        .unwrap();
    let outputs = harness.settle();
    let Output::Publish(publication) = &outputs[0] else {
        panic!("{outputs:?}");
    };
    assert_eq!(publication.file().path(), None);
    assert_eq!(publication.file().document(), Some(&id));
    assert_eq!(publication.diagnostics().len(), 1);
    assert_eq!(
        harness.workspace.document(&id).unwrap().kind(),
        DocumentKind::SourceFile
    );
}

#[test]
fn project_bs_is_a_project_file_of_its_own_directory_and_an_input_of_the_project() {
    let tree = demo();
    let mut harness = Harness::new();
    let project = tree.path("demo/project.bs");
    harness.open(&project, PROJECT, 1);
    let id = DocumentId::new(uri(&project));
    assert_eq!(
        harness.workspace.document(&id).unwrap().kind(),
        DocumentKind::ProjectFile
    );
    harness.settle();
    // An edit of `project.bs` is a change of the project's input.
    harness.change(&project, "project ;\n", 2);
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(files["demo/project.bs*"].version, Some(2));
    assert!(
        files["demo/project.bs*"]
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.starts_with("E0021 ")),
        "{files:?}"
    );
}

#[test]
fn nested_projects_publish_only_the_diagnostics_of_a_documents_own_project() {
    let tree = Tree::new();
    tree.file("root/project.bs", "project root;\n")
        .file("root/src/main.bs", MAIN)
        .file("root/src/vendor/project.bs", "project vendor;\n")
        .file(
            "root/src/vendor/src/a.bs",
            "function a() ~> I32 {\n    0\n}\n",
        );
    let mut harness = Harness::new();
    harness.open(&tree.path("root/src/main.bs"), MAIN, 1);
    let outputs = harness.settle();
    // `root` reads `vendor::project` (with `E0063`) and `vendor::src::a` as its modules, but
    // publishes nothing on them.
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("root/project.bs", None, &[]),
            publication("root/src/main.bs*", Some(1), &[]),
        ]
    );
    // The nested project file belongs to `vendor`, parsed as a project file.
    let nested = tree.path("root/src/vendor/project.bs");
    harness.open(&nested, "project vendor;\n", 1);
    let id = DocumentId::new(uri(&nested));
    assert_eq!(
        harness.workspace.membership(&id),
        Some(&Membership::Project {
            directory: tree.path("root/src/vendor")
        })
    );
    assert_eq!(
        harness.workspace.document(&id).unwrap().kind(),
        DocumentKind::ProjectFile
    );
    // Both projects are analyzed again (the file is an input of both); each publishes its own
    // files.
    let mut files = by_file(&tree, &harness.settle());
    files.extend(by_file(&tree, &harness.settle()));
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [
            "root/project.bs",
            "root/src/main.bs*",
            "root/src/vendor/project.bs*",
            "root/src/vendor/src/a.bs"
        ]
    );
    // `vendor` has no `main`: `E0001` on its own `project.bs`.
    assert_eq!(
        files["root/src/vendor/project.bs*"].diagnostics,
        ["E0001 no `main` function found @ 1:1"]
    );
    assert!(
        files
            .iter()
            .filter(|(file, _)| *file != "root/src/vendor/project.bs*")
            .all(|(_, publication)| publication.diagnostics.is_empty()),
        "{files:?}"
    );
}

#[test]
fn creating_or_deleting_a_project_file_finds_the_project_of_every_document_again() {
    let tree = Tree::new();
    tree.file("demo/src/main.bs", MAIN);
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let id = DocumentId::new(uri(&main));
    harness.open(&main, MAIN, 1);
    assert_eq!(
        harness.workspace.membership(&id),
        Some(&Membership::SingleFile)
    );
    harness.settle();
    // `project.bs` appears: the document leaves its single-file project, which stops, and joins
    // the project.
    tree.file("demo/project.bs", PROJECT);
    let outputs = harness
        .workspace
        .files_changed([tree.path("demo/project.bs")]);
    assert!(outputs.is_empty(), "{outputs:?}");
    assert_eq!(
        harness.workspace.projects().collect::<Vec<_>>(),
        [&ProjectId::Directory(tree.path("demo"))]
    );
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/project.bs", None, &[]),
            publication("demo/src/main.bs*", Some(1), &[]),
        ]
    );
    // It disappears: back to a single file.
    std::fs::remove_file(tree.path("demo/project.bs")).unwrap();
    harness
        .workspace
        .files_changed([tree.path("demo/project.bs")]);
    assert_eq!(
        harness.workspace.membership(&id),
        Some(&Membership::SingleFile)
    );
    let outputs = harness.settle();
    assert_eq!(
        shown(&tree, &outputs),
        [publication("demo/src/main.bs*", Some(1), &[])]
    );
}

#[test]
fn a_document_that_moves_into_a_syntax_only_place_republishes_its_syntax_diagnostics() {
    let tree = Tree::new();
    tree.file("demo/tests/a.bs", "function main() ~> I32 {\n    x\n}\n");
    let mut harness = Harness::new();
    let file = tree.path("demo/tests/a.bs");
    harness.open(&file, "function main() ~> I32 {\n    x\n}\n", 1);
    let outputs = harness.settle();
    // As a single file, it has a semantic error.
    assert_eq!(shown(&tree, &outputs)[0].diagnostics.len(), 1);
    tree.file("demo/project.bs", PROJECT);
    let outputs = harness
        .workspace
        .files_changed([tree.path("demo/project.bs")]);
    assert_eq!(
        harness.workspace.membership(&DocumentId::new(uri(&file))),
        Some(&Membership::SyntaxOnly)
    );
    assert_eq!(
        shown(&tree, &outputs),
        [
            publication("demo/tests/a.bs*", Some(1), &[]),
            publication("demo/tests/a.bs*", Some(1), &[]),
        ]
    );
}

#[test]
fn an_edit_during_a_paused_analysis_cancels_it_and_the_next_publishes_the_new_version() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    harness.hooks.pause_at(PausePoint::AfterLoading);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    // Syntax services are answered while the analysis is paused.
    let id = DocumentId::new(uri(&main));
    assert_eq!(harness.workspace.document(&id).unwrap().symbols().len(), 1);
    let outputs = harness.change(&main, "function main() ~> I32 {\n    y\n}\n", 2);
    assert_eq!(shown(&tree, &outputs).len(), 1);
    harness.hooks.resume();
    // The canceled analysis publishes nothing; the next one publishes version 2.
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(files["demo/src/main.bs*"].version, Some(2));
    assert_eq!(files["demo/src/main.bs*"].diagnostics.len(), 1);
    assert!(harness.quiet());
}

#[test]
fn an_edit_cancels_a_long_analysis_the_example_of_decision_0028() {
    let tree = demo();
    let census = "import shapes::Point;\n\nfunction spin(n: I32) ~> I32 {\n    spin(n)\n}\n\nexport function count() ~> I32 {\n    Point::fields()\n}\n\ncomptime {\n    spin(0);\n}\n";
    tree.file("demo/src/census.bs", census).file(
        "demo/src/shapes.bs",
        "export class Point {\n    x: I32;\n\n    function fields() ~> I32 {\n        2\n    }\n}\n",
    );
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    // The worker's own check is passed; semantic analysis finds the flag.
    harness.hooks.pause_at(PausePoint::BeforeAnalysis);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    harness.change(&main, "function main() ~> I32 {\n    z\n}\n", 2);
    harness.hooks.resume();
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(files["demo/src/main.bs*"].version, Some(2));
    assert_eq!(files["demo/src/main.bs*"].diagnostics.len(), 1);
    let census_diagnostics = &files["demo/src/census.bs"].diagnostics;
    assert_eq!(census_diagnostics.len(), 1, "{census_diagnostics:?}");
    assert!(
        census_diagnostics[0].starts_with(
            "E0043 compile-time evaluation exceeded the call depth limit of 1024 @ 11:1"
        ),
        "{census_diagnostics:?}"
    );
    assert!(harness.quiet());
}

#[test]
fn an_edit_during_a_pause_inside_an_evaluation_cancels_it_and_the_next_publishes_the_new_version() {
    let tree = demo();
    let census = "import shapes::Point;\n\nfunction spin(n: I32) ~> I32 {\n    spin(n)\n}\n\nexport function count() ~> I32 {\n    Point::fields()\n}\n\ncomptime {\n    spin(0);\n}\n";
    tree.file("demo/src/census.bs", census).file(
        "demo/src/shapes.bs",
        "export class Point {\n    x: I32;\n\n    function fields() ~> I32 {\n        2\n    }\n}\n",
    );
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    // The block's evaluation of the endless recursion pauses when the host has served `spin`
    // to the interpreter, which then finds the flag before its next step.
    harness.hooks.pause_at(PausePoint::InEvaluation);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    // The edit publishes the new version's syntax diagnostics at once.
    let outputs = harness.change(&main, "function main() ~> I32 {\n    z\n}\n", 2);
    assert_eq!(
        shown(&tree, &outputs),
        [publication("demo/src/main.bs*", Some(2), &[])]
    );
    harness.hooks.resume();
    // The canceled analysis publishes nothing; the first publications are the next analysis's.
    let outputs = harness.settle();
    let files = by_file(&tree, &outputs);
    assert_eq!(files["demo/src/main.bs*"].version, Some(2));
    assert_eq!(files["demo/src/main.bs*"].diagnostics.len(), 1);
    let census_diagnostics = &files["demo/src/census.bs"].diagnostics;
    assert_eq!(census_diagnostics.len(), 1, "{census_diagnostics:?}");
    assert!(
        census_diagnostics[0].starts_with(
            "E0043 compile-time evaluation exceeded the call depth limit of 1024 @ 11:1"
        ),
        "{census_diagnostics:?}"
    );
    assert!(harness.quiet());
}

#[test]
fn a_request_during_an_analysis_is_answered_from_the_next_completed_one() {
    let tree = demo();
    tree.file("demo/src/shapes.bs", "");
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let id = DocumentId::new(uri(&main));
    harness.hooks.pause_at(PausePoint::AfterLoading);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    let Requested::Pending(token) = harness.workspace.request(&id, Query::ModulePaths) else {
        panic!("the request should wait for the worker");
    };
    harness.hooks.resume();
    let mut answer = None;
    for _ in 0..2 {
        for output in harness.next() {
            if let Output::Answer {
                request,
                answer: given,
            } = output
            {
                assert_eq!(request, token);
                answer = given;
            }
        }
    }
    assert_eq!(
        answer,
        Some(Answer::ModulePaths(vec![
            "main".to_owned(),
            "shapes".to_owned()
        ]))
    );
    // Once the analysis completed, a request is answered at once from its database.
    let Requested::Pending(token) = harness.workspace.request(&id, Query::ModulePaths) else {
        panic!("the request should go to the worker");
    };
    assert!(matches!(
        harness.next().as_slice(),
        [Output::Answer { request, answer: Some(_) }] if *request == token
    ));
}

#[test]
fn a_request_still_waiting_when_the_worker_stops_gets_an_empty_answer() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let id = DocumentId::new(uri(&main));
    harness.hooks.pause_at(PausePoint::AfterLoading);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    let Requested::Pending(token) = harness.workspace.request(&id, Query::ModulePaths) else {
        panic!("the request should wait for the worker");
    };
    harness.close(&main);
    harness.hooks.resume();
    assert_eq!(
        harness.settle(),
        [Output::Answer {
            request: token,
            answer: None
        }]
    );
    // Without a project, a request cannot be answered.
    assert_eq!(
        harness.workspace.request(&id, Query::ModulePaths),
        Requested::Unanswerable
    );
    let readme = tree.path("demo/README.bs");
    harness.open(&readme, "", 1);
    assert_eq!(
        harness
            .workspace
            .request(&DocumentId::new(uri(&readme)), Query::ModulePaths),
        Requested::Unanswerable
    );
}

#[test]
fn a_panicking_analysis_is_logged_as_an_internal_error_and_the_next_change_analyzes_again() {
    let tree = demo();
    let mut harness = Harness::new();
    let main = tree.path("demo/src/main.bs");
    let id = DocumentId::new(uri(&main));
    harness.hooks.panic_at(PausePoint::BeforeAnalysis);
    harness.hooks.pause_at(PausePoint::AfterLoading);
    harness.open(&main, MAIN, 1);
    assert!(harness.hooks.wait_until_paused(TIMEOUT));
    let Requested::Pending(token) = harness.workspace.request(&id, Query::ModulePaths) else {
        panic!("the request should wait for the worker");
    };
    harness.hooks.resume();
    let outputs = harness.settle();
    assert_eq!(
        logs(&outputs),
        [format!(
            "internal compiler error (E0034) in the analysis of the project in {}: a test \
             panicked the analysis at BeforeAnalysis",
            tree.path("demo").display()
        )]
    );
    assert_eq!(shown(&tree, &outputs), []);
    // The waiting request is answered with nothing.
    assert_eq!(
        harness.settle(),
        [Output::Answer {
            request: token,
            answer: None
        }]
    );
    // The server stays usable.
    harness.change(&main, MAIN, 2);
    let outputs = harness.settle();
    assert_eq!(
        by_file(&tree, &outputs)["demo/src/main.bs*"].version,
        Some(2)
    );
}

#[test]
fn project_info_names_the_directory_the_name_and_the_executable() {
    let tree = demo();
    let mut harness = Harness::new();
    let info = harness
        .workspace
        .project_info(&tree.path("demo/src/main.bs"))
        .unwrap();
    assert_eq!(info.directory(), tree.path("demo"));
    assert_eq!(info.name(), Some("shapes_demo"));
    assert_eq!(info.executable(), Some(tree.path("demo/build/shapes_demo")));
    // The open `project.bs` is read, not the file on disk.
    harness.open(&tree.path("demo/project.bs"), "project renamed;\n", 1);
    let info = harness
        .workspace
        .project_info(&tree.path("demo/src/main.bs"))
        .unwrap();
    assert_eq!(info.name(), Some("renamed"));
    assert_eq!(
        harness.workspace.project_info(&tree.path("demo/README.bs")),
        None
    );
    assert_eq!(harness.workspace.project_info(&tree.path("x.bs")), None);
}

#[test]
fn rejected_document_operations_change_nothing() {
    let mut harness = Harness::new();
    let id = DocumentId::new("untitled:a");
    harness
        .workspace
        .open(&id, None, "", DocumentVersion::new(1))
        .unwrap();
    assert!(matches!(
        harness
            .workspace
            .open(&id, None, "", DocumentVersion::new(1)),
        Err(DocumentError::AlreadyOpen(_))
    ));
    assert!(matches!(
        harness.workspace.change(&id, "", DocumentVersion::new(1)),
        Err(DocumentError::VersionNotIncreasing { .. })
    ));
    let other = DocumentId::new("untitled:b");
    assert!(matches!(
        harness.workspace.close(&other),
        Err(DocumentError::NotOpen(_))
    ));
    assert_eq!(harness.workspace.membership(&other), None);
    assert_eq!(harness.workspace.projects().count(), 1);
    let _ = Workspace::default();
}

/// Sends `query` for the open file `path` and waits for its answer.
fn answer_of(harness: &mut Harness, path: &Path, query: Query) -> Option<Answer> {
    let Requested::Pending(token) = harness
        .workspace
        .request(&DocumentId::new(uri(path)), query)
    else {
        panic!("the request should go to the worker");
    };
    loop {
        for output in harness.next() {
            if let Output::Answer { request, answer } = output {
                assert_eq!(request, token);
                return answer;
            }
        }
    }
}

/// A quick fix as the tests show it: its title, the edited files with their versions and edits
/// (`line:column "text"`), and the number of the diagnostics that it fixes.
type ShownFix = (String, Vec<(String, Option<i32>, Vec<String>)>, usize);

/// The quick fixes at the byte range `start..end` of the open file `path`, each as its title,
/// the edited files (relative to the tree, `*` for an open document) with their versions and
/// edits, and the number of the diagnostics that it fixes.
fn quick_fixes_at(
    harness: &mut Harness,
    tree: &Tree,
    path: &Path,
    start: u32,
    end: u32,
) -> Vec<ShownFix> {
    let query = Query::QuickFixes {
        document: DocumentId::new(uri(path)),
        range: backseat_base::TextRange::new(start.into(), end.into()),
    };
    let Some(Answer::QuickFixes(fixes)) = answer_of(harness, path, query) else {
        panic!("quick fixes expected");
    };
    fixes
        .iter()
        .map(|fix| {
            let edits = fix
                .edits()
                .iter()
                .map(|file| {
                    let edits = file
                        .edits()
                        .iter()
                        .map(|edit| {
                            format!(
                                "{} {:?}",
                                position(file.text(), Some(edit.range())),
                                edit.new_text()
                            )
                        })
                        .collect();
                    (
                        name(tree, file.file()),
                        file.version().map(DocumentVersion::get),
                        edits,
                    )
                })
                .collect();
            (fix.title().to_owned(), edits, fix.diagnostics().len())
        })
        .collect()
}

#[test]
fn quick_fixes_add_the_imports_of_the_example_of_decision_0028() {
    let census = "// src/census.bs\nexport function count() ~> I32 {\n    Point::fields()\n}\n";
    let point = "export class Point {\n    x: I32;\n}\n";
    let tree = demo();
    tree.file("demo/src/census.bs", census)
        .file("demo/src/shapes.bs", point);
    let mut harness = Harness::new();
    let path = tree.path("demo/src/census.bs");
    harness.open(&path, census, 4);
    harness.settle();
    // At the cursor before `Point` (3:5) and on all of it.
    let at = u32::try_from(census.find("Point").unwrap()).unwrap();
    let expected = vec![(
        "import `Point` from `shapes`".to_owned(),
        vec![(
            "demo/src/census.bs*".to_owned(),
            Some(4),
            vec!["1:1 \"import shapes::Point;\\n\\n\"".to_owned()],
        )],
        1,
    )];
    assert_eq!(quick_fixes_at(&mut harness, &tree, &path, at, at), expected);
    assert_eq!(
        quick_fixes_at(&mut harness, &tree, &path, at, at + 5),
        expected
    );
    // Not on the declaration's line.
    assert_eq!(quick_fixes_at(&mut harness, &tree, &path, 17, 20), []);

    // With a second exporting module, one fix per module (none is preferred).
    tree.file("demo/src/geometry/shapes.bs", point);
    harness
        .workspace
        .files_changed([tree.path("demo/src/geometry/shapes.bs")]);
    harness.settle();
    let titles: Vec<String> = quick_fixes_at(&mut harness, &tree, &path, at, at)
        .into_iter()
        .map(|(title, _, _)| title)
        .collect();
    assert_eq!(
        titles,
        [
            "import `Point` from `geometry::shapes`",
            "import `Point` from `shapes`"
        ]
    );
}

#[test]
fn a_single_file_has_no_quick_fixes() {
    let tree = Tree::new();
    let text = "function main() ~> I32 {\n    count()\n}\n";
    tree.file("alone.bs", text);
    let mut harness = Harness::new();
    let path = tree.path("alone.bs");
    harness.open(&path, text, 1);
    harness.settle();
    assert_eq!(quick_fixes_at(&mut harness, &tree, &path, 0, 40), []);
}
