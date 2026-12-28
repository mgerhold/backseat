//! Tests of name resolution across the modules of a project (decision
//! 0025-modules-imports-and-the-scheduler, §3, §5–§8, §12, §21): the project
//! input of the database, module namespaces, imports, module-qualified
//! paths, the export and exposure checks and the entry point. Projects are
//! built in memory from the texts of `project.bs` and the modules.
#![cfg(test)]

use backseat_base::{ModulePath, SourceMap};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_ir::{FuncId, Program};
use backseat_sema::{CheckedBir, Database, Definition, Project, ProjectModule};
use backseat_syntax::cst::AstNode;

/// A diagnostic as the file, line and column of its primary label, its code
/// and its message.
type Pinned = (String, u32, u32, String, String);

/// A project built in memory, with its database.
struct Analyzed {
    /// The source map that holds `project.bs` and the modules.
    sources: SourceMap,
    /// The database whose input is the project.
    db: Database,
}

impl Analyzed {
    /// A project with `project shapes_demo;` and the modules `modules`, each
    /// a module path written as `a::b` and its text.
    fn new(modules: &[(&str, &str)]) -> Self {
        Self::with_project_file(Some("project shapes_demo;\n"), modules)
    }

    /// A project whose `project.bs` has the text `project_file`, if it is
    /// given, with the modules `modules`, each a module path written as `a::b`
    /// and its text. The source map holds `project.bs` first, then the
    /// modules in module-path order, as the driver adds them.
    fn with_project_file(project_file: Option<&str>, modules: &[(&str, &str)]) -> Self {
        let mut sources = SourceMap::new();
        let project_parse = project_file.map(|text| {
            let file = sources.add("project.bs", text).unwrap();
            backseat_syntax::parse_project_file(file, text, None).unwrap()
        });
        let mut modules: Vec<(ModulePath, &str)> = modules
            .iter()
            .map(|&(path, text)| (ModulePath::new(path.split("::")), text))
            .collect();
        modules.sort();
        let mut parses = Vec::new();
        for (path, text) in &modules {
            let name = format!("src/{}.bs", path.segments().join("/"));
            let file = sources.add(name, *text).unwrap();
            parses.push((path.clone(), backseat_syntax::parse(file, text).unwrap()));
        }
        let ast =
            backseat_ast::lower_project(parses.iter().map(|(path, parse)| (path.clone(), parse)))
                .unwrap();
        let mut project = Project::new(ast);
        if let Some(parse) = &project_parse {
            if let Some(declaration) = parse.project_file().declaration()
                && let Some(name) = parse.name()
            {
                let range = declaration.syntax().text_range();
                let span = backseat_base::Span::new(parse.file(), range);
                project = project.with_name(name.text(), span);
            }
            project = project.with_project_diagnostics(parse.diagnostics().clone());
        }
        for ((path, text), (_, parse)) in modules.iter().zip(&parses) {
            project = project.with_module(ProjectModule::new(
                path.clone(),
                parse.file(),
                *text,
                parse.diagnostics().clone(),
            ));
        }
        Self {
            sources,
            db: Database::from_project(project),
        }
    }

    /// A single source file with the text `text`.
    fn single(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let ast = backseat_ast::lower(&parse).unwrap();
        Self {
            sources,
            db: Database::new(text, ast, parse.diagnostics().clone()),
        }
    }

    /// The diagnostics of the project.
    fn diagnostics(&self) -> &[Diagnostic] {
        self.db.diagnostics().unwrap()
    }

    /// The file, one-based line and column of the start of `span`.
    fn at(&self, span: backseat_base::Span) -> (String, u32, u32) {
        let line_col = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        (
            self.sources.get(span.file()).unwrap().name().to_owned(),
            line_col.line() + 1,
            line_col.column() + 1,
        )
    }

    /// The diagnostics, each pinned by the position of its primary label.
    fn pinned(&self) -> Vec<Pinned> {
        self.diagnostics()
            .iter()
            .map(|diagnostic| {
                let (file, line, column) = self.at(diagnostic.primary_label().unwrap().span());
                (
                    file,
                    line,
                    column,
                    diagnostic
                        .code()
                        .map_or("", DiagnosticCode::as_str)
                        .to_owned(),
                    diagnostic.message().to_owned(),
                )
            })
            .collect()
    }

    /// The positions and messages of the secondary labels of `diagnostic`.
    fn secondary(&self, diagnostic: &Diagnostic) -> Vec<(String, u32, u32, String)> {
        diagnostic
            .secondary_labels()
            .iter()
            .map(|label| {
                let (file, line, column) = self.at(label.span());
                (file, line, column, label.message().to_owned())
            })
            .collect()
    }

    /// The codes of the diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
            .collect()
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single_diagnostic(&self) -> &Diagnostic {
        let [diagnostic] = self.diagnostics() else {
            panic!("expected one diagnostic:\n{}", self.rendered());
        };
        diagnostic
    }

    /// The diagnostics, rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.diagnostics(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The checked BIR program of the project, which must build.
    fn program(&self) -> &Program {
        match self.db.bir().unwrap() {
            CheckedBir::Built(program) => program,
            other @ (CheckedBir::HasErrors | CheckedBir::InternalError(_)) => {
                panic!("expected a BIR program: {other:?}\n{}", self.rendered())
            }
        }
    }

    /// Asserts that the project has no diagnostics and that its BIR exists.
    fn assert_builds(&self) {
        assert_eq!(self.codes(), Vec::<&str>::new(), "{}", self.rendered());
        assert!(
            matches!(self.db.bir().unwrap(), CheckedBir::Built(_)),
            "{:?}",
            self.db.bir().unwrap()
        );
    }
}

