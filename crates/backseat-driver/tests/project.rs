//! Tests of projects through the driver API (decision 0025-modules-imports-and-the-scheduler,
//! §1–§4, §11, §12, §17): selecting the mode ([`Compilation::open`]), loading a project from
//! disk and from memory, the load errors, the order of the diagnostics across files, and the
//! dumps of a project. Building a project is tested in `build.rs`; the rendered output and the
//! dump snapshots through the CLI (`backseat-cli/tests/project.rs`).
#![cfg(test)]

use std::path::{Path, PathBuf};

use backseat_base::{ModulePath, Target};
use backseat_diagnostics::Diagnostic;
use backseat_driver::{
    Compilation, DriverError, DumpOutcome, DumpStage, ExecutionPolicy, InterpretOutcome,
};
use tempfile::TempDir;

/// The text of `project.bs` of the test project.
const PROJECT_FILE: &str = "project demo;\n";

/// The modules of the test project: `main` imports `count` from `census`.
const MODULES: [(&str, &str); 2] = [
    (
        "main",
        "import census::count;\n\nfunction main() ~> I32 {\n    count()\n}\n",
    ),
    ("census", "export function count() ~> I32 {\n    3\n}\n"),
];

/// A temporary project directory.
struct Tree {
    /// The directory; removed when the tree is dropped.
    dir: TempDir,
}

impl Tree {
    /// The test project: `project.bs` and [`MODULES`].
    fn new() -> Self {
        let tree = Self {
            dir: TempDir::new().unwrap(),
        };
        tree.write("project.bs", PROJECT_FILE);
        for (path, text) in MODULES {
            tree.write(&format!("src/{path}.bs"), text);
        }
        tree
    }

    /// The path `relative` in the directory.
    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    /// Writes the file `relative` with `text`, creating its directories.
    fn write(&self, relative: &str, text: &str) -> &Self {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    /// Loads the project from disk.
    fn load(&self) -> Compilation {
        Compilation::load_project(self.dir.path()).unwrap()
    }
}

/// Each diagnostic as `file: code message`, the file relative to `root` (empty without a
/// location).
fn summarize(compilation: &Compilation, diagnostics: &[Diagnostic], root: &Path) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let file = diagnostic
                .primary_label()
                .map(|label| {
                    let name = compilation
                        .sources()
                        .get(label.span().file())
                        .unwrap()
                        .name();
                    Path::new(name)
                        .strip_prefix(root)
                        .unwrap()
                        .display()
                        .to_string()
                })
                .unwrap_or_default();
            format!(
                "{file}: {} {}",
                diagnostic.code().map_or("", |code| code.as_str()),
                diagnostic.message()
            )
        })
        .collect()
}

#[test]
fn a_valid_project_checks_and_interprets() {
    let tree = Tree::new();
    let compilation = tree.load();
    assert!(compilation.is_project());
    assert_eq!(compilation.path(), tree.dir.path());
    assert_eq!(compilation.project_name(), Some("demo"));
    assert_eq!(compilation.display_name(), "demo");
    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert!(!compilation.has_errors().unwrap());
    assert_eq!(
        compilation.interpret_main().unwrap(),
        InterpretOutcome::Returned(3)
    );
    // `file` and `parse` are those of `project.bs`.
    let project_file = compilation.sources().get(compilation.file()).unwrap();
    assert_eq!(
        project_file.name(),
        tree.path("project.bs").display().to_string()
    );
    assert_eq!(project_file.text(), PROJECT_FILE);
    assert_eq!(compilation.parse().file(), compilation.file());
    let files = compilation.project_files().unwrap();
    assert_eq!(files.modules().len(), 2);
}

#[test]
fn the_differential_run_starts_at_the_entry_function_of_the_module_main() {
    // A `main` of another module is an ordinary function (decision
    // 0025-modules-imports-and-the-scheduler, §5); the run and the executable start at the one
    // entry function that sema records (§9).
    let tree = Tree::new();
    tree.write(
        "src/shapes.bs",
        "export function main() ~> I32 {\n    9\n}\n",
    );
    tree.write(
        "src/main.bs",
        "function main() ~> I32 {\n    shapes::main();\n    5\n}\n",
    );
    let compilation = tree.load();
    assert_eq!(compilation.diagnostics().unwrap(), []);
    assert_eq!(
        compilation.interpret_main().unwrap(),
        InterpretOutcome::Returned(5)
    );
}

