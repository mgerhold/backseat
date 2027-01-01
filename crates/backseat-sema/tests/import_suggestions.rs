//! Tests of the suggestions that add an import (decision 0028-ide-semantic-services, §10): an
//! `E0005` (an unknown name) or `E0006` (an unknown type) whose name another module exports
//! carries one suggestion per exporting module, which inserts the import into the file of the
//! module that uses the name; none in single-file mode or for names in code injected from
//! another module. Where the import goes in a file is tested in the unit tests of
//! `src/import_fix.rs`. Projects are built in memory.
#![cfg(test)]

use backseat_base::{ModulePath, SourceMap};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_sema::{Database, Project, ProjectModule};

/// A project built in memory, with its database.
struct Projected {
    /// The source map that holds the modules.
    sources: SourceMap,
    /// The database whose input is the project.
    db: Database,
}

impl Projected {
    /// A project with the modules `modules`, each a module path written as `a::b` and its text.
    fn new(modules: &[(&str, &str)]) -> Self {
        let mut modules: Vec<(ModulePath, &str)> = modules
            .iter()
            .map(|&(path, text)| (ModulePath::new(path.split("::")), text))
            .collect();
        modules.sort();
        let mut sources = SourceMap::new();
        let mut parses = Vec::new();
        for (path, text) in &modules {
            let name = format!("src/{}.bs", path.segments().join("/"));
            let file = sources.add(name, *text).unwrap();
            let parse = backseat_syntax::parse(file, text).unwrap();
            assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
            parses.push((path.clone(), *text, parse));
        }
        let ast = backseat_ast::lower_project(
            parses.iter().map(|(path, _, parse)| (path.clone(), parse)),
        )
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

    /// The only diagnostic.
    fn single_diagnostic(&self) -> &Diagnostic {
        let [diagnostic] = self.db.diagnostics().unwrap() else {
            panic!("expected one diagnostic:\n{}", self.rendered());
        };
        diagnostic
    }

    /// The diagnostics rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.db.diagnostics().unwrap(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The suggestions of `diagnostic`: the message, the file, the one-based line and column of
    /// the insertion and the inserted text of each.
    fn suggestions(&self, diagnostic: &Diagnostic) -> Vec<(String, String, u32, u32, String)> {
        diagnostic
            .suggestions()
            .iter()
            .map(|suggestion| {
                let [edit] = suggestion.edits() else {
                    panic!("expected one edit");
                };
                assert!(edit.span().range().is_empty(), "an insertion");
                let position = self
                    .sources
                    .line_col(edit.span().file(), edit.span().range().start())
                    .unwrap();
                (
                    suggestion.message().to_owned(),
                    self.sources
                        .get(edit.span().file())
                        .unwrap()
                        .name()
                        .to_owned(),
                    position.line() + 1,
                    position.column() + 1,
                    edit.new_text().to_owned(),
                )
            })
            .collect()
    }
}

/// The suggestion with `message` that inserts `text` into `file` at `line`:`column`.
fn suggestion(
    message: &str,
    file: &str,
    line: u32,
    column: u32,
    text: &str,
) -> (String, String, u32, u32, String) {
    (
        message.to_owned(),
        file.to_owned(),
        line,
        column,
        text.to_owned(),
    )
}

/// The code of `diagnostic`.
fn code(diagnostic: &Diagnostic) -> &str {
    diagnostic.code().map_or("", DiagnosticCode::as_str)
}

/// The modules of decision 0028's example "An import quick fix": `census` uses `Point`, which
/// `shapes` exports, and, if `second`, `geometry::shapes` too.
fn example(second: bool) -> Projected {
    let census = "// src/census.bs\nexport function count() ~> I32 {\n    Point::fields()\n}\n";
    let point = "export class Point {\n    x: I32;\n}\n";
    let mut modules = vec![
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("census", census),
        ("shapes", point),
    ];
    if second {
        modules.push(("geometry::shapes", point));
    }
    Projected::new(&modules)
}

#[test]
fn the_example_of_decision_0028_inserts_the_import_at_the_start_with_a_blank_line() {
    let projected = example(false);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0006", "{}", projected.rendered());
    assert_eq!(diagnostic.help(), ["import it: `import shapes::Point;`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [suggestion(
            "import `Point` from `shapes`",
            "src/census.bs",
            1,
            1,
            "import shapes::Point;\n\n"
        )]
    );
}