/// A pinned diagnostic.
fn pin(file: &str, line: u32, column: u32, code: &str, message: &str) -> Pinned {
    (
        file.to_owned(),
        line,
        column,
        code.to_owned(),
        message.to_owned(),
    )
}

/// The trivial entry module.
const MAIN: (&str, &str) = ("main", "function main() ~> I32 {\n    0\n}\n");

#[test]
fn imports_and_names_example() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shape::Point;
import shapes::Pointt;
import census::helper;
import census::count;

function count() ~> I32 {
    0
}

function main() ~> I32 {
    count()
}
",
        ),
        (
            "census",
            "function helper() ~> I32 {
    1
}

export function count() ~> I32 {
    helper()
}
",
        ),
        ("shapes", "export class Point {\n    x: I32;\n}\n"),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                1,
                8,
                "E0066",
                "no module `shape` in this project"
            ),
            pin(
                "src/main.bs",
                2,
                16,
                "E0066",
                "no declaration `Pointt` in module `shapes`"
            ),
            pin(
                "src/main.bs",
                3,
                16,
                "E0067",
                "function `helper` of module `census` is not exported"
            ),
            pin(
                "src/main.bs",
                6,
                10,
                "E0004",
                "the name `count` is defined more than once"
            ),
        ],
        "{}",
        analyzed.rendered()
    );
    let diagnostics = analyzed.diagnostics();
    assert_eq!(
        analyzed.secondary(&diagnostics[2]),
        [(
            "src/census.bs".to_owned(),
            1,
            10,
            "declared here without `export`".to_owned()
        )]
    );
    assert_eq!(diagnostics[2].help(), ["add `export` to its declaration"]);
    assert_eq!(
        analyzed.secondary(&diagnostics[3]),
        [(
            "src/main.bs".to_owned(),
            4,
            16,
            "first imported here".to_owned()
        )]
    );
    assert_eq!(
        diagnostics[3].primary_label().unwrap().message(),
        Some("declared again here")
    );
}

#[test]
fn a_resolved_import_names_the_exported_declaration() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import census::count;\n\nfunction main() ~> I32 {\n    count()\n}\n",
        ),
        ("census", "export function count() ~> I32 {\n    3\n}\n"),
    ]);
    analyzed.assert_builds();
    let Some(Definition::Function(count)) = analyzed.db.lookup("count").unwrap() else {
        panic!("`count` is not imported");
    };
    assert_eq!(
        analyzed.db.function_name(count).unwrap().as_deref(),
        Some("census::count")
    );
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(3)))
    );
}

#[test]
fn unsupported_forms_example() {
    let text = "import shapes::*;
import shapes::Point as P;
import geometry::shapes;
import shapes::Point::seen;

function main() ~> I32 {
    0
}
";
    let analyzed = Analyzed::new(&[
        ("main", text),
        ("shapes", "export class Point {\n    x: I32;\n}\n"),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    0\n}\n",
        ),
    ]);
    let pinned: Vec<(u32, u32, String)> = analyzed
        .pinned()
        .into_iter()
        .map(|(_, line, column, _, message)| (line, column, message))
        .collect();
    assert_eq!(
        pinned,
        [
            (1, 16, "glob imports are not supported yet".to_owned()),
            (2, 22, "import aliases are not supported yet".to_owned()),
            (3, 8, "importing modules is not supported yet".to_owned()),
            (
                4,
                23,
                "importing class members is not supported yet".to_owned()
            ),
        ],
        "{}",
        analyzed.rendered()
    );
    let single = Analyzed::single(text);
    let pinned: Vec<(u32, u32, &str)> = single
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let (_, line, column) = single.at(diagnostic.primary_label().unwrap().span());
            (line, column, diagnostic.code().unwrap().as_str())
        })
        .collect();
    assert_eq!(
        pinned,
        [
            (1, 16, "E0023"),
            (2, 22, "E0023"),
            (3, 1, "E0065"),
            (4, 1, "E0065")
        ],
        "{}",
        single.rendered()
    );
}

#[test]
fn rendered_diagnostic_with_labels_in_two_files() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import census::helper;\n\nfunction main() ~> I32 {\n    helper()\n}\n",
        ),
        ("census", "function helper() ~> I32 {\n    1\n}\n"),
    ]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn single_file_mode_is_one_module_with_the_empty_path() {
    let analyzed = Analyzed::single("function main() ~> I32 {\n    0\n}\n");
    assert!(analyzed.db.project().is_single_file());
    analyzed.assert_builds();
    let _ = MAIN;
}

#[test]
fn ambiguous_first_segment_example() {
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "census",
            "function shapes() ~> I32 {
    0
}

export function count() ~> I32 {
    shapes::size()
}
",
        ),
        ("shapes", "export function size() ~> I32 {\n    1\n}\n"),
    ]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/census.bs",
            6,
            5,
            "E0068",
            "the name `shapes` is ambiguous"
        )]
    );
    assert_eq!(
        analyzed.secondary(diagnostic),
        [(
            "src/census.bs".to_owned(),
            1,
            10,
            "a name of this file".to_owned()
        )]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "it can be the function `shapes` of this file",
            "it can be the module `shapes` (`src/shapes.bs`)"
        ]
    );
    assert_eq!(diagnostic.help(), ["rename the function `shapes`"]);
}

#[test]
fn an_ambiguous_import_or_built_in_name_gets_its_own_help() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import census::shapes;

