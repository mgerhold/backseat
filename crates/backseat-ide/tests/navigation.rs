//! Hover and go-to-definition (decision 0028-ide-semantic-services, §8, §9, §16; #410) on
//! in-memory projects: the modules are open documents, which take the place of files that do
//! not exist on disk (only `project.bs` does), with cursor markers in their texts. The answers
//! are snapshots: the hover text in Markdown with links to `file:///ROOT/…`, and the location of
//! the definition.
#![cfg(test)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use backseat_base::{LineIndex, TextSize};
use backseat_ide::{
    Answer, DocumentId, DocumentVersion, FileName, Output, Query, Requested, Workspace,
};
use tempfile::TempDir;

/// The cursor marker in the texts of the tests.
const CURSOR: &str = "⌖";

/// The longest time a test waits for a worker.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A workspace whose documents live below a temporary directory.
struct Session {
    /// The directory.
    root: TempDir,
    /// The workspace.
    workspace: Workspace,
    /// The open documents: path relative to the root, text without markers, and the offsets
    /// of the markers.
    documents: Vec<(String, String, Vec<TextSize>)>,
}

impl Session {
    /// A project in memory: `project.bs` on disk, and the modules `modules` (paths relative to
    /// `src/` and texts with cursor markers) as open documents without files.
    fn project(modules: &[(&str, &str)]) -> Self {
        let root = TempDir::new().unwrap();
        std::fs::write(root.path().join("project.bs"), "project shapes_demo;\n").unwrap();
        let mut session = Self {
            root,
            workspace: Workspace::new(),
            documents: Vec::new(),
        };
        for (path, text) in modules {
            session.open(&format!("src/{path}"), text);
        }
        session
    }

    /// A single file, outside every project.
    fn single(name: &str, text: &str) -> Self {
        let mut session = Self {
            root: TempDir::new().unwrap(),
            workspace: Workspace::new(),
            documents: Vec::new(),
        };
        session.open(name, text);
        session
    }

    /// Opens the document `relative` with `text`, whose markers are removed.
    fn open(&mut self, relative: &str, text: &str) {
        let mut stripped = String::new();
        let mut cursors = Vec::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(CURSOR) {
            stripped.push_str(before);
            cursors.push(TextSize::new(u32::try_from(stripped.len()).unwrap()));
            rest = after;
        }
        stripped.push_str(rest);
        let path = self.root.path().join(relative);
        self.workspace
            .open(
                &DocumentId::new(uri(&path)),
                Some(path),
                &stripped,
                DocumentVersion::new(1),
            )
            .unwrap();
        self.documents
            .push((relative.to_owned(), stripped, cursors));
    }

    /// The answer to `query` about the document `relative`.
    fn ask(&mut self, relative: &str, query: Query) -> Option<Answer> {
        let id = DocumentId::new(uri(&self.root.path().join(relative)));
        let Requested::Pending(token) = self.workspace.request(&id, query) else {
            panic!("the request about {relative} should go to a worker");
        };
        let events = self.workspace.events();
        loop {
            let event = events
                .recv_timeout(TIMEOUT)
                .expect("a worker should report");
            for output in self.workspace.handle(event) {
                if let Output::Answer { request, answer } = output
                    && request == token
                {
                    return answer;
                }
            }
        }
    }

    /// The URI of a file of an answer, with the root written as `ROOT`.
    fn uri(&self, file: &FileName) -> String {
        file.path().map_or_else(
            || {
                file.document()
                    .map(|id| id.as_str().to_owned())
                    .unwrap_or_default()
            },
            |path| {
                let relative = path.strip_prefix(self.root.path()).unwrap_or(path);
                format!("file:///ROOT/{}", relative.display())
            },
        )
    }