#[test]
fn open_selects_the_mode_by_the_kind_of_the_argument() {
    let tree = Tree::new();
    for argument in [tree.dir.path().to_owned(), tree.path("project.bs")] {
        let compilation = Compilation::open(Some(&argument)).unwrap();
        assert!(compilation.is_project(), "{}", argument.display());
        assert_eq!(compilation.path(), tree.dir.path());
    }
    // A module passed directly is compiled alone; its import is `E0065`.
    let module = tree.path("src/main.bs");
    let single = Compilation::open(Some(&module)).unwrap();
    assert!(!single.is_project());
    assert_eq!(single.project_name(), None);
    assert!(single.project_files().is_none());
    assert_eq!(single.display_name(), module.display().to_string());
    let codes: Vec<_> = single
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str().to_owned())
        .collect();
    assert_eq!(codes, ["E0065"]);

    let error = Compilation::open(Some(Path::new("prog.txt"))).unwrap_err();
    assert!(
        matches!(error, DriverError::NotBackseatSource { .. }),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0026");
    assert_eq!(
        error.to_string(),
        "expected a Backseat source file with the extension `.bs` or a project directory, found \
         `prog.txt`"
    );
}

#[test]
fn a_directory_without_project_bs_is_e0062() {
    let dir = TempDir::new().unwrap();
    let error = Compilation::open(Some(dir.path())).unwrap_err();
    assert!(matches!(error, DriverError::Project(_)), "{error:?}");
    assert_eq!(error.code().as_str(), "E0062");
    assert_eq!(
        error.to_string(),
        format!("no `project.bs` found in `{}`", dir.path().display())
    );
    assert_eq!(
        error.note(),
        Some("a project is a directory with `project.bs` and its modules in `src/`")
    );
    assert_eq!(error.help(), None);

    // Without an argument, only the working directory (the crate's directory) is checked.
    let error = Compilation::open(None).unwrap_err();
    assert_eq!(error.code().as_str(), "E0062");
    assert_eq!(
        error.to_string(),
        "no `project.bs` found in the current directory"
    );
    assert_eq!(
        error.help(),
        Some("pass a source file, for example `backseat check main.bs`")
    );
}