#[test]
fn the_example_of_decision_0028_with_two_exporting_modules_has_two_suggestions() {
    let projected = example(true);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0006", "{}", projected.rendered());
    assert_eq!(
        diagnostic.notes(),
        ["exported by `geometry::shapes` and `shapes`"]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    // One per exporting module, in module-path order.
    assert_eq!(
        projected.suggestions(diagnostic),
        [
            suggestion(
                "import `Point` from `geometry::shapes`",
                "src/census.bs",
                1,
                1,
                "import geometry::shapes::Point;\n\n"
            ),
            suggestion(
                "import `Point` from `shapes`",
                "src/census.bs",
                1,
                1,
                "import shapes::Point;\n\n"
            ),
        ]
    );
}

#[test]
fn an_unknown_name_gets_a_suggestion_in_sorted_position_among_the_imports() {
    let projected = Projected::new(&[
        (
            "main",
            "// Main.\n\nimport a::first;\nimport shapes::area;\n\nfunction main() ~> I32 {\n    \
             count()\n}\n",
        ),
        ("a", "export function first() ~> I32 {\n    1\n}\n"),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
        ("shapes", "export function area() ~> I32 {\n    1\n}\n"),
    ]);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    assert_eq!(diagnostic.help(), ["import it: `import census::count;`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [suggestion(
            "import `count` from `census`",
            "src/main.bs",
            4,
            1,
            "import census::count;\n"
        )]
    );
}

#[test]
fn an_unknown_name_with_two_exporting_modules_gets_two_suggestions_after_the_last_import() {
    let projected = Projected::new(&[
        (
            "main",
            "import a::first;\n\nfunction main() ~> I32 {\n    count()\n}\n",
        ),
        ("a", "export function first() ~> I32 {\n    1\n}\n"),
        ("census", "export function count() ~> I32 {\n    1\n}\n"),
        ("people", "export function count() ~> I32 {\n    2\n}\n"),
    ]);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    assert_eq!(diagnostic.notes(), ["exported by `census` and `people`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [
            suggestion(
                "import `count` from `census`",
                "src/main.bs",
                2,
                1,
                "import census::count;\n"
            ),
            suggestion(
                "import `count` from `people`",
                "src/main.bs",
                2,
                1,
                "import people::count;\n"
            ),
        ]
    );
}

#[test]
fn a_name_that_no_module_exports_gets_no_suggestion() {
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    count()\n}\n"),
        ("census", "function count() ~> I32 {\n    1\n}\n"),
    ]);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    assert_eq!(diagnostic.suggestions(), []);
}

#[test]
fn a_single_file_gets_no_suggestion() {
    let projected = Projected::single(
        "function f(p: Point) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    count()\n}\n",
    );
    let diagnostics = projected.db.diagnostics().unwrap();
    let codes: Vec<&str> = diagnostics.iter().map(code).collect();
    assert_eq!(codes, ["E0006", "E0005"], "{}", projected.rendered());
    for diagnostic in diagnostics {
        assert_eq!(diagnostic.help(), Vec::<String>::new());
        assert_eq!(diagnostic.suggestions(), []);
    }
}

/// A project in which the hook `add_one` of `derive` injects a call of `helper` into the class
/// `Point` of `shapes`; `census` exports `helper`, and `derive` does too if `exported`.
fn injected(exported: bool) -> Projected {
    let export = if exported { "export " } else { "" };
    let derive = format!(
        "{export}function helper() ~> I32 {{
    1
}}

export function add_one(T: Type) ~> Unit {{
    inject(`{{ function one() ~> I32 {{ helper() }} }}`);
}}
"
    );
    Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("census", "export function helper() ~> I32 {\n    2\n}\n"),
        ("derive", &derive),
        (
            "shapes",
            "import derive::add_one;

init {
    on_class_complete(add_one);
}

export class Point {
    x: I32;
}
",
        ),
    ])
}

