//! Tests of `backseat check`, `build`, `dump` and `fmt` on projects that run the built
//! executable (decision 0025-modules-imports-and-the-scheduler, §1–§4, §11, §12, §17, §18).
//!
//! Every test works in a fresh temporary directory, which is the working directory of the
//! executable, and names the project by a relative path (or by none), so diagnostics show stable
//! file names. Building needs `clang` and `ld.lld` on `PATH` and `BACKSEAT_MUSL_DIR`, as
//! provided by the Nix dev shell.
#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// Exit status for compile errors and I/O errors.
const EXIT_FAILURE: i32 = 1;

/// A valid project `shapes_demo`: `main` imports `count` from `census`.
const VALID: &[(&str, &str)] = &[
    ("shapes_demo/project.bs", "project shapes_demo;\n"),
    (
        "shapes_demo/src/main.bs",
        "import census::count;\n\nfunction main() ~> I32 {\n    count()\n}\n",
    ),
    (
        "shapes_demo/src/census.bs",
        "export function count() ~> I32 {\n    42\n}\n",
    ),
];

/// A project with diagnostics in every place: an invalid module name (`E0064`), `project.bs`
/// (`E0063`), a syntax error in `census` and an import of a function that `census` does not
/// export, whose secondary label is in `census.bs`.
const ERRONEOUS: &[(&str, &str)] = &[
    ("shapes_demo/project.bs", "project shapes_demo; extra\n"),
    ("shapes_demo/src/Bad.bs", ""),
    (
        "shapes_demo/src/main.bs",
        "import census::helper;\n\nfunction main() ~> I32 {\n    helper()\n}\n",
    ),
    (
        "shapes_demo/src/census.bs",
        "function helper() ~> I32 {\n    1 2\n}\n",
    ),
];

/// A valid project `symbols_demo` for the `bir` and `llvm-ir` dumps (decision
/// 0025-modules-imports-and-the-scheduler, §9, §17): functions of the modules `main`, `census`
/// and `geometry::shapes`, a static function, a `main` of another module and the extern function
/// `putchar`, declared with one signature in `main` and in `census`.
const SYMBOLS: &[(&str, &str)] = &[
    ("symbols_demo/project.bs", "project symbols_demo;\n"),
    (
        "symbols_demo/src/main.bs",
        "import census::count;\nimport geometry::shapes::Square;\n\n\
         unsafe extern function putchar(c: I32) ~> I32;\n\n\
         function helper() ~> I32 {\n    Square::sides()\n}\n\n\
         function main() ~> I32 {\n    unsafe { putchar(count()) };\n    \
         geometry::shapes::main();\n    helper()\n}\n",
    ),
    (
        "symbols_demo/src/census.bs",
        "unsafe extern function putchar(character: I32) ~> I32;\n\n\
         export function count() ~> I32 {\n    unsafe { putchar(10) }\n}\n",
    ),
    (
        "symbols_demo/src/geometry/shapes.bs",
        "export class Square {\n    side: I32;\n\n    function sides() ~> I32 {\n        4\n    }\n}\n\n\
         export function main() ~> I32 {\n    0\n}\n",
    ),
];

/// A temporary working directory for the `backseat` executable.
struct Workspace {
    /// The directory; removed when the workspace is dropped.
    dir: TempDir,
}

impl Workspace {
    /// Creates a workspace with the files `files` (relative path and contents).
    fn with_files(files: &[(&str, &str)]) -> Self {
        let workspace = Self {
            dir: TempDir::new().unwrap(),
        };
        for (name, text) in files {
            workspace.write(name, text);
        }
        workspace
    }