function main() ~> I32 {
    shapes::size();
    inject::x()
}
",
        ),
        ("census", "export function shapes() ~> I32 {\n    0\n}\n"),
        ("shapes", "export function size() ~> I32 {\n    1\n}\n"),
        ("inject", "export function x() ~> I32 {\n    1\n}\n"),
    ]);
    let helps: Vec<(&str, Vec<String>)> = analyzed
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().unwrap().as_str(),
                diagnostic.help().to_vec(),
            )
        })
        .collect();
    assert_eq!(
        helps,
        [
            ("E0068", vec!["remove the import of `shapes`".to_owned()]),
            (
                "E0068",
                vec!["import the declarations you need from module `inject`".to_owned()]
            ),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn missing_entry_point_example() {
    let analyzed = Analyzed::new(&[("shapes", "function main() ~> I32 {\n    0\n}\n")]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        analyzed.pinned(),
        [pin("project.bs", 1, 1, "E0001", "no `main` function found")]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "the entry point is `function main` in `src/main.bs`, which does not exist",
            "function `main` of module `shapes` is not the entry point"
        ]
    );
    assert_eq!(
        diagnostic.help(),
        ["add `src/main.bs` with `function main() ~> I32 { … }`"]
    );
}

#[test]
fn a_main_module_without_main_is_labeled_at_its_end() {
    let analyzed = Analyzed::new(&[
        ("main", "function start() ~> I32 {\n    0\n}\n"),
        ("a", "export function main() ~> I32 {\n    0\n}\n"),
        ("b", "function main() ~> I32 {\n    0\n}\n"),
    ]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/main.bs",
            4,
            1,
            "E0001",
            "no `main` function found"
        )]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "function `main` of module `a` is not the entry point",
            "function `main` of module `b` is not the entry point"
        ]
    );
    assert_eq!(diagnostic.help(), ["add `function main() ~> I32 { … }`"]);
}

#[test]
fn a_project_with_a_malformed_project_file_and_no_modules_has_no_label_for_e0001() {
    let analyzed = Analyzed::with_project_file(Some("project;\n"), &[]);
    let codes: Vec<&str> = analyzed.codes();
    assert!(codes.contains(&"E0001"), "{codes:?}");
    // The syntax diagnostics of `project.bs` come first.
    assert_ne!(codes.first(), Some(&"E0001"), "{codes:?}");
}

#[test]
fn a_declaration_named_like_a_child_module_example() {
    let analyzed = Analyzed::new(&[
        MAIN,
        ("geometry", "function shapes() ~> I32 {\n    0\n}\n"),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    0\n}\n",
        ),
    ]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/geometry.bs",
            1,
            10,
            "E0004",
            "the name `shapes` is also the name of the module `geometry::shapes`"
        )]
    );
    assert_eq!(
        diagnostic.notes(),
        ["a module's declarations and its child modules share one namespace"]
    );
    assert_eq!(diagnostic.help(), ["rename the function or the module"]);
}

#[test]
fn an_exported_entry_point_is_rejected_in_a_project_and_in_a_single_file() {
    let text = "export function main() ~> I32 {\n    0\n}\n";
    let analyzed = Analyzed::new(&[("main", text)]);
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/main.bs",
            1,
            1,
            "E0071",
            "the entry point cannot be exported"
        )]
    );
    assert_eq!(analyzed.single_diagnostic().help(), ["remove `export`"]);
    let single = Analyzed::single(text);
    assert_eq!(single.codes(), ["E0071"]);
    // A `main` of another module may be exported (owner R9.12).
    let analyzed = Analyzed::new(&[MAIN, ("shapes", text)]);
    analyzed.assert_builds();
}

#[test]
fn the_import_help_names_the_one_exporting_module() {
    let analyzed = Analyzed::new(&[
        ("main", "function main() ~> I32 {\n    count()\n}\n"),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
    ]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(diagnostic.help(), ["import it: `import census::count;`"]);
}

#[test]
fn the_import_help_lists_several_exporting_modules_in_a_note() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function f(p: Point) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
        ),
        ("shapes", "export class Point {\n    x: I32;\n}\n"),
        ("geometry::shapes", "export class Point {\n    x: I32;\n}\n"),
        ("hidden", "class Point {\n    x: I32;\n}\n"),
    ]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0006");
    assert_eq!(
        diagnostic.notes(),
        ["exported by `geometry::shapes` and `shapes`"]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn a_single_file_gets_no_import_help() {
    let analyzed = Analyzed::single("function main() ~> I32 {\n    count()\n}\n");
    assert_eq!(analyzed.single_diagnostic().help(), Vec::<String>::new());
}

#[test]
fn a_plain_name_never_finds_a_module() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function f(s: shapes) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    shapes\n}\n",
        ),
        ("shapes", "export function size() ~> I32 {\n    1\n}\n"),
    ]);
    let notes: Vec<(&str, Vec<String>)> = analyzed
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().unwrap().as_str(),
                diagnostic.notes().to_vec(),
            )
        })
        .collect();
    assert_eq!(
        notes,
        [
            (
                "E0006",
                vec!["`shapes` is a module, which is not a type".to_owned()]
            ),
            (
                "E0005",
                vec!["`shapes` is a module, which is not a value".to_owned()]
            ),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_path_to_ones_own_module_is_not_checked_for_export() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::total;\n\nfunction main() ~> I32 {\n    total()\n}\n",
        ),
        (
            "shapes",
            "function helper() ~> I32 {\n    2\n}\n\nexport function total() ~> I32 {\n    shapes::helper()\n}\n",
        ),
    ]);
    analyzed.assert_builds();
}