#[test]
fn load_errors_of_project_files_name_the_file() {
    let tree = Tree::new();
    std::fs::write(tree.path("src/census.bs"), b"// \xE4\n").unwrap();
    let error = Compilation::load_project(tree.dir.path()).unwrap_err();
    assert!(
        matches!(&error, DriverError::InvalidUtf8 { path, .. } if *path == tree.path("src/census.bs")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0028");

    let tree = Tree::new();
    std::fs::remove_file(tree.path("project.bs")).unwrap();
    std::fs::create_dir(tree.path("project.bs")).unwrap();
    let error = Compilation::load_project(tree.dir.path()).unwrap_err();
    assert!(
        matches!(&error, DriverError::ReadInput { path, .. } if *path == tree.path("project.bs")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0027");
}

/// A project with diagnostics in every place: an invalid module name, `project.bs` and two
/// modules.
fn erroneous_tree() -> Tree {
    let tree = Tree::new();
    tree.write("project.bs", "project demo; extra\n")
        .write("src/Shapes.bs", "")
        .write(
            "src/main.bs",
            "import census::count;\n\nfunction main() ~> I32 {\n    missing()\n}\n",
        )
        .write(
            "src/census.bs",
            "export function count() ~> I32 {\n    3 3\n}\n",
        );
    tree
}

#[test]
fn diagnostics_are_ordered_by_location_then_file_then_position() {
    let tree = erroneous_tree();
    let compilation = tree.load();
    let diagnostics = compilation.diagnostics().unwrap();
    assert_eq!(
        summarize(&compilation, diagnostics, tree.dir.path()),
        [
            ": E0064 the file name `Shapes.bs` is not a valid module name",
            "project.bs: E0063 the project file contains only the `project` declaration",
            "src/census.bs: E0021 expected `;` or `}`, found `3`",
            "src/main.bs: E0005 cannot find `missing` in this file",
        ]
    );
    assert!(compilation.has_errors().unwrap());
    // The name is still valid: the summary names the project.
    assert_eq!(compilation.display_name(), "demo");
    // A new revision computes the same diagnostics again.
    let mut compilation = compilation;
    compilation.set_execution_policy(ExecutionPolicy::default());
    assert_eq!(compilation.diagnostics().unwrap().len(), 4);
}

#[test]
fn the_in_memory_constructor_gives_the_diagnostics_of_load_project() {
    let tree = erroneous_tree();
    let from_disk = tree.load();
    let modules = [
        ("Shapes", ""),
        (
            "main",
            "import census::count;\n\nfunction main() ~> I32 {\n    missing()\n}\n",
        ),
        ("census", "export function count() ~> I32 {\n    3 3\n}\n"),
    ];
    let from_memory = Compilation::load_project_in_memory(
        tree.dir.path(),
        "project demo; extra\n",
        modules.map(|(path, text)| (ModulePath::new([path]), text.to_owned())),
    )
    .unwrap();
    assert!(from_memory.is_project());
    let names = |compilation: &Compilation| -> Vec<String> {
        compilation
            .sources()
            .iter()
            .map(|(_, file)| file.name().to_owned())
            .collect()
    };
    assert_eq!(names(&from_disk), names(&from_memory));
    assert_eq!(
        summarize(
            &from_disk,
            from_disk.diagnostics().unwrap(),
            tree.dir.path()
        ),
        summarize(
            &from_memory,
            from_memory.diagnostics().unwrap(),
            tree.dir.path()
        )
    );
    assert_eq!(
        from_disk.diagnostics().unwrap(),
        from_memory.diagnostics().unwrap()
    );
}

#[test]
fn a_project_without_a_name_is_named_by_its_directory() {
    let tree = Tree::new();
    tree.write("project.bs", "");
    let compilation = tree.load();
    assert_eq!(compilation.project_name(), None);
    assert_eq!(
        compilation.display_name(),
        tree.dir.path().display().to_string()
    );
    assert!(compilation.has_errors().unwrap());
    let in_memory = Compilation::load_project_in_memory("", "", []).unwrap();
    assert_eq!(in_memory.display_name(), ".");
}

/// The dump text of `stage`.
fn dump(compilation: &Compilation, stage: DumpStage) -> String {
    match compilation
        .dump(stage, Target::x86_64_unknown_linux_musl())
        .unwrap()
    {
        DumpOutcome::Text(text) => text,
        DumpOutcome::HasErrors => panic!("{stage:?} has errors"),
    }
}

/// The heading lines (`// …`) of `text`.
fn headings(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with("// "))
        .collect()
}

#[test]
fn tokens_and_cst_dump_project_bs_and_every_module_with_headings() {
    let compilation = Tree::new().load();
    for stage in [DumpStage::Tokens, DumpStage::Cst] {
        let text = dump(&compilation, stage);
        assert_eq!(
            headings(&text),
            [
                "// project file (project.bs)",
                "// module census (src/census.bs)",
                "// module main (src/main.bs)",
            ],
            "{stage:?}"
        );
        // A blank line before every heading but the first.
        assert_eq!(text.matches("\n\n// module").count(), 2, "{stage:?}");
    }
    let ast = dump(&compilation, DumpStage::Ast);
    assert_eq!(
        headings(&ast),
        [
            "// module census (src/census.bs)",
            "// module main (src/main.bs)"
        ]
    );
    // BIR and LLVM IR are one program, without headings.
    for stage in [DumpStage::Bir, DumpStage::LlvmIr] {
        assert!(
            !dump(&compilation, stage).contains("// module"),
            "{stage:?}"
        );
    }
}

#[test]
fn the_dumps_of_a_project_have_their_diagnostics() {
    let tree = erroneous_tree();
    let compilation = tree.load();
    let codes = |stage| -> Vec<String> {
        summarize(
            &compilation,
            &compilation.dump_diagnostics(stage).unwrap(),
            tree.dir.path(),
        )
    };
    let syntax = [
        ": E0064 the file name `Shapes.bs` is not a valid module name",
        "project.bs: E0063 the project file contains only the `project` declaration",
        "src/census.bs: E0021 expected `;` or `}`, found `3`",
    ];
    assert_eq!(codes(DumpStage::Cst), syntax);
    assert_eq!(codes(DumpStage::Ast), syntax);
    assert_eq!(codes(DumpStage::Tokens), syntax[..1]);
    assert_eq!(codes(DumpStage::Bir).len(), 4);
    for stage in [DumpStage::Bir, DumpStage::LlvmIr] {
        assert_eq!(
            compilation
                .dump(stage, Target::x86_64_unknown_linux_musl())
                .unwrap(),
            DumpOutcome::HasErrors
        );
    }
    // Tokens, CST and AST are dumped also with errors.
    assert!(dump(&compilation, DumpStage::Cst).contains("// module main (src/main.bs)"));
}

#[test]
fn an_invalid_module_name_alone_blocks_bir_and_llvm_ir() {
    let tree = Tree::new();
    tree.write("src/Shapes.bs", "");
    let compilation = tree.load();
    for stage in [DumpStage::Bir, DumpStage::LlvmIr] {
        assert_eq!(
            compilation
                .dump(stage, Target::x86_64_unknown_linux_musl())
                .unwrap(),
            DumpOutcome::HasErrors
        );
    }
}

#[test]
fn the_import_help_of_generated_code_inserts_into_the_file_of_the_insertion_site() {
    // Decision 0034, §4: tokens written in `derive` and injected into `bad` are parsed with
    // `bad`'s operator set, where `<>` is not active: `E0024` (an operator that is not active)
    // with the import help, whose edit goes into `src/bad.bs`, the insertion site, not into the
    // literal's file.
    let modules = [
        (
            "digits",
            "export precedence Joining;\n\nexport infix operator <> (Joining, left) = join;\n\n\
             export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             rhs\n}\n",
        ),
        (
            "derive",
            "export function make() ~> TokenSequence {\n    \
             `{ function eight() ~> I32 { 1 <> 8 } }`\n}\n",
        ),
        ("bad", "comptime {\n    inject(derive::make());\n}\n"),
        ("main", "function main() ~> I32 {\n    0\n}\n"),
    ];
    let compilation = Compilation::load_project_in_memory(
        "",
        "project demo;\n",
        modules.map(|(path, text)| (ModulePath::new([path]), text.to_owned())),
    )
    .unwrap();
    let diagnostics = compilation.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic, got {diagnostics:#?}");
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0024");
    assert_eq!(
        diagnostic.help(),
        ["import it: `import digits::operator <>;`"]
    );
    let [suggestion] = diagnostic.suggestions() else {
        panic!("expected one suggestion");
    };
    assert_eq!(
        suggestion.message(),
        "import the operator `<>` from `digits`"
    );
    let [edit] = suggestion.edits() else {
        panic!("expected one edit");
    };
    let file = compilation.sources().get(edit.span().file()).unwrap();
    assert_eq!(file.name(), "src/bad.bs");
    assert_eq!(u32::from(edit.span().range().start()), 0);
    assert_eq!(edit.new_text(), "import digits::operator <>;\n\n");
}

#[test]
fn compile_time_units_call_functions_by_their_ids_in_the_dumped_program() {
    // Regression test for #530: the units of a block, a field type, a hook and an attribute
    // were built during the construction, with the functions' arena indices as their IDs. The
    // dump shows them with the IDs of the constructed program, as the section of the functions
    // called at compile time and a unit built afterwards (the `comptime` in `main`) do.
    let modules = [
        (
            "util",
            "export function helper() ~> I32 {\n    7\n}\n\n\
             export function handler(T: Type) ~> Unit {\n    helper();\n}\n\n\
             export function Wrap() ~> Type {\n    I32\n}\n\n\
             export function Box(T: Type) ~> Type {\n    class {\n        value: T;\n    }\n}\n",
        ),
        (
            "main",
            "import util::Box;\nimport util::Wrap;\nimport util::handler;\nimport util::helper;\n\n\
             init {\n    on_class_complete(handler);\n}\n\n\
             comptime {\n    helper();\n}\n\n\
             [[util::handler]]\nclass Point {\n    x: Wrap();\n\n    \
             comptime {\n        Memoize(Box)(I32);\n    }\n}\n\n\
             function main() ~> I32 {\n    comptime helper()\n}\n",
        ),
    ];
    let compilation = Compilation::load_project_in_memory(
        "",
        "project demo;\n",
        modules.map(|(path, text)| (ModulePath::new([path]), text.to_owned())),
    )
    .unwrap();
    let text = dump(&compilation, DumpStage::BirWithComptime);
    let (units, called) = text
        .split_once("// functions called at compile time")
        .unwrap();
    // The ID of the function `name` in the section of the functions called at compile time.
    let id = |name: &str| {
        let line = called
            .lines()
            .find(|line| line.contains(&format!(" util::{name}(")))
            .unwrap();
        line.split_whitespace().nth(1).unwrap().to_owned()
    };
    let (helper, handler, wrap, boxed) = (id("helper"), id("handler"), id("Wrap"), id("Box"));
    // The line of each unit that calls or names a function.
    let calls: Vec<(&str, String)> = units
        .split("\nfunction ")
        .skip(1)
        .filter_map(|unit| {
            let name = unit.split('(').next().unwrap();
            let call = unit.lines().find(|line| line.contains("const fn"))?;
            Some((name, call.trim().to_owned()))
        })
        .collect();
    let point = "const main::Point: Type";
    assert_eq!(
        calls,
        [
            (
                "main::comptime@10:1",
                format!("%1 = call const {helper}() on_return bb1")
            ),
            (
                "main::type@16:8",
                format!("%0 = call const {wrap}() on_return bb1")
            ),
            (
                "main::comptime@18:5",
                format!("%1 = intrinsic Memoize(const {boxed}, const I32: Type) on_return bb1"),
            ),
            (
                "main::Point::attribute@14:3",
                format!("%0 = call const {handler}({point}) on_return bb1"),
            ),
            (
                "main::Point::hook@7:5",
                format!("%0 = call const {handler}({point}) on_return bb1"),
            ),
            (
                "main::comptime@24:5",
                format!("%0 = call const {helper}() on_return bb1")
            ),
        ]
    );
}