    /// Hover and go-to-definition at every cursor, in a readable form.
    fn at_cursors(&mut self) -> String {
        let cursors: Vec<(String, String, TextSize)> = self
            .documents
            .iter()
            .flat_map(|(path, text, cursors)| {
                cursors
                    .iter()
                    .map(|&offset| (path.clone(), text.clone(), offset))
            })
            .collect();
        let mut report = Vec::new();
        for (path, text, offset) in cursors {
            let at = LineIndex::new(&text).unwrap().line_col(offset).unwrap();
            let mut entry = format!("## {path}:{at}\n");
            match self.ask(&path, Query::Hover(offset)) {
                Some(Answer::Hover(hover)) => {
                    let range = hover.range();
                    let name = text
                        .get(usize::from(range.start())..usize::from(range.end()))
                        .unwrap();
                    writeln!(entry, "hover on `{name}`:").unwrap();
                    entry.push_str(&hover.markdown(&|file| self.uri(file)));
                }
                None => entry.push_str("hover: null\n"),
                Some(other) => panic!("unexpected answer {other:?}"),
            }
            match self.ask(&path, Query::Definition(offset)) {
                Some(Answer::Definition(location)) => {
                    let at = LineIndex::new(location.text())
                        .unwrap()
                        .line_col(location.range().start())
                        .unwrap();
                    let name = location
                        .text()
                        .get(
                            usize::from(location.range().start())
                                ..usize::from(location.range().end()),
                        )
                        .unwrap();
                    writeln!(
                        entry,
                        "definition: {}:{at} `{name}`",
                        self.uri(location.file())
                    )
                    .unwrap();
                }
                None => entry.push_str("definition: null\n"),
                Some(other) => panic!("unexpected answer {other:?}"),
            }
            report.push(entry);
        }
        report.join("\n")
    }
}

/// The `file:` URI of `path` (without percent-encoding; the tests' paths need none).
fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// The reference program of decision 0028 (`examples/shapes_demo`), with cursor markers.
const SHAPES_DEMO: [(&str, &str); 4] = [
    (
        "census.bs",
        "import shapes::Point;\n\nexport function ⌖count() ~> I32 {\n    Point::fields()\n}\n",
    ),
    (
        "derive.bs",
        "export function add_tag(⌖T: ⌖Type) ~> Unit {\n    ⌖inject(`{ ⌖tag: I32; }`);\n}\n\n\
         export function add_fields(T: Type) ~> Unit {\n    \
         inject(`{ function ⌖fields() ~> I32 { $(⌖field_count(T)) } }`);\n}\n",
    ),
    (
        "main.bs",
        "⌖import ⌖shapes::⌖Point;\n\nfunction main() ~> ⌖I32 {\n    ⌖Point::⌖fields()⌖\n}\n",
    ),
    (
        "shapes.bs",
        "import census::count;\nimport derive::add_fields;\nimport derive::add_tag;\n\n\
         init {\n    ⌖on_class_complete(⌖add_tag);\n    on_class_complete(add_fields);\n}\n\n\
         export class ⌖Point {\n    ⌖x: I32;\n    y: I32;\n}\n",
    ),
];