#[test]
fn a_path_to_the_main_module_is_ambiguous_in_main() {
    let analyzed = Analyzed::new(&[(
        "main",
        "function helper() ~> I32 {\n    2\n}\n\nfunction main() ~> I32 {\n    main::helper()\n}\n",
    )]);
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/main.bs",
            6,
            5,
            "E0068",
            "the name `main` is ambiguous"
        )]
    );
}

#[test]
fn qualified_names_stand_wherever_plain_names_may() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "class Holder {
    p: shapes::Point;
}

function add(a: I32, b: I32) ~> I32 {
    a
}

function main() ~> I32 {
    comptime let f = census::count;
    comptime let n = field_count(shapes::Point);
    comptime let same = same_type(Holder, shapes::Point);
    census::count();
    shapes::Point::seen();
    geometry::shapes::area();
    comptime n
}
",
        ),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
        (
            "shapes",
            "export class Point {
    x: I32;

    function seen() ~> I32 {
        2
    }
}
",
        ),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    3\n}\n",
        ),
    ]);
    analyzed.assert_builds();
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(1)))
    );
}

/// A module `shapes` with a factory, a function that does not return
/// `Type`, a class with a static function and an extern function.
const MEMOIZE_SHAPES: &str = "export function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}

export function answer() ~> I32 {
    42
}

export class Point {
    x: I32;

    function Make() ~> Type {
        Point
    }
}

export unsafe extern function abs(x: I32) ~> I32;
";

#[test]
fn a_module_qualified_factory_is_memoized_like_an_imported_one() {
    // Regression test for #443: the argument was only accepted as a plain
    // name, so BIR lowering failed with `E0034` (internal compiler error).
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Box;

comptime {
    Memoize(shapes::Box)(I32);
}

function main() ~> I32 {
    comptime let Shared = Memoize(shapes::Box);
    comptime same_type(Shared(I32), Memoize(Box)(I32))
}
",
        ),
        ("shapes", MEMOIZE_SHAPES),
    ]);
    analyzed.assert_builds();
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(1)))
    );
}

#[test]
fn module_qualified_arguments_of_memoize_are_checked_like_names() {
    // Before #443 type checking accepted each of these arguments, and BIR
    // lowering then failed with `E0034` (internal compiler error).
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function main() ~> I32 {
    comptime let A = Memoize(shapes::answer);
    comptime let B = Memoize(shapes::Point);
    comptime let C = Memoize(shapes::abs);
    comptime let D = Memoize(Memoize(shapes::Box));
    comptime let E = Memoize(shapes::Point::Make);
    0
}
",
        ),
        ("shapes", MEMOIZE_SHAPES),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                2,
                30,
                "E0060",
                "function `shapes::answer` cannot be memoized: it does not return `Type`"
            ),
            pin(
                "src/main.bs",
                3,
                30,
                "E0060",
                "the argument of `Memoize` must name a function"
            ),
            pin(
                "src/main.bs",
                4,
                30,
                "E0060",
                "function `abs` cannot be memoized: it does not return `Type`"
            ),
            pin(
                "src/main.bs",
                5,
                30,
                "E0060",
                "a memoized factory cannot be memoized again"
            ),
            pin(
                "src/main.bs",
                6,
                30,
                "E0023",
                "paths that are not called are not supported yet"
            ),
        ]
    );
    let memoized_again = analyzed.diagnostics().get(3).unwrap();
    assert_eq!(
        memoized_again.help(),
        ["memoize the function itself: `Memoize(shapes::Box)`"]
    );
}

/// A module `shapes` with a class, for the tests that compare a
/// module-qualified name with an imported one (#447).
const CLASS_SHAPES: &str = "export class Shape {
    x: I32;
}
";

#[test]
fn a_module_qualified_type_at_runtime_is_reported_like_an_imported_one() {
    // Regression test for #447: the runtime check recorded type values only
    // for plain names, so `shapes::Shape;` was accepted.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Shape;

function main() ~> I32 {
    Shape;
    shapes::Shape;
    0
}
",
        ),
        ("shapes", CLASS_SHAPES),
    ]);
    let message = "a type can only be used as a value at compile time";
    assert_eq!(
        analyzed.pinned(),
        [
            pin("src/main.bs", 4, 5, "E0048", message),
            pin("src/main.bs", 5, 5, "E0048", message),
        ]
    );
    let [imported, qualified] = analyzed.diagnostics() else {
        panic!("expected two diagnostics");
    };
    assert_eq!(qualified.help(), imported.help());
    assert_eq!(qualified.notes(), imported.notes());
}

#[test]
fn a_module_qualified_type_at_compile_time_is_a_value_like_an_imported_one() {
    // The counterpart of the runtime check for #447: in a compile-time
    // context both forms are the same type value.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Shape;

function main() ~> I32 {
    comptime same_type(shapes::Shape, Shape)
}
",
        ),
        ("shapes", CLASS_SHAPES),
    ]);
    analyzed.assert_builds();
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(1)))
    );
}

#[test]
fn a_call_of_a_module_qualified_class_gets_the_note_of_an_imported_one() {
    // Regression test for #447: the note was given only for a plain name.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Shape;

comptime {
    Shape();
    shapes::Shape();
}

function main() ~> I32 {
    0
}
",
        ),
        ("shapes", CLASS_SHAPES),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                4,
                5,
                "E0011",
                "`Shape` of type `Type` is not callable"
            ),
            pin(
                "src/main.bs",
                5,
                5,
                "E0011",
                "`shapes::Shape` of type `Type` is not callable"
            ),
        ]
    );
    let [imported, qualified] = analyzed.diagnostics() else {
        panic!("expected two diagnostics");
    };
    assert_eq!(imported.notes(), ["classes have no constructors yet"]);
    assert_eq!(qualified.notes(), imported.notes());
    assert_eq!(qualified.help(), imported.help());
}