#[test]
fn a_name_in_code_injected_from_another_module_gets_no_suggestion() {
    let projected = injected(false);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    // The import help of `census` is dropped: the fix belongs in the literal (decision 0026 §11),
    // where a marker binds the non-exported `helper` (decision 0035 §11).
    assert_eq!(
        diagnostic.help(),
        ["bind it where the literal is written: `#helper`"]
    );
    assert_eq!(diagnostic.suggestions(), []);

    let projected = injected(true);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(
        diagnostic.notes().last().map(String::as_str),
        Some(
            "these tokens come from module `derive`; injected code is resolved in module \
             `shapes`, where it is inserted"
        )
    );
    assert_eq!(
        diagnostic.help(),
        ["bind it where the literal is written: `#helper`"]
    );
    assert_eq!(diagnostic.suggestions(), []);
}

#[test]
fn a_name_in_code_injected_from_a_literal_of_its_own_module_gets_the_suggestion() {
    // The import help stays, since the import fixes the name where the code is inserted, and
    // so does its suggestion.
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("census", "export function helper() ~> I32 {\n    2\n}\n"),
        (
            "shapes",
            "comptime {\n    inject(`{ function one() ~> I32 { helper() } }`);\n}\n",
        ),
    ]);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    assert_eq!(diagnostic.help(), ["import it: `import census::helper;`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [suggestion(
            "import `helper` from `census`",
            "src/shapes.bs",
            1,
            1,
            "import census::helper;\n\n"
        )]
    );
}

#[test]
fn the_modules_that_export_a_name_are_listed_in_module_path_order() {
    let projected = example(true);
    let modules = |name: &str| -> Vec<String> {
        projected
            .db
            .exporting_modules(name)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(modules("Point"), ["geometry::shapes", "shapes"]);
    // `count` is exported, and `main` is declared without `export`.
    assert_eq!(modules("count"), ["census"]);
    assert_eq!(modules("main"), Vec::<String>::new());
    assert_eq!(modules("missing"), Vec::<String>::new());

    let single = Projected::single("export function count() ~> I32 {\n    1\n}\n");
    assert_eq!(
        single.db.exporting_modules("count").unwrap(),
        Vec::<ModulePath>::new()
    );
}

// The prelude directive (decision 0033-core-library-and-prelude, §8, §9).

#[test]
fn under_prelude_false_a_name_of_core_gets_the_import_help_in_a_single_file() {
    // `E0006` (an unknown type) for `I32`, which `core` exports; `core` is the only module a
    // single file can import from.
    let projected = Projected::single("prelude = false;\n\nfunction main() ~> I32 {\n    0\n}\n");
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0006", "{}", projected.rendered());
    assert_eq!(diagnostic.message(), "unknown type `I32`");
    assert_eq!(diagnostic.help(), ["import it: `import core::I32;`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [suggestion(
            "import `I32` from `core`",
            "test.bs",
            3,
            1,
            "import core::I32;\n\n"
        )]
    );
}

#[test]
fn under_prelude_false_a_name_of_core_gets_the_import_help_in_a_project() {
    // `E0005` (an unknown name) for the intrinsic `read_env` in the module `util`; `main` keeps
    // the prelude.
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "util",
            "prelude = false;\n\nimport core::I32;\n\nexport function f() ~> I32 {\n    comptime read_env(`{ HOME }`)\n}\n",
        ),
    ]);
    let diagnostic = projected.single_diagnostic();
    assert_eq!(code(diagnostic), "E0005", "{}", projected.rendered());
    assert_eq!(diagnostic.help(), ["import it: `import core::read_env;`"]);
    assert_eq!(
        projected.suggestions(diagnostic),
        [suggestion(
            "import `read_env` from `core`",
            "src/util.bs",
            // Sorted after `import core::I32;`.
            4,
            1,
            "import core::read_env;\n"
        )]
    );
}

#[test]
fn under_prelude_false_imports_and_paths_of_core_are_valid() {
    let projected = Projected::single(
        "prelude = false;\n\nimport core::I32;\n\nfunction main() ~> I32 {\n    comptime core::same_type(I32, core::I32)\n}\n",
    );
    assert!(
        projected.db.diagnostics().unwrap().is_empty(),
        "{}",
        projected.rendered()
    );
}

#[test]
fn prelude_true_keeps_the_prelude() {
    let projected = Projected::single("prelude = true;\n\nfunction main() ~> I32 {\n    0\n}\n");
    assert!(
        projected.db.diagnostics().unwrap().is_empty(),
        "{}",
        projected.rendered()
    );
}