#[test]
fn the_reference_program_answers_the_examples_of_decision_0028() {
    let mut session = Session::project(&SHAPES_DEMO);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn every_hover_target_of_a_project_and_the_null_cases() {
    let mut session = Session::project(&[
        (
            "io.bs",
            "export unsafe extern function ⌖putchar(⌖c: I32) ~> I32;\n\n\
             export class ⌖Counter {\n    ⌖value: I32;\n    function ⌖zero() ~> I32 { 0 }\n}\n",
        ),
        (
            "main.bs",
            "import ⌖io::⌖putchar;\n\n\
             function ⌖main() ~> I32 {\n    comptime let ⌖n = ⌖read_env(`{ ⌖PORT }`);\n    \
             ⌖unsafe { ⌖putchar(⌖n) };\n    ⌖io::⌖Counter::⌖zero()⌖;\n    ⌖missing();\n    ⌖42\n}\n\n\
             function ⌖wrap(⌖c: ⌖io::Counter) ~> ⌖Unit { }\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn a_single_file_has_links_without_a_module() {
    let mut session = Session::single(
        "hover.bs",
        "class ⌖Point {\n    ⌖x: I32;\n}\n\n\
         comptime {\n    ⌖inject(`{ function ⌖made() ~> I32 { 1 } }`);\n}\n\n\
         function main() ~> I32 {\n    ⌖made()\n}\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn signatures_leave_the_attributes_out() {
    // Decision 0036, §17: the signature as written has no attributes; a path that does not
    // resolve (`derive` names nothing in a single file) has no hover and no definition.
    let mut session = Session::single(
        "attributes.bs",
        "[[⌖derive::add_tag]]\nexport class ⌖Point {\n    [[intrinsic::x]] ⌖x: I32;\n}\n\n\
         [[intrinsic::m]]\nfunction ⌖main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn attribute_paths_are_hovered_as_callees_and_name_the_origin_of_their_injections() {
    // Decision 0036, §17 (#498): an attribute's path answers as a callee does, each module
    // segment for its module; an unresolved path and an `intrinsic::` path answer nothing. A
    // member that an attribute run injected names the attribute unit and the handler, here and
    // in the class's member list.
    let mut session = Session::project(&[
        (
            "derive.bs",
            "export function add_tag(T: Type) ~> Unit {\n    \
             inject(`{ function tag() ~> I32 { 7 } }`);\n}\n\n\
             export function add_size(T: Type) ~> Unit {\n    \
             inject(`{ function size() ~> I32 { $(field_count(T)) } }`);\n}\n",
        ),
        (
            "shapes.bs",
            "import derive::add_tag;\n\n[[⌖add_tag]]\n[[⌖derive::⌖add_size]]\n[[⌖nothing]]\n\
             [[⌖intrinsic::⌖I32]]\nexport class ⌖Point {\n    x: I32;\n}\n",
        ),
        (
            "main.bs",
            "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::⌖tag()\n}\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn a_value_known_per_call_is_hovered_as_such_and_the_name_after_a_dependent_path_has_no_target() {
    // Decision 0029-parameter-dependent-paths, §13: the binding initialized by a dependent path
    // call has the type `known per call`; the parameter `T` on the left of `::` answers as
    // usual, the name `Make` after it answers nothing, in a binding and in a type position.
    let mut session = Session::single(
        "factory.bs",
        "class Point {\n    function Make() ~> Type { I32 }\n}\n\n\
         function Wrap(T: Type) ~> Type {\n    comptime let ⌖M = ⌖T::⌖Make();\n    \
         class { inner: M; other: T::⌖Make(); }\n}\n\n\
         function main() ~> I32 {\n    comptime field_count(Wrap(Point))\n}\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn the_names_of_marked_paths_are_hovered_and_lead_to_their_definitions() {
    // Decision 0035-hygiene-bound-names, §9: each name of a marked path answers for what it
    // names, also in a path that cannot be bound (`E0086`, a marker on something that cannot
    // be bound); a plain name in the literal and an undeclared marked name answer nothing.
    let mut session = Session::project(&[
        (
            "derive.bs",
            "function helper() ~> I32 {\n    26\n}\n\n\
             export function emit(T: Type) ~> TokenSequence {\n    \
             `{ #⌖helper() + #⌖shapes::⌖Point::⌖make() + #⌖T + ⌖plain + #⌖helpr }`\n}\n",
        ),
        (
            "shapes.bs",
            "export class Point {\n    function make() ~> I32 { 1 }\n}\n",
        ),
        ("main.bs", "function main() ~> I32 {\n    0\n}\n"),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn marked_names_of_core_declarations_lead_into_the_core_document() {
    // Decision 0035-hygiene-bound-names, §9, with decision 0033: a marked name that binds a
    // declaration of `core` answers with that declaration, like its plain use outside literals.
    let mut session = Session::single(
        "bound.bs",
        "function emit() ~> TokenSequence {\n    \
         `{ #⌖I32 #⌖inject #⌖core::⌖Unit }`\n}\n\n\
         function main() ~> ⌖I32 {\n    0\n}\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn only_doc_comments_directly_above_a_declaration_appear_in_hover() {
    // Decision 0033: only `///` lines appear, not `//` or `////` lines, and only those directly
    // above the declaration; a declaration that does not start its line has none.
    let mut session = Session::single(
        "docs.bs",
        "/// The answer.\n/// Twice.\nfunction answer() ~> I32 { 42 }\n\n\
         // A plain comment.\nfunction plain() ~> I32 { 1 }\n\n\
         //// A separator.\nfunction separated() ~> I32 { 2 }\n\n\
         /// Not attached.\n\nfunction detached() ~> I32 { 3 }\n\n\
         function main() ~> I32 {\n    \
         ⌖answer();\n    ⌖plain();\n    ⌖separated();\n    ⌖detached()\n}\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn a_module_without_a_file_has_no_location() {
    let mut session = Session::project(&[
        ("a/b.bs", "export function f() ~> I32 { 1 }\n"),
        (
            "main.bs",
            "import ⌖a::b::f;\n\nfunction main() ~> I32 {\n    f()\n}\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn a_document_of_no_analyzed_project_is_not_answered() {
    let root = TempDir::new().unwrap();
    std::fs::write(root.path().join("project.bs"), "project demo;\n").unwrap();
    let path: PathBuf = root.path().join("notes/todo.bs");
    let mut workspace = Workspace::new();
    let id = DocumentId::new(uri(&path));
    workspace
        .open(
            &id,
            Some(path),
            "function f() ~> I32 { 1 }\n",
            DocumentVersion::new(1),
        )
        .unwrap();
    assert_eq!(
        workspace.request(&id, Query::Hover(TextSize::new(9))),
        Requested::Unanswerable
    );
    assert_eq!(
        workspace.request(
            &DocumentId::new("file:///nowhere.bs"),
            Query::Definition(TextSize::new(0))
        ),
        Requested::Unanswerable
    );
}

#[test]
fn operator_uses_imports_and_declarations_are_hovered_with_the_declaration() {
    // Decision 0034, §12: hover on the operator token of a use, the symbol of an operator
    // import and the symbol of a declaration shows the declaration as written with its
    // documentation; go-to-definition leads to the declaration's symbol. The name in an operand
    // keeps its answers through the expansion.
    let mut session = Session::project(&[
        (
            "digits.bs",
            "export precedence Joining;\n\n\
             /// Joins two numbers.\n\
             export infix operator ⌖<> (Joining, left) = join;\n\n\
             export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             `{ $(lhs) }`\n}\n",
        ),
        (
            "main.bs",
            "import digits::operator ⌖<>;\n\n\
             function helper() ~> I32 {\n    2\n}\n\n\
             function main() ~> I32 {\n    ⌖helper() ⌖<> 1\n}\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn the_transformer_reference_of_an_operator_declaration_leads_to_the_transformer() {
    // Decision 0034, §12: the transformer is one go-to-definition away from a use, on the
    // reference in the declaration, a name that resolves to a function, also by a path into
    // another module; the earlier segments of a path have no answer. Regression test: the
    // reference had no hover and no definition (found during the validation of Milestone 4,
    // #502).
    let mut session = Session::project(&[
        (
            "digits.bs",
            "export precedence Joining;\n\n\
             export infix operator <> (Joining, left) = ⌖join;\n\n\
             export infix operator <+> (Joining, left) = ⌖helpers::⌖join;\n\n\
             function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             lhs\n}\n",
        ),
        (
            "helpers.bs",
            "export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             rhs\n}\n",
        ),
        (
            "main.bs",
            "import digits::operator <+>;\nimport digits::operator <>;\n\n\
             function main() ~> I32 {\n    1 <> 2 <+> 3\n}\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn the_operators_of_core_lead_into_the_core_document() {
    // Decision 0034, §12, with decision 0033, §13: hover on a use of an operator of `core`,
    // active through the prelude, shows its declaration as written in `core` with its doc
    // comment and the link into `backseat-core:/core.bs`; go-to-definition leads there, in a
    // project and in a single file.
    let mut session = Session::project(&[(
        "main.bs",
        "function double(x: I32) ~> I32 {\n    x ⌖* 2\n}\n\n\
         function main() ~> I32 {\n    1 ⌖+ ⌖-2 ⌖|> double\n}\n",
    )]);
    insta::assert_snapshot!(session.at_cursors());
    let mut session = Session::single("hover.bs", "function main() ~> I32 {\n    3 ⌖- 1\n}\n");
    insta::assert_snapshot!(
        "the_operators_of_core_lead_into_the_core_document_single",
        session.at_cursors()
    );
}

#[test]
fn an_operator_use_in_a_single_file_has_a_link_without_a_module() {
    let mut session = Session::single(
        "hover.bs",
        "precedence Joining;\n\n\
         infix operator <> (Joining, left) = join;\n\n\
         function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    lhs\n}\n\n\
         function main() ~> I32 {\n    1 ⌖<> 2\n}\n",
    );
    insta::assert_snapshot!(session.at_cursors());
}

#[test]
fn an_inactive_operator_has_no_hover_and_no_definition() {
    // Decision 0034, §12: without the import, `<>` is not active in `main.bs` (`E0024`, an
    // inactive operator); its token denotes no declaration, while a name outside the failed
    // expression keeps its answers.
    let mut session = Session::project(&[
        (
            "digits.bs",
            "export precedence Joining;\n\n\
             export infix operator <> (Joining, left) = join;\n\n\
             export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             lhs\n}\n",
        ),
        (
            "main.bs",
            "function helper() ~> I32 {\n    2\n}\n\n\
             function main() ~> I32 {\n    ⌖helper();\n    1 ⌖<> 2\n}\n",
        ),
    ]);
    insta::assert_snapshot!(session.at_cursors());
}