#[test]
fn only_static_function_paths_on_a_type_must_be_called() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function main() ~> I32 {
    comptime let f = shapes::Point::seen;
    0
}
",
        ),
        (
            "shapes",
            "export class Point {\n    function seen() ~> I32 {\n        2\n    }\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/main.bs",
            2,
            22,
            "E0023",
            "paths that are not called are not supported yet"
        )]
    );
}

#[test]
fn a_path_that_ends_at_a_module_is_rejected() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function f(g: geometry) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    geometry::shapes()\n}\n",
        ),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    3\n}\n",
        ),
    ]);
    let pinned = analyzed.pinned();
    assert_eq!(
        pinned,
        [
            pin("src/main.bs", 1, 15, "E0006", "unknown type `geometry`"),
            pin(
                "src/main.bs",
                6,
                5,
                "E0023",
                "modules are not values or types"
            ),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn paths_report_missing_and_private_declarations() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function main() ~> I32 {
    census::nope();
    census::helper();
    geometry::shape::area();
    census::Missing::seen()
}
",
        ),
        ("census", "function helper() ~> I32 {\n    1\n}\n"),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    3\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                2,
                13,
                "E0066",
                "no declaration `nope` in module `census`"
            ),
            pin(
                "src/main.bs",
                3,
                13,
                "E0067",
                "function `helper` of module `census` is not exported"
            ),
            pin(
                "src/main.bs",
                4,
                15,
                "E0066",
                "no module `geometry::shape` in this project"
            ),
            pin(
                "src/main.bs",
                5,
                13,
                "E0066",
                "no declaration `Missing` in module `census`"
            ),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn relative_imports_and_paths_are_not_supported() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import super::x;\n\nfunction main() ~> I32 {\n    super::y()\n}\n",
        ),
        ("x", "export function y() ~> I32 {\n    0\n}\n"),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                1,
                8,
                "E0023",
                "relative imports are not supported yet"
            ),
            pin(
                "src/main.bs",
                4,
                5,
                "E0023",
                "relative paths are not supported yet"
            ),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn an_import_shadows_a_built_in_name() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Type;\n\nfunction f(t: Type) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
        ),
        ("shapes", "export class Type {\n    x: I32;\n}\n"),
    ]);
    // `Type` is the class of `shapes`, and a class is no parameter type yet.
    assert_eq!(analyzed.codes(), ["E0058"], "{}", analyzed.rendered());
}

#[test]
fn duplicate_imports_and_an_import_of_the_own_module_are_e0004() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import a::count;
import b::count;
import main::helper;

function helper() ~> I32 {
    0
}

function main() ~> I32 {
    count();
    helper()
}
",
        ),
        ("a", "export function count() ~> I32 {\n    1\n}\n"),
        ("b", "export function count() ~> I32 {\n    2\n}\n"),
    ]);
    let diagnostics = analyzed.diagnostics();
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                2,
                11,
                "E0004",
                "the name `count` is defined more than once"
            ),
            pin(
                "src/main.bs",
                5,
                10,
                "E0004",
                "the name `helper` is defined more than once"
            ),
        ],
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        diagnostics[0].primary_label().unwrap().message(),
        Some("imported again here")
    );
    assert_eq!(
        analyzed.secondary(&diagnostics[0]),
        [(
            "src/main.bs".to_owned(),
            1,
            11,
            "first imported here".to_owned()
        )]
    );
    assert_eq!(
        analyzed.secondary(&diagnostics[1]),
        [(
            "src/main.bs".to_owned(),
            3,
            14,
            "first imported here".to_owned()
        )]
    );
}

#[test]
fn an_empty_module_has_children_but_no_declarations() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import geometry::area;\n\nfunction main() ~> I32 {\n    0\n}\n",
        ),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    3\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/main.bs",
            1,
            18,
            "E0066",
            "no declaration `area` in module `geometry`"
        )]
    );
}