    /// Writes the file `name` with `text`, creating its directories.
    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// The path `name` in the workspace.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The contents of the file `name`.
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    /// Runs `backseat` with `args` in the directory `cwd` of the workspace, without color and
    /// with the linker variables removed.
    fn backseat_in(&self, cwd: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_backseat"))
            .args(args)
            .current_dir(self.path(cwd))
            .env_remove("BACKSEAT_LINKER")
            .env_remove("BACKSEAT_LLD")
            .env_remove("NO_COLOR")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    /// Runs `backseat` with `args` in the workspace.
    fn backseat(&self, args: &[&str]) -> Output {
        self.backseat_in("", args)
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Asserts that `output` succeeded and printed nothing.
fn assert_silent_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    assert_eq!(stdout(output), "");
    assert_eq!(stderr(output), "");
}

/// Asserts that `output` failed with exit status 1 and printed nothing to stdout, and returns
/// stderr.
fn assert_failure(output: &Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(EXIT_FAILURE),
        "{}",
        stderr(output)
    );
    assert_eq!(stdout(output), "");
    stderr(output)
}

/// Runs `executable` and returns its exit code.
fn run(executable: &Path) -> Option<i32> {
    Command::new(executable)
        .stdin(Stdio::null())
        .status()
        .unwrap()
        .code()
}

#[test]
fn check_accepts_a_valid_project_by_directory_by_project_bs_and_without_argument() {
    let workspace = Workspace::with_files(VALID);
    assert_silent_success(&workspace.backseat(&["check", "shapes_demo"]));
    assert_silent_success(&workspace.backseat(&["check", "shapes_demo/project.bs"]));
    assert_silent_success(&workspace.backseat_in("shapes_demo", &["check"]));
    assert_silent_success(&workspace.backseat_in("shapes_demo", &["check", "."]));
}

#[test]
fn check_of_a_project_renders_diagnostics_in_order_across_files() {
    let workspace = Workspace::with_files(ERRONEOUS);
    let error = assert_failure(&workspace.backseat(&["check", "shapes_demo"]));
    assert!(
        error.ends_with("Error: could not compile `shapes_demo` due to 4 errors\n"),
        "{error}"
    );
    insta::assert_snapshot!(error);
    // `build` reports the same and writes nothing.
    let build = assert_failure(&workspace.backseat(&["build", "shapes_demo"]));
    assert_eq!(build, error);
    assert!(!workspace.path("shapes_demo/build").exists());
}

#[test]
fn display_names_follow_the_path_as_reached_from_the_argument() {
    let workspace = Workspace::with_files(ERRONEOUS);
    let without_argument = assert_failure(&workspace.backseat_in("shapes_demo", &["check"]));
    assert!(
        without_argument.contains("─[ src/main.bs:"),
        "{without_argument}"
    );
    assert!(
        without_argument.contains("─[ project.bs:"),
        "{without_argument}"
    );
    let dot = assert_failure(&workspace.backseat_in("shapes_demo", &["check", "."]));
    assert!(dot.contains("─[ ./src/main.bs:"), "{dot}");
    let named = assert_failure(&workspace.backseat(&["check", "shapes_demo/project.bs"]));
    assert!(named.contains("─[ shapes_demo/src/main.bs:"), "{named}");
}

#[test]
fn a_project_without_a_name_is_summarized_by_its_directory() {
    let workspace = Workspace::with_files(VALID);
    workspace.write("shapes_demo/project.bs", "// no declaration\n");
    let error = assert_failure(&workspace.backseat(&["check", "shapes_demo"]));
    insta::assert_snapshot!(error);
    let error = assert_failure(&workspace.backseat_in("shapes_demo", &["build"]));
    assert!(
        error.ends_with("Error: could not compile `.` due to 1 error\n"),
        "{error}"
    );
}

#[test]
fn a_directory_without_project_bs_is_e0062() {
    let workspace = Workspace::with_files(&[("empty/README.md", "")]);
    for command in ["check", "build"] {
        assert_eq!(
            assert_failure(&workspace.backseat(&[command, "empty"])),
            "[E0062] Error: no `project.bs` found in `empty`\n  Note: a project is a directory \
             with `project.bs` and its modules in `src/`\n"
        );
        assert_eq!(
            assert_failure(&workspace.backseat(&[command])),
            "[E0062] Error: no `project.bs` found in the current directory\n  Help: pass a source \
             file, for example `backseat check main.bs`\n  Note: a project is a directory with \
             `project.bs` and its modules in `src/`\n"
        );
    }
    assert_eq!(
        assert_failure(&workspace.backseat(&["dump", "tokens"])),
        "[E0062] Error: no `project.bs` found in the current directory\n  Help: pass a source \
         file, for example `backseat check main.bs`\n  Note: a project is a directory with \
         `project.bs` and its modules in `src/`\n"
    );
}

#[test]
fn build_of_a_project_writes_build_name_by_default_and_to_output_with_o() {
    let workspace = Workspace::with_files(VALID);
    assert_silent_success(&workspace.backseat(&["build", "shapes_demo"]));
    assert_eq!(
        run(&workspace.path("shapes_demo/build/shapes_demo")),
        Some(42)
    );

    assert_silent_success(&workspace.backseat_in("shapes_demo", &["build"]));
    assert_silent_success(&workspace.backseat(&["build", "shapes_demo", "-o", "demo"]));
    assert_eq!(run(&workspace.path("demo")), Some(42));
}

#[test]
fn build_of_a_project_rejects_invalid_output_paths() {
    let workspace = Workspace::with_files(VALID);
    workspace.write("shapes_demo/build", "");
    assert_eq!(
        assert_failure(&workspace.backseat(&["build", "shapes_demo"])),
        "[E0030] Error: the build directory shapes_demo/build is a file\n  Help: choose the \
         output path with `-o`\n"
    );
    assert_eq!(
        assert_failure(&workspace.backseat(&[
            "build",
            "shapes_demo",
            "-o",
            "shapes_demo/src/census.bs"
        ])),
        "[E0030] Error: the output path shapes_demo/src/census.bs is a source file of the \
         project; specify a different output path\n"
    );
    assert_eq!(
        workspace.read("shapes_demo/src/census.bs"),
        "export function count() ~> I32 {\n    42\n}\n"
    );
}

#[test]
fn dump_of_a_project_prints_every_file_under_a_heading() {
    let workspace = Workspace::with_files(VALID);
    for stage in ["tokens", "cst", "ast"] {
        let output = workspace.backseat(&["dump", stage, "shapes_demo"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stderr(&output), "");
        insta::assert_snapshot!(format!("dump_{stage}"), stdout(&output));
    }
}

#[test]
fn the_ast_dump_of_a_project_names_the_initialization_of_each_module() {
    // In a project, the `init` line names the module's `init` (decision 0026, §1, §14; #401).
    let workspace = Workspace::with_files(&[
        ("shapes_demo/project.bs", "project shapes_demo;\n"),
        (
            "shapes_demo/src/main.bs",
            "import census::count;\n\ninit {\n}\n\nfunction main() ~> I32 {\n    count()\n}\n",
        ),
        (
            "shapes_demo/src/census.bs",
            "init {\n    on_class_complete(count);\n}\n\nexport function count() ~> I32 {\n    42\n}\n",
        ),
    ]);
    let output = workspace.backseat(&["dump", "ast", "shapes_demo"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    insta::assert_snapshot!(stdout(&output));
}

#[test]
fn bir_and_llvm_ir_of_a_project_are_one_program_with_qualified_names() {
    let workspace = Workspace::with_files(SYMBOLS);
    for stage in ["bir", "llvm-ir"] {
        let output = workspace.backseat(&["dump", stage, "symbols_demo"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stderr(&output), "");
        insta::assert_snapshot!(format!("dump_{stage}"), stdout(&output));
    }
    let output = workspace.backseat(&["build", "symbols_demo"]);
    assert_silent_success(&output);
    assert_eq!(
        run(&workspace.path("symbols_demo/build/symbols_demo")),
        Some(4)
    );
}

#[test]
fn the_legal_circular_import_example_holds_the_qualified_symbols() {
    // The fixture `tests/modules/circular-import` (decision 0025, Examples), which the fixture
    // runner builds, runs and interprets.
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/modules/circular-import"
    );
    let workspace = Workspace::with_files(&[]);
    let output = workspace.backseat(&["dump", "llvm-ir", fixture]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let ir = stdout(&output);
    for expected in [
        "; ModuleID = 'shapes_demo'\n",
        "source_filename = \"shapes_demo\"\n",
        "define internal i32 @\"shapes::Point::seen\"()",
        "define internal i32 @backseat.main()",
        "define i32 @main()",
    ] {
        assert!(ir.contains(expected), "{expected}\n{ir}");
    }
    // `main` does not reach the exported `census::count` and `shapes::total` at runtime, so they
    // are not lowered (decision 0033-core-library-and-prelude, §14).
    for unreached in ["census::count", "shapes::total"] {
        assert!(!ir.contains(unreached), "{unreached}\n{ir}");
    }
}

#[test]
fn dump_of_a_project_with_errors_shows_the_diagnostics_of_the_stage() {
    let workspace = Workspace::with_files(ERRONEOUS);
    let output = workspace.backseat(&["dump", "cst", "shapes_demo"]);
    let error = assert_failure_with_dump(&output);
    assert!(
        error.starts_with("[E0064] Error: the file name `Bad.bs`"),
        "{error}"
    );
    assert!(
        error.ends_with("Error: could not compile `shapes_demo` due to 3 errors\n"),
        "{error}"
    );
    let output = workspace.backseat(&["dump", "bir", "shapes_demo"]);
    assert!(assert_failure(&output).ends_with("due to 4 errors\n"));
}

/// The companion program "Finalize on demand" of decision 0025: `main`'s block reflects on
/// `tags::Tagged`, so `tags` is constructed, and its block runs, before `main`'s block finishes.
const FINALIZE_ON_DEMAND: &[(&str, &str)] = &[
    ("tagged/project.bs", "project tagged;\n"),
    (
        "tagged/src/main.bs",
        "import tags::Tagged;\n\ncomptime {\n    \
         inject(`{ function seen() ~> I32 { $(field_count(Tagged)) } }`);\n}\n\n\
         function main() ~> I32 {\n    seen()\n}\n",
    ),
    (
        "tagged/src/tags.bs",
        "export class Tagged {\n    a: I32;\n\n    comptime {\n        \
         inject(`{ b: I32; }`);\n    }\n}\n",
    ),
];

#[test]
fn dump_bir_with_comptime_units_lists_the_units_of_a_project_in_the_fixed_order() {
    // `tags`'s block finishes first, but the units are listed in module-path order, then
    // source order, with qualified names (decision 0025, §10).
    let workspace = Workspace::with_files(FINALIZE_ON_DEMAND);
    let output = workspace.backseat(&["dump", "bir", "--comptime", "tagged"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let dump = stdout(&output);
    let main = dump.find("function main::comptime@3:1()").unwrap();
    let tags = dump.find("function tags::comptime@4:5()").unwrap();
    assert!(main < tags, "{dump}");
    insta::assert_snapshot!(dump);
}

/// Asserts that `output` failed with exit status 1 after printing a dump, and returns stderr.
fn assert_failure_with_dump(output: &Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(EXIT_FAILURE),
        "{}",
        stderr(output)
    );
    assert!(stdout(output).starts_with("// project file (project.bs)\n"));
    stderr(output)
}

/// An unformatted project: `project.bs`, two modules and a module with an invalid name.
const UNFORMATTED: &[(&str, &str)] = &[
    ("demo/project.bs", "project   demo ;\n"),
    ("demo/src/main.bs", "function main()~>I32{0}\n"),
    ("demo/src/util.bs", "function util()~>I32{1}\n"),
    ("single.bs", "function single()~>I32{2}\n"),
];

#[test]
fn fmt_formats_project_bs_and_every_module() {
    let workspace = Workspace::with_files(UNFORMATTED);
    assert_silent_success(&workspace.backseat(&["fmt", "demo"]));
    assert_eq!(workspace.read("demo/project.bs"), "project demo;\n");
    assert_eq!(
        workspace.read("demo/src/main.bs"),
        "function main() ~> I32 {\n    0\n}\n"
    );
    assert_eq!(
        workspace.read("demo/src/util.bs"),
        "function util() ~> I32 {\n    1\n}\n"
    );
    assert_eq!(workspace.read("single.bs"), "function single()~>I32{2}\n");

    // Without an argument, the project in the current directory.
    let workspace = Workspace::with_files(UNFORMATTED);
    assert_silent_success(&workspace.backseat_in("demo", &["fmt"]));
    assert_eq!(workspace.read("demo/project.bs"), "project demo;\n");
}

#[test]
fn fmt_formats_a_file_named_by_several_arguments_once() {
    let workspace = Workspace::with_files(UNFORMATTED);
    let output = workspace.backseat(&[
        "fmt",
        "--check",
        "demo",
        "demo/project.bs",
        "demo/src/main.bs",
        "./demo/src/util.bs",
        "single.bs",
    ]);
    assert_eq!(
        assert_failure(&output),
        "[E0035] Error: `demo/project.bs` would be reformatted\n\
         [E0035] Error: `demo/src/main.bs` would be reformatted\n\
         [E0035] Error: `demo/src/util.bs` would be reformatted\n\
         [E0035] Error: `single.bs` would be reformatted\n"
    );
}

#[test]
fn fmt_reports_left_out_files_and_missing_project_files() {
    let workspace = Workspace::with_files(UNFORMATTED);
    workspace.write("demo/src/My-Util.bs", "function x()~>I32{3}\n");
    workspace.write("empty/README.md", "");
    let output = workspace.backseat(&["fmt", "demo", "empty"]);
    assert_eq!(
        assert_failure(&output),
        "[E0064] Error: the file name `My-Util.bs` is not a valid module name\n  Help: rename \
         it to `my_Util.bs`\n  Note: `My-Util` is not an identifier\n\
         [E0062] Error: no `project.bs` found in `empty`\n  Note: a project is a directory with \
         `project.bs` and its modules in `src/`\n"
    );
    // The valid files are formatted; the left-out one is not.
    assert_eq!(workspace.read("demo/project.bs"), "project demo;\n");
    assert_eq!(
        workspace.read("demo/src/My-Util.bs"),
        "function x()~>I32{3}\n"
    );
}

/// A project whose module `main` uses the operator `<>`, which it imports from `digits`, in a
/// body and in a literal, after the prelude directive and unsorted imports.
const OPERATORS: &[(&str, &str)] = &[
    ("ops/project.bs", "project ops;\n"),
    (
        "ops/src/digits.bs",
        "export precedence Joining;\n\nexport infix operator <> (Joining, left) = join;\n\n\
         export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
         lhs\n}\n",
    ),
    (
        "ops/src/main.bs",
        "prelude=false;\nimport digits::operator  <>;\nimport core::I32;\nimport \
         core::TokenSequence;\nimport digits::join;\nfunction zero() ~> I32 { 0 }\nfunction main() ~> \
         I32 { 1<>2<>3 }\nfunction code() ~> TokenSequence { `{ function f() ~> I32 { 1<>2 } }` }\n",
    ),
];

/// `ops/src/main.bs` formatted with the project's operator sets.
const OPERATORS_MAIN: &str = "prelude = false;\n\nimport core::I32;\nimport core::TokenSequence;\n\
                              import digits::join;\nimport digits::operator <>;\n\nfunction \
                              zero() ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    1 <> 2 <> 3\n}\n\nfunction code() ~> \
                              TokenSequence {\n    `{\n        function f() ~> I32 {\n            \
                              1 <> 2\n        }\n    }`\n}\n";

#[test]
fn fmt_of_a_project_uses_the_operator_sets_of_its_modules() {
    let workspace = Workspace::with_files(OPERATORS);
    assert_silent_success(&workspace.backseat(&["fmt", "ops"]));
    assert_eq!(workspace.read("ops/src/main.bs"), OPERATORS_MAIN);
    // Idempotent.
    assert_silent_success(&workspace.backseat(&["fmt", "--check", "ops"]));
}

#[test]
fn fmt_of_a_module_file_alone_keeps_bodies_with_imported_operators() {
    let workspace = Workspace::with_files(OPERATORS);
    // A module named directly is a single file: the import from `digits` fails there, which
    // the formatter does not report (only lexical and syntax diagnostics), and the bodies that
    // use `<>` are kept as written; the preamble and the other declarations are formatted.
    assert_silent_success(&workspace.backseat(&["fmt", "ops/src/main.bs"]));
    let formatted = "prelude = false;\n\nimport core::I32;\nimport core::TokenSequence;\nimport \
                     digits::join;\nimport digits::operator <>;\n\nfunction zero() ~> I32 {\n    \
                     0\n}\nfunction main() ~> I32 { 1<>2<>3 }\nfunction code() ~> TokenSequence {\n    `{ function f() ~> \
                     I32 { 1<>2 } }`\n}\n";
    assert_eq!(workspace.read("ops/src/main.bs"), formatted);
    // Idempotent.
    assert_silent_success(&workspace.backseat(&["fmt", "--check", "ops/src/main.bs"]));
    // The project formats the rest.
    assert_silent_success(&workspace.backseat(&["fmt", "ops"]));
    assert_eq!(workspace.read("ops/src/main.bs"), OPERATORS_MAIN);
    assert_silent_success(&workspace.backseat(&["fmt", "--check", "ops/src/main.bs"]));
}

/// Copies the multi-file fixture `tests/modules/<name>` (decision 0025, §16) into the workspace
/// as `<name>`, so that its diagnostics show the stable display names `<name>/src/…`.
fn copy_fixture(workspace: &Workspace, name: &str) {
    copy_directory(workspace, "tests/modules", name);
}

/// Copies the directory `<parent>/<name>` of the repository, a multi-file fixture or an example
/// project, into the workspace as `<name>`.
fn copy_directory(workspace: &Workspace, parent: &str, name: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(parent)
        .join(name);
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for entry in std::fs::read_dir(source.join(&relative)).unwrap() {
            let entry = entry.unwrap();
            let path = relative.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                pending.push(path);
            } else {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                workspace.write(&format!("{name}/{}", path.display()), &text);
            }
        }
    }
}

#[test]
fn check_renders_the_diagnostics_of_the_module_fixtures() {
    // The rendered diagnostics of Milestone 3c.1 (#394) for the fixtures that pin them: `E0041`
    // (a circular compile-time dependency between modules) with labels in two files and the
    // chain note; `E0066` (no such module or declaration), `E0067` (a declaration that is not
    // exported) with its label in the other module, and `E0004` (an import against a
    // declaration); `E0068` (an ambiguous first segment) with its notes; and `E0001` (no
    // `main`) in a project without `src/main.bs`. `build` reports the same.
    for name in [
        "cross-module-cycle",
        "imports-and-names",
        "ambiguous-first-segment",
        "missing-entry-point",
    ] {
        let workspace = Workspace::with_files(&[]);
        copy_fixture(&workspace, name);
        let error = assert_failure(&workspace.backseat(&["check", name]));
        insta::assert_snapshot!(format!("check_{name}"), error);
        let build = assert_failure(&workspace.backseat(&["build", name]));
        assert_eq!(build, error, "{name}");
    }
}

#[test]
fn check_renders_the_diagnostics_without_location() {
    // `E0064` (a file or directory below `src/` whose name is not a valid module name), each
    // with its reason and, where one follows, a new name, and `E0062` (no `project.bs` where a
    // project is expected). The valid module `main` is still checked.
    let workspace = Workspace::with_files(&[
        ("demo/project.bs", "project demo;\n"),
        ("demo/src/main.bs", "function main() ~> I32 {\n    0\n}\n"),
        ("demo/src/Shapes.bs", ""),
        ("demo/src/my-shapes.bs", ""),
        ("demo/src/import.bs", ""),
        ("demo/src/My Shapes/a.bs", ""),
        ("demo/src/super/b.bs", ""),
        ("empty/README.md", ""),
    ]);
    let error = assert_failure(&workspace.backseat(&["check", "demo"]));
    insta::assert_snapshot!("check_e0064", error);
    let error = assert_failure(&workspace.backseat(&["check", "empty"]));
    insta::assert_snapshot!("check_e0062", error);
}

#[test]
fn the_reference_program_of_milestone_3c_builds_runs_and_dumps_its_hook_runs() {
    // `examples/shapes_demo/` (decision 0024 §14, decision 0026, Examples): `build` and `run`
    // give exit status 3. The AST dump shows the `init` line with its registrations, the
    // members that the hook runs injected with their origins in `src/derive.bs` and a `hook:`
    // line per run at the end of `Point`; `dump bir --comptime` lists the hook units in the
    // fixed order, after the runtime program with the injected `shapes::Point::fields` (decision
    // 0026 §14).
    let workspace = Workspace::with_files(&[]);
    copy_directory(&workspace, "examples", "shapes_demo");
    let output = workspace.backseat(&["build", "shapes_demo"]);
    assert_silent_success(&output);
    assert_eq!(
        run(&workspace.path("shapes_demo/build/shapes_demo")),
        Some(3)
    );
    let output = workspace.backseat(&["run", "shapes_demo"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));

    let output = workspace.backseat(&["dump", "ast", "shapes_demo"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let ast = stdout(&output);
    for expected in [
        " registers derive::add_tag (6:5), derive::add_fields (7:5)\n",
        " injected by shapes::Point::hook@6:5 at src/derive.bs:2:5\n",
        " injected by shapes::Point::hook@7:5 at src/derive.bs:6:5\n",
        "    hook: shapes::Point::hook@6:5 derive::add_tag committed\n    \
         hook: shapes::Point::hook@7:5 derive::add_fields committed\n",
    ] {
        assert!(ast.contains(expected), "{expected}\n{ast}");
    }
    insta::assert_snapshot!("dump_ast_shapes_demo", ast);

    let output = workspace.backseat(&["dump", "bir", "--comptime", "shapes_demo"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let bir = stdout(&output);
    let first = bir
        .find("function shapes::Point::hook@6:5() ~> Unit {")
        .unwrap();
    let second = bir
        .find("function shapes::Point::hook@7:5() ~> Unit {")
        .unwrap();
    assert!(first < second, "{bir}");
    insta::assert_snapshot!("dump_bir_comptime_shapes_demo", bir);
}

#[test]
fn attribute_runs_end_their_class_before_the_hook_runs_in_the_dumps() {
    // Decision 0036 §16 (#498): the example "The reference program's attribute" (without the
    // arithmetic in the block) shows its run as `shapes::Point::attribute@1:3` and the members it
    // injected with their origin in `src/derive.bs`; with a hook of `shapes`, the `attribute:`
    // line comes before the `hook:` line, and `dump bir --comptime` lists the attribute unit
    // before the hook unit, in the fixed order of §12.
    let workspace = Workspace::with_files(&[]);
    copy_directory(&workspace, "tests/attributes", "handler-of-another-module");
    let output = workspace.backseat(&["dump", "ast", "handler-of-another-module"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let ast = stdout(&output);
    for expected in [
        "    attribute: attr0 derive::add_fields @ 0..22\n",
        " injected by shapes::Point::attribute@1:3 at src/derive.bs:2:5\n",
        "    attribute: shapes::Point::attribute@1:3 derive::add_fields committed\n",
    ] {
        assert!(ast.contains(expected), "{expected}\n{ast}");
    }

    let workspace = Workspace::with_files(&[]);
    copy_directory(&workspace, "tests/attributes", "attributes-and-hooks");
    let output = workspace.backseat(&["dump", "ast", "attributes-and-hooks"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let ast = stdout(&output);
    assert!(
        ast.contains(
            "    attribute: shapes::Point::attribute@5:3 derive::add_fields committed\n    \
             hook: shapes::Point::hook@2:5 derive::add_tag committed\n"
        ),
        "{ast}"
    );
    insta::assert_snapshot!("dump_ast_attributes_and_hooks", ast);
    let output = workspace.backseat(&["dump", "bir", "--comptime", "attributes-and-hooks"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let bir = stdout(&output);
    let attribute = bir
        .find("function shapes::Point::attribute@5:3() ~> Unit {")
        .unwrap();
    let hook = bir
        .find("function shapes::Point::hook@2:5() ~> Unit {")
        .unwrap();
    assert!(attribute < hook, "{bir}");
    insta::assert_snapshot!("dump_bir_comptime_attributes_and_hooks", bir);
}

#[test]
fn check_renders_the_diagnostics_of_the_attribute_fixtures() {
    // The rendered diagnostics of decision 0036 that the fixtures cannot pin (#498): a cycle
    // through an attribute run (`E0041`, a circular compile-time dependency between modules,
    // with the attribute unit in the chain), a handler that is not exported (`E0067`), an
    // attribute of an injected class resolved where it is inserted (`E0005`, a name that is not
    // declared, with the note on the module of the tokens and the help to bind it), and a bound
    // path whose referent is no handler (`E0074`, a handler that is not `(T: Type) ~> Unit`).
    for name in [
        "attribute-cycle",
        "handler-not-exported",
        "injected-class-of-another-module",
        "bound-handler-invalid",
    ] {
        let workspace = Workspace::with_files(&[]);
        copy_directory(&workspace, "tests/attributes", name);
        let error = assert_failure(&workspace.backseat(&["check", name]));
        insta::assert_snapshot!(format!("check_{name}"), error);
    }
    for name in [
        "rejected-handlers",
        "unresolved-handlers",
        "failed-run",
        "order-with-hooks-duplicate",
        "handler-signature",
    ] {
        let file = format!("{name}.bs");
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/attributes")
                .join(&file),
        )
        .unwrap();
        let workspace = Workspace::with_files(&[(&file, &text)]);
        let error = assert_failure(&workspace.backseat(&["check", &file]));
        insta::assert_snapshot!(format!("check_{name}"), error);
    }
}

#[test]
fn check_renders_the_diagnostics_of_the_hook_fixtures() {
    // The rendered diagnostics of the examples of decision 0026 whose labels, notes and helps
    // the fixtures cannot pin: "A failed hook run" (`E0004`, a duplicate, with labels in
    // `src/shapes.bs` and `src/derive.bs`); "A name of the handler's module" (`E0005`, a name
    // that is not declared, with the note and, for a non-exported and an exported `helper`, the
    // help to bind it where the literal is written, decision 0035 §11); a cycle through a hook
    // run (`E0041`, a circular compile-time dependency between modules, with the hook unit in
    // the chain); "Future events only" rejected (`E0059`, no such static function, with the
    // label at 10:23, the note and the help); "Registrations in the wrong place and wrong
    // handlers" (`E0073`, `E0004`, `E0074`); and "What an initialization rejects" (`E0049`,
    // `E0045`, `E0072`). `build` reports the same.
    for name in [
        "hook-injects-duplicate",
        "handler-module-name-private",
        "handler-module-name",
        "hook-cycle",
    ] {
        let workspace = Workspace::with_files(&[]);
        copy_directory(&workspace, "tests/hooks", name);
        let error = assert_failure(&workspace.backseat(&["check", name]));
        insta::assert_snapshot!(format!("check_{name}"), error);
        let build = assert_failure(&workspace.backseat(&["build", name]));
        assert_eq!(build, error, "{name}");
    }
    for name in ["late-registration", "wrong-registrations", "init-rejects"] {
        let file = format!("{name}.bs");
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/hooks")
                .join(&file),
        )
        .unwrap();
        let workspace = Workspace::with_files(&[(&file, &text)]);
        let error = assert_failure(&workspace.backseat(&["check", &file]));
        insta::assert_snapshot!(format!("check_{name}"), error);
    }
}

#[test]
fn the_hygiene_example_dumps_the_bound_name_and_renders_the_help() {
    // The example "A non-exported helper, and a shadowing name at the insertion site" of
    // decision 0035: `dump tokens`, `dump cst` and `dump ast` show the marked path of the
    // literal, and the injected call's callee is the bound name with its referent
    // (`name #helper → derive::helper`, §7); the BIR calls `derive::helper` (`fn6`), not the
    // `helper` of `main`.
    let workspace = Workspace::with_files(&[]);
    copy_directory(
        &workspace,
        "tests/hygiene",
        "shadowing-name-at-insertion-site",
    );
    let project = "shadowing-name-at-insertion-site";
    for stage in ["tokens", "cst", "ast"] {
        let output = workspace.backseat(&["dump", stage, project]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        insta::assert_snapshot!(format!("dump_{stage}_hygiene"), stdout(&output));
    }
    let ast = stdout(&workspace.backseat(&["dump", "ast", project]));
    assert!(
        // The placeholder bodies of `core`'s body-less functions (decision
        // 0033-core-library-and-prelude, §2) precede the injected code in the store.
        ast.contains("callee: expr35 name #helper → derive::helper @ file #1 103..110"),
        "{ast}"
    );
    let bir = stdout(&workspace.backseat(&["dump", "bir", project]));
    assert!(
        bir.contains("function fn6 derive::helper() ~> I32 {"),
        "{bir}"
    );
    let answer = bir
        .split("function fn8 main::answer() ~> I32 {")
        .nth(1)
        .unwrap();
    assert!(
        answer
            .trim_start()
            .lines()
            .take(4)
            .any(|line| line.contains("call const fn6()")),
        "{bir}"
    );

    // Its variant without the marker and without the `helper` of `main`: `E0005` (an undeclared
    // name) with the note and the help to bind the name where the literal is written (§11).
    let variant = "without-marker-unresolved";
    copy_directory(&workspace, "tests/hygiene", variant);
    let error = assert_failure(&workspace.backseat(&["check", variant]));
    insta::assert_snapshot!(format!("check_{variant}"), error);
}

#[test]
fn core_and_intrinsic_are_reserved_module_names() {
    // Decision 0031 §6 and decision 0033 §2: `src/core.bs`, `src/intrinsic.bs` and the
    // directories of the same names are `E0064` (an invalid module name), with a note on what
    // the name is reserved for; below the top level the names are free.
    let workspace = Workspace::with_files(&[
        ("demo/project.bs", "project demo;\n"),
        ("demo/src/main.bs", "function main() ~> I32 {\n    0\n}\n"),
        (
            "demo/src/core.bs",
            "export function f() ~> I32 {\n    1\n}\n",
        ),
        (
            "demo/src/intrinsic.bs",
            "export function g() ~> I32 {\n    1\n}\n",
        ),
        (
            "demo/src/core/inner.bs",
            "export function h() ~> I32 {\n    1\n}\n",
        ),
        (
            "demo/src/intrinsic/inner.bs",
            "export function k() ~> I32 {\n    1\n}\n",
        ),
        (
            "demo/src/util/core.bs",
            "export function m() ~> I32 {\n    1\n}\n",
        ),
    ]);
    let output = workspace.backseat(&["check", "demo"]);
    assert_eq!(
        assert_failure(&output),
        "[E0064] Error: the directory name `core` is not a valid module name\n  Note: reserved \
         for the core library\n\
         [E0064] Error: the file name `core.bs` is not a valid module name\n  Note: reserved for \
         the core library\n\
         [E0064] Error: the directory name `intrinsic` is not a valid module name\n  Note: \
         reserved for intrinsic attributes\n\
         [E0064] Error: the file name `intrinsic.bs` is not a valid module name\n  Note: \
         reserved for intrinsic attributes\n\
         Error: could not compile `demo` due to 4 errors\n"
    );
}

/// The repository's directory `relative`, e.g. `examples/operators`.
fn repository_directory(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

/// The files of the project in the repository's directory `relative`: `project.bs` and the
/// modules directly in `src/`, as (path below `name`, contents), sorted.
fn project_files(relative: &str, name: &str) -> Vec<(String, String)> {
    let directory = repository_directory(relative);
    let mut files: Vec<(String, String)> = ["", "src"]
        .iter()
        .flat_map(|sub| std::fs::read_dir(directory.join(sub)).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| {
            let relative = path.strip_prefix(&directory).unwrap().to_str().unwrap();
            (
                format!("{name}/{relative}"),
                std::fs::read_to_string(&path).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

/// A workspace with a copy of the project in the repository's directory `relative` under `name`.
fn copy_of_project(relative: &str, name: &str) -> (Workspace, Vec<(String, String)>) {
    let files = project_files(relative, name);
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    (Workspace::with_files(&borrowed), files)
}

#[test]
fn fmt_leaves_the_operators_example_unchanged() {
    // The reference program of Milestone 4 is formatted (C15; decision 0031, §15): `fmt --check`
    // accepts the example itself, and formatting a copy changes no file.
    let workspace = Workspace::with_files(&[]);
    let example = repository_directory("examples/operators");
    assert_silent_success(&workspace.backseat(&["fmt", "--check", example.to_str().unwrap()]));
    let (workspace, files) = copy_of_project("examples/operators", "operators");
    assert_eq!(files.len(), 5, "{files:?}");
    assert_silent_success(&workspace.backseat(&["fmt", "operators"]));
    for (path, text) in &files {
        assert_eq!(&workspace.read(path), text, "{path}");
    }
}

#[test]
fn fmt_of_a_project_keeps_the_grouping_of_cores_operators_and_is_idempotent() {
    // `1+2*( 3-4 )` formats to `1 + 2 * (3 - 4)` with the prelude's operators, and the formatted
    // project is left as it is (C15; decision 0031, §15).
    let workspace = Workspace::with_files(&[
        ("grouping/project.bs", "project grouping;\n"),
        (
            "grouping/src/main.bs",
            "function main() ~> I32 { 1+2*( 3-4 ) }\n",
        ),
    ]);
    assert_silent_success(&workspace.backseat(&["fmt", "grouping"]));
    let formatted = "function main() ~> I32 {\n    1 + 2 * (3 - 4)\n}\n";
    assert_eq!(workspace.read("grouping/src/main.bs"), formatted);
    assert_silent_success(&workspace.backseat(&["fmt", "--check", "grouping"]));
    assert_silent_success(&workspace.backseat(&["fmt", "grouping"]));
    assert_eq!(workspace.read("grouping/src/main.bs"), formatted);
}

#[test]
fn fmt_formats_a_project_whose_transformer_never_terminates() {
    // The fixture `tests/operators/non-terminating-transformer`, whose transformer `spin` calls
    // itself without end (`E0043` when compiled), with the use in `main` unformatted. The
    // formatter parses `<*>` with the operator set of `main`, which it reads from the modules'
    // texts, and runs no transformer (C15; decision 0031, §8, §15).
    let (workspace, files) = copy_of_project("tests/operators/non-terminating-transformer", "spin");
    let main = "spin/src/main.bs";
    let formatted = workspace.read(main);
    assert!(formatted.contains("    1 <*> 2\n"), "{formatted}");
    workspace.write(main, &formatted.replace("    1 <*> 2\n", "    1<*>2\n"));
    assert_silent_success(&workspace.backseat(&["fmt", "spin"]));
    for (path, text) in &files {
        assert_eq!(&workspace.read(path), text, "{path}");
    }
    let error = assert_failure(&workspace.backseat(&["check", "--color", "never", "spin"]));
    assert!(
        error.starts_with(
            "[E0043] Error: compile-time evaluation exceeded the call depth limit of 1024"
        ),
        "{error}"
    );
}

#[test]
fn a_type_name_in_injected_code_of_another_module_gets_the_help_to_bind_it() {
    // The fixture `tests/hygiene/type-without-marker-unresolved` (decision 0035 §11, §16):
    // `E0006` (an undeclared type name) on `Point` in `derive`'s literal, with the help that
    // names the marked path and the note on where the tokens come from.
    let (workspace, _) = copy_of_project(
        "tests/hygiene/type-without-marker-unresolved",
        "type_without_marker_unresolved",
    );
    let error = assert_failure(&workspace.backseat(&[
        "check",
        "--color",
        "never",
        "type_without_marker_unresolved",
    ]));
    for text in [
        "[E0006] Error: unknown type `Point`",
        "Help: bind it where the literal is written: `#Point`",
        "these tokens come from module `derive`",
    ] {
        assert!(error.contains(text), "{text}\n{error}");
    }
}

#[test]
fn transformer_output_is_parsed_with_the_operators_of_the_insertion_site() {
    // The fixture `tests/operators/output-under-insertion-site` (decision 0034, §4, §16): the
    // syntax errors of transformer output under the operator set of the use's module, each in
    // the transformer's literal with the expansion labels. The import help of `E0024` (an
    // operator that is not active) names the operator for the insertion site, `main`.
    let (workspace, _) = copy_of_project(
        "tests/operators/output-under-insertion-site",
        "output_under_insertion_site",
    );
    let error = assert_failure(&workspace.backseat(&[
        "check",
        "--color",
        "never",
        "output_under_insertion_site",
    ]));
    for label in [
        "import it: `import digits::operator <*>;`",
        "expanded from this use of `<>`",
        "expanded from this use of `<<>>`",
        "expanded from this use of `<|>`",
        "expanded from this use of `<=>`",
    ] {
        assert!(error.contains(label), "{label}\n{error}");
    }
    insta::assert_snapshot!(error);
}

#[test]
fn an_invalid_transformer_output_is_traced_to_the_use_and_the_declaration() {
    // The fixture `tests/operators/invalid-output` (C16; decision 0031, §15; decision 0034, §9,
    // §11): `E0021` (an unexpected token) and `E0012` (mismatched types) have their primary
    // labels in the transformers' literals in `digits.bs`, "operator declared here" at the
    // declaration and "expanded from this use of `<+>`" (or `<->`) at the use in `main.bs`.
    let (workspace, _) = copy_of_project("tests/operators/invalid-output", "invalid_output");
    let error =
        assert_failure(&workspace.backseat(&["check", "--color", "never", "invalid_output"]));
    for label in [
        "operator declared here",
        "expanded from this use of `<+>`",
        "expanded from this use of `<->`",
    ] {
        assert!(error.contains(label), "{label}\n{error}");
    }
    insta::assert_snapshot!(error);
}