#[test]
fn unresolved_imports_cause_no_further_diagnostics() {
    let analyzed = Analyzed::new(&[(
        "main",
        "import nowhere::count;
import nowhere::Point;

function f(p: Point) ~> I32 {
    0
}

function main() ~> I32 {
    count();
    Point::seen()
}
",
    )]);
    assert_eq!(
        analyzed.codes(),
        ["E0066", "E0066"],
        "{}",
        analyzed.rendered()
    );
    let single =
        Analyzed::single("import shapes::count;\n\nfunction main() ~> I32 {\n    count()\n}\n");
    assert_eq!(single.codes(), ["E0065"], "{}", single.rendered());
    let diagnostic = single.single_diagnostic();
    assert_eq!(
        diagnostic.notes(),
        [
            "a single source file is compiled on its own; a project is a directory with `project.bs` and its modules in `src/`"
        ]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    let erroneous = Analyzed::single(
        "import shapes::Point as P;\n\nfunction main() ~> I32 {\n    P::seen()\n}\n",
    );
    assert_eq!(erroneous.codes(), ["E0023"], "{}", erroneous.rendered());
}

#[test]
fn diagnostics_are_ordered_by_module_path_then_position() {
    let analyzed = Analyzed::with_project_file(
        Some("project shapes_demo; extra\n"),
        &[
            ("main", "function main() ~> I32 {\n    b()\n}\n"),
            ("b", "function f() ~> I32 {\n    x\n}\n"),
            ("a", "function f() ~> I32 {\n    y\n}\n"),
        ],
    );
    let files: Vec<String> = analyzed
        .pinned()
        .into_iter()
        .map(|(file, ..)| file)
        .collect();
    assert_eq!(
        files,
        ["project.bs", "src/a.bs", "src/b.bs", "src/main.bs"],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_set_project_replaces_the_input_as_a_whole() {
    let mut analyzed = Analyzed::new(&[MAIN]);
    analyzed.assert_builds();
    let revision = analyzed.db.revision();
    let other = Analyzed::new(&[("shapes", "function f() ~> I32 {\n    0\n}\n")]);
    analyzed.db.set_project(other.db.project().clone());
    assert!(analyzed.db.revision() > revision);
    assert_eq!(analyzed.db.diagnostics().unwrap().len(), 1);
}

/// The module of the example "An exposed class".
const EXPOSED: &str = "class Hidden {
    x: I32;
}

export class Shape {
    h: Hidden;
}

export function Get() ~> Type {
    Hidden
}
";

#[test]
fn exposed_class_example() {
    let analyzed = Analyzed::new(&[MAIN, ("shapes", EXPOSED)]);
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/shapes.bs",
            6,
            8,
            "E0069",
            "exported class `Shape` exposes the class `Hidden`, which is not exported"
        )],
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not exported")
    );
    assert_eq!(
        analyzed.secondary(diagnostic),
        [(
            "src/shapes.bs".to_owned(),
            1,
            7,
            "declared here without `export`".to_owned()
        )]
    );
    assert_eq!(diagnostic.help(), ["export `Hidden`"]);
}

#[test]
fn exposure_is_checked_in_a_single_file_but_not_for_anonymous_types() {
    let single = Analyzed::single(&format!(
        "{EXPOSED}\nfunction main() ~> I32 {{\n    0\n}}\n"
    ));
    assert_eq!(single.codes(), ["E0069"], "{}", single.rendered());
    let anonymous = Analyzed::single(
        "class Hidden {
    x: I32;
}

function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}

export class Shape {
    b: Box(Hidden);
    inner: class {
        h: Hidden;
    };
}

class Private {
    h: Hidden;
}

function main() ~> I32 {
    0
}
",
    );
    anonymous.assert_builds();
}

#[test]
fn an_injected_field_and_an_injected_class_are_checked_for_exposure() {
    let analyzed = Analyzed::single(
        "comptime {
    inject(`{
        class Injected {
            x: I32;
        }
    }`);
}

export class Shape {
    comptime {
        inject(`{
            i: Injected;
        }`);
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.code().unwrap().as_str(),
        "E0069",
        "{}",
        analyzed.rendered()
    );
    // `Injected` was injected and cannot be exported.
    assert!(diagnostic.help().is_empty(), "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_spliced_class_of_another_module_is_spliced_as_its_path() {
    // `$(tags::Tagged)` gives `tags::Tagged` in `main`, where the plain
    // name `Tagged` would not resolve, and `Tagged` in `tags` itself
    // (owner R8.1).
    let analyzed = Analyzed::new(&[
        (
            "main",
            "comptime {
    inject(`{ function count() ~> I32 { comptime field_count($(tags::Tagged)) } }`);
}

function main() ~> I32 {
    count()
}
",
        ),
        (
            "tags",
            "export class Tagged {
    a: I32;
    b: I32;
}

comptime {
    inject(`{ function own() ~> I32 { comptime field_count($(Tagged)) } }`);
}
",
        ),
    ]);
    analyzed.assert_builds();
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(2)))
    );
}

#[test]
fn a_spliced_class_is_its_plain_name_in_a_single_file() {
    let analyzed = Analyzed::single(
        "class Tagged {
    a: I32;
}

comptime {
    inject(`{ function count() ~> I32 { comptime field_count($(Tagged)) } }`);
}

function main() ~> I32 {
    count()
}
",
    );
    analyzed.assert_builds();
}

#[test]
fn messages_name_declarations_of_other_modules_by_their_paths() {
    // A diagnostic about `main` names `shapes::Point` and `census::count`
    // by their paths and `main`'s own `Local` by its plain name; one about
    // `shapes` names its own `Point` plainly (owner R9.14).
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import shapes::Point;
import census::count;

class Local {
    x: I32;
}

function take(a: I32) ~> I32 {
    a
}

function main() ~> I32 {
    Point::nope();
    Local::nope();
    take(count);
    count()
}
",
        ),
        (
            "census",
            "export function count() ~> I32 {
    field_count(Tally)
}

class Tally {
    x: I32;
}
",
        ),
        (
            "shapes",
            "export class Point {
    x: I32;
}

function broken() ~> I32 {
    Point::nope()
}
",
        ),
    ]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_injected_declaration_cannot_be_imported() {
    // Injected declarations cannot be exported, so another module cannot
    // import or name them; `E0067` says why instead of asking for `export`.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import census::made;

function main() ~> I32 {
    census::made()
}
",
        ),
        (
            "census",
            "comptime {
    inject(`{ function made() ~> I32 { 1 } }`);
}
",
        ),
    ]);
    assert_eq!(
        analyzed.pinned(),
        [
            pin(
                "src/main.bs",
                1,
                16,
                "E0067",
                "function `made` of module `census` is not exported"
            ),
            pin(
                "src/main.bs",
                4,
                13,
                "E0067",
                "function `made` of module `census` is not exported"
            ),
        ]
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    for diagnostic in diagnostics {
        assert_eq!(diagnostic.help(), Vec::<String>::new(), "{diagnostic:?}");
        assert_eq!(
            diagnostic.notes(),
            [
                "it was injected by `census::comptime@1:1`, and injected declarations cannot be exported"
            ]
        );
    }
}

#[test]
fn blocks_inject_into_their_own_module() {
    // The injected `helper` of `main` is no duplicate of the `helper` of
    // `census`, and a static `main` of another module gets no note.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "comptime {
    inject(`{ function helper() ~> I32 { 5 } }`);
}

function main() ~> I32 {
    helper()
}
",
        ),
        (
            "census",
            "function helper() ~> I32 {
    1
}

class Runner {
    function main() ~> I32 {
        helper()
    }
}
",
        ),
    ]);
    analyzed.assert_builds();
    assert_eq!(
        analyzed
            .db
            .interpret(analyzed.db.entry_function().unwrap().unwrap()),
        Ok(Ok(backseat_sema::Value::I32(5)))
    );
}

#[test]
fn a_qualified_class_is_a_statically_known_left_side() {
    // In a compile-time-only function, `shapes::Point::Make()` names a
    // declared class exactly as `Point::Make()` would after an import
    // (decision 0025, §7; decision 0029, §2), in a type position and as the tail;
    // a qualified function on the left gets the plain name's diagnostic.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function Wrap() ~> Type {
    class {
        inner: shapes::Point::Make();
    }
}

function Pick() ~> Type {
    shapes::Point::Make()
}

function main() ~> I32 {
    comptime field_count(Wrap());
    comptime field_count(Pick())
}
",
        ),
        (
            "shapes",
            "export class Point {
    x: I32;

    function Make() ~> Type {
        I32
    }
}
",
        ),
    ]);
    analyzed.assert_builds();
}

#[test]
fn a_qualified_left_side_that_is_no_class_gets_the_plain_names_diagnostic() {
    let qualified = Analyzed::new(&[
        (
            "main",
            "function Pick() ~> Type {
    census::count::Make()
}

function main() ~> I32 {
    comptime field_count(Pick())
}
",
        ),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
    ]);
    let imported = Analyzed::new(&[
        (
            "main",
            "import census::count;

function Pick() ~> Type {
    count::Make()
}

function main() ~> I32 {
    comptime field_count(Pick())
}
",
        ),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
    ]);
    assert_eq!(
        qualified.codes(),
        imported.codes(),
        "{}",
        qualified.rendered()
    );
    assert_eq!(qualified.codes(), ["E0007"]);
}

/// The names of the functions with a body of `program`, in ID order.
fn function_names(program: &Program) -> Vec<&str> {
    program
        .functions()
        .map(|(_, function)| function.name())
        .collect()
}

/// The ID of the function named `name` of `program`.
fn function_id(program: &Program, name: &str) -> FuncId {
    program
        .functions()
        .find(|(_, function)| function.name() == name)
        .map_or_else(
            || panic!("no function `{name}`: {:?}", function_names(program)),
            |(id, _)| id,
        )
}

#[test]
fn project_functions_are_named_with_their_module_paths() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import census::count;\nimport shapes::Point;\n\n\
             function helper() ~> I32 {\n    Point::fields()\n}\n\n\
             function main() ~> I32 {\n    count();\n    helper()\n}\n",
        ),
        (
            "census",
            "export function count() ~> I32 {\n    geometry::shapes::area()\n}\n",
        ),
        (
            "geometry::shapes",
            "export function area() ~> I32 {\n    4\n}\n",
        ),
        (
            "shapes",
            "export class Point {\n    x: I32;\n\n    function fields() ~> I32 {\n        1\n    }\n}\n",
        ),
    ]);
    analyzed.assert_builds();
    let program = analyzed.program();
    assert_eq!(
        function_names(program),
        [
            "census::count",
            "geometry::shapes::area",
            "main::helper",
            "main::main",
            "shapes::Point::fields",
        ]
    );
    let dump = program.dump();
    assert!(
        dump.contains("function fn0 census::count() ~> I32 {"),
        "{dump}"
    );
    // The entry function is recorded; the dump has no line for it.
    assert_eq!(program.entry(), Some(function_id(program, "main::main")));
    assert!(!dump.contains("entry"), "{dump}");
}

#[test]
fn the_entry_function_of_a_single_file_keeps_its_plain_name() {
    let analyzed = Analyzed::single(
        "function helper() ~> I32 {\n    1\n}\n\nfunction main() ~> I32 {\n    helper()\n}\n",
    );
    analyzed.assert_builds();
    let program = analyzed.program();
    assert_eq!(function_names(program), ["helper", "main"]);
    assert_eq!(program.entry(), Some(function_id(program, "main")));
}

#[test]
fn a_main_of_another_module_is_an_ordinary_function() {
    let analyzed = Analyzed::new(&[
        ("main", "function main() ~> I32 {\n    shapes::main()\n}\n"),
        ("shapes", "export function main() ~> I32 {\n    2\n}\n"),
    ]);
    analyzed.assert_builds();
    let program = analyzed.program();
    assert_eq!(function_names(program), ["main::main", "shapes::main"]);
    assert_eq!(program.entry(), Some(function_id(program, "main::main")));
    let Some(Definition::Function(main)) = analyzed.db.lookup("main").unwrap() else {
        panic!("`main` is no function");
    };
    assert_eq!(analyzed.db.entry_function().unwrap(), Some(main));
}

#[test]
fn a_function_named_like_an_extern_function_of_another_module_does_not_collide() {
    let analyzed = Analyzed::new(&[
        (
            "main",
            "function helper() ~> I32 {\n    unsafe { c::helper(1) }\n}\n\n\
             function main() ~> I32 {\n    helper()\n}\n",
        ),
        (
            "c",
            "export unsafe extern function helper(x: I32) ~> I32;\n",
        ),
    ]);
    analyzed.assert_builds();
    let program = analyzed.program();
    assert_eq!(function_names(program), ["main::helper", "main::main"]);
    let externs: Vec<&str> = program
        .extern_functions()
        .map(|(_, function)| function.name())
        .collect();
    assert_eq!(externs, ["helper"]);
}

/// The modules of the example "Extern functions in several modules" of decision 0025, with
/// the return type `b_return` in `src/b.bs`, and a `main` that calls a function of each.
fn extern_modules(b_return: &str) -> Analyzed {
    let b = format!(
        "unsafe extern function putchar(c: I32) ~> {b_return};\n\n\
         export function newline() ~> {b_return} {{\n    unsafe {{ putchar(10) }}\n}}\n"
    );
    Analyzed::new(&[
        (
            "a",
            "export unsafe extern function putchar(c: I32) ~> I32;\n\n\
             export function hi() ~> I32 {\n    unsafe { putchar(72) }\n}\n",
        ),
        ("b", &b),
        (
            "main",
            "function main() ~> I32 {\n    b::newline();\n    a::hi()\n}\n",
        ),
    ])
}

#[test]
fn extern_functions_in_several_modules_example() {
    // Different signatures: `E0070` at the later declaration, labeled at the first.
    let analyzed = extern_modules("Unit");
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/b.bs",
            1,
            24,
            "E0070",
            "extern function `putchar` is declared with different signatures"
        )]
    );
    let diagnostic = analyzed.single_diagnostic();
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("declared as `(c: I32) ~> Unit` here")
    );
    assert_eq!(
        analyzed.secondary(diagnostic),
        [(
            "src/a.bs".to_owned(),
            1,
            31,
            "first declared as `(c: I32) ~> I32` here".to_owned()
        )]
    );
    assert_eq!(
        diagnostic.notes(),
        ["all declarations of a C function share one symbol"]
    );
    insta::assert_snapshot!(analyzed.rendered());

    // The same signature: one extern entry, which both modules' calls use.
    let analyzed = extern_modules("I32");
    analyzed.assert_builds();
    let program = analyzed.program();
    let externs: Vec<_> = program.extern_functions().collect();
    let [(putchar, function)] = externs[..] else {
        panic!("expected one extern function: {}", program.dump());
    };
    assert_eq!(function.name(), "putchar");
    // The first declaration, in `src/a.bs`, comes first in module-path order.
    assert_eq!(putchar, FuncId::new(0));
    let dump = program.dump();
    assert_eq!(dump.matches("call const fn0(const").count(), 2, "{dump}");
    assert_eq!(
        function_names(program),
        ["a::hi", "b::newline", "main::main"]
    );
}

#[test]
fn extern_declarations_differing_only_in_parameter_names_are_merged() {
    let analyzed = Analyzed::new(&[
        (
            "a",
            "export unsafe extern function abs(value: I32) ~> I32;\n",
        ),
        (
            "main",
            "unsafe extern function abs(x: I32) ~> I32;\n\n\
             function main() ~> I32 {\n    unsafe { abs(a::abs(1)) }\n}\n",
        ),
    ]);
    analyzed.assert_builds();
    assert_eq!(analyzed.program().extern_functions().count(), 1);
}

#[test]
fn every_later_declaration_with_another_signature_is_e0070() {
    // `c` has the first signature again: only `b` conflicts.
    let analyzed = Analyzed::new(&[
        ("a", "unsafe extern function putchar(c: I32) ~> I32;\n"),
        (
            "b",
            "unsafe extern function putchar(c: I32, d: I32) ~> I32;\n",
        ),
        ("c", "unsafe extern function putchar(x: I32) ~> I32;\n"),
        MAIN,
    ]);
    assert_eq!(
        analyzed.pinned(),
        [pin(
            "src/b.bs",
            1,
            24,
            "E0070",
            "extern function `putchar` is declared with different signatures"
        )]
    );
    assert_eq!(
        analyzed
            .single_diagnostic()
            .primary_label()
            .unwrap()
            .message(),
        Some("declared as `(c: I32, d: I32) ~> I32` here")
    );
}

#[test]
fn two_extern_declarations_in_one_module_stay_e0004() {
    let analyzed = Analyzed::new(&[
        (
            "a",
            "unsafe extern function putchar(c: I32) ~> I32;\n\
             unsafe extern function putchar(c: I32) ~> Unit;\n",
        ),
        MAIN,
    ]);
    assert_eq!(analyzed.codes(), ["E0004"]);
}

#[test]
fn an_extern_declaration_with_an_erroneous_signature_is_not_e0070() {
    let analyzed = Analyzed::new(&[
        ("a", "unsafe extern function putchar(c: I32) ~> I32;\n"),
        ("b", "unsafe extern function putchar(c: Missing) ~> I32;\n"),
        MAIN,
    ]);
    let codes = analyzed.codes();
    assert!(!codes.is_empty(), "{}", analyzed.rendered());
    assert!(!codes.contains(&"E0070"), "{}", analyzed.rendered());
}
