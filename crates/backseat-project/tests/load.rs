//! Tests of finding and loading projects in temporary directories (decision
//! 0025-modules-imports-and-the-scheduler, §1–§4, §11): the walk of `src/`, module names
//! (`E0064`), `E0062`, the load errors, the source map and the in-memory constructor.
#![cfg(test)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use backseat_base::ModulePath;
use backseat_diagnostics::Diagnostic;
use backseat_project::{
    Input, LoadError, LoadedModule, LoadedProject, ProjectDirectory, discover, load, load_in_memory,
};
use tempfile::TempDir;

/// A temporary project directory.
struct Tree {
    /// The directory; removed when the tree is dropped.
    root: TempDir,
}

impl Tree {
    /// A directory with `project.bs` containing `project demo;`.
    fn new() -> Self {
        let tree = Self {
            root: TempDir::new().unwrap(),
        };
        tree.file("project.bs", "project demo;\n");
        tree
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

    /// Creates the directory `relative`.
    fn dir(&self, relative: &str) -> &Self {
        std::fs::create_dir_all(self.path(relative)).unwrap();
        self
    }

    /// The project in the directory.
    fn project(&self) -> ProjectDirectory {
        ProjectDirectory::new(self.root.path())
    }

    /// The module paths and file paths (relative to the directory) that `discover` finds.
    fn modules(&self) -> Vec<(String, String)> {
        discover(&self.project())
            .unwrap()
            .modules()
            .iter()
            .map(|module| {
                (
                    module.path().to_string(),
                    module
                        .file()
                        .strip_prefix(self.root.path())
                        .unwrap()
                        .display()
                        .to_string(),
                )
            })
            .collect()
    }

    /// The messages, notes and helps of the diagnostics that `discover` reports.
    fn diagnostics(&self) -> Vec<String> {
        render(discover(&self.project()).unwrap().diagnostics())
    }
}

/// Each diagnostic as `[code] message; note: …; help: …`, after checking that it has no
/// location.
fn render(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            assert!(diagnostic.primary_label().is_none(), "{diagnostic:?}");
            let mut text = format!(
                "[{}] {}",
                diagnostic.code().unwrap().as_str(),
                diagnostic.message()
            );
            for note in diagnostic.notes() {
                let _ = write!(text, "; note: {note}");
            }
            for help in diagnostic.help() {
                let _ = write!(text, "; help: {help}");
            }
            text
        })
        .collect()
}

/// `(module path, file)` pairs as owned strings.
fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(path, file)| ((*path).to_owned(), (*file).to_owned()))
        .collect()
}

#[test]
fn the_walk_finds_bs_files_below_src_in_module_path_order() {
    let tree = Tree::new();
    tree.file("src/main.bs", "")
        .file("src/geometry.bs", "")
        .file("src/geometry/shapes.bs", "")
        .file("src/geometry/shapes/circle.bs", "")
        .file("src/geometry_extra.bs", "")
        .file("src/empty/child.bs", "")
        // Not part of the program: outside `src/`.
        .file("build.bs", "")
        .file("tests/test.bs", "");
    assert_eq!(
        tree.modules(),
        pairs(&[
            ("empty::child", "src/empty/child.bs"),
            ("geometry", "src/geometry.bs"),
            ("geometry::shapes", "src/geometry/shapes.bs"),
            ("geometry::shapes::circle", "src/geometry/shapes/circle.bs"),
            ("geometry_extra", "src/geometry_extra.bs"),
            ("main", "src/main.bs"),
        ])
    );
    assert_eq!(tree.diagnostics(), Vec::<String>::new());
}

#[test]
fn the_walk_skips_hidden_entries_links_and_other_extensions() {
    let tree = Tree::new();
    tree.file("src/main.bs", "")
        .file("src/.hidden.bs", "")
        .file("src/.git/Objects/x.bs", "")
        .file("src/Upper.BS", "")
        .file("src/notes.bs.txt", "")
        .file("src/README.md", "")
        .file("outside/linked.bs", "")
        .dir("outside/linked_dir");
    tree.file("outside/linked_dir/inner.bs", "");
    std::os::unix::fs::symlink(tree.path("outside/linked.bs"), tree.path("src/link.bs")).unwrap();
    std::os::unix::fs::symlink(tree.path("outside/linked_dir"), tree.path("src/linked")).unwrap();
    std::os::unix::fs::symlink(tree.path("missing.bs"), tree.path("src/Dangling.bs")).unwrap();
    assert_eq!(tree.modules(), pairs(&[("main", "src/main.bs")]));
    assert_eq!(tree.diagnostics(), Vec::<String>::new());
}

#[test]
fn directories_without_bs_files_are_not_checked() {
    let tree = Tree::new();
    tree.file("src/main.bs", "")
        .file("src/My Assets/logo.png", "")
        .file("src/Docs/.Hidden/x.bs", "")
        .dir("src/Empty Dir");
    assert_eq!(tree.modules(), pairs(&[("main", "src/main.bs")]));
    assert_eq!(tree.diagnostics(), Vec::<String>::new());
}

#[test]
fn a_missing_src_or_a_src_file_gives_no_modules() {
    let tree = Tree::new();
    assert_eq!(tree.modules(), []);
    tree.file("src", "not a directory");
    assert_eq!(tree.modules(), []);
}

#[test]
fn invalid_names_are_reported_once_and_left_out_with_everything_below() {
    let tree = Tree::new();
    tree.file("src/main.bs", "")
        .file("src/my-shapes.bs", "")
        .file("src/Shapes.bs", "")
        .file("src/import.bs", "")
        .file("src/self.bs", "")
        .file("src/2d.bs", "")
        .file("src/project.bs", "")
        .file("src/My Shapes/a.bs", "")
        .file("src/My Shapes/b.bs", "")
        .file("src/My Shapes/inner/c.bs", "")
        .file("src/Geometry/area.bs", "")
        .file("src/geometry/Bad.bs", "")
        .file("src/geometry/good.bs", "");
    assert_eq!(
        tree.modules(),
        pairs(&[
            ("geometry::good", "src/geometry/good.bs"),
            ("main", "src/main.bs"),
            ("project", "src/project.bs"),
        ])
    );
    assert_eq!(
        tree.diagnostics(),
        [
            "[E0064] the file name `2d.bs` is not a valid module name; note: `2d` is not an \
             identifier",
            "[E0064] the directory name `Geometry` is not a valid module name; note: `Geometry` \
             starts with an uppercase letter; help: rename it to `geometry`",
            "[E0064] the directory name `My Shapes` is not a valid module name; note: `My Shapes` \
             is not an identifier",
            "[E0064] the file name `Shapes.bs` is not a valid module name; note: `Shapes` starts \
             with an uppercase letter; help: rename it to `shapes.bs`",
            "[E0064] the file name `Bad.bs` is not a valid module name; note: `Bad` starts with \
             an uppercase letter; help: rename it to `bad.bs`",
            "[E0064] the file name `import.bs` is not a valid module name; note: `import` is a \
             keyword",
            "[E0064] the file name `my-shapes.bs` is not a valid module name; note: `my-shapes` \
             is not an identifier; help: rename it to `my_shapes.bs`",
            "[E0064] the file name `self.bs` is not a valid module name; note: `self` is \
             reserved for relative paths",
        ]
    );
}

#[test]
fn a_module_or_directory_named_init_is_a_keyword() {
    // `init` is a keyword since Milestone 3c.2 (decision 0026, §1).
    let tree = Tree::new();
    tree.file("src/main.bs", "")
        .file("src/init.bs", "")
        .file("src/init/hooks.bs", "")
        .file("src/inits.bs", "");
    assert_eq!(
        tree.modules(),
        pairs(&[("inits", "src/inits.bs"), ("main", "src/main.bs")])
    );
    assert_eq!(
        tree.diagnostics(),
        [
            "[E0064] the directory name `init` is not a valid module name; note: `init` is a \
             keyword",
            "[E0064] the file name `init.bs` is not a valid module name; note: `init` is a \
             keyword",
        ]
    );
}

#[test]
fn a_file_name_that_is_not_utf8_is_reported() {
    use std::os::unix::ffi::OsStrExt as _;
    let tree = Tree::new();
    tree.file("src/main.bs", "");
    let name = std::ffi::OsStr::from_bytes(b"bad\xFF.bs");
    if std::fs::write(tree.path("src").join(name), "").is_err() {
        // A file system that only accepts UTF-8 names cannot hold the file.
        return;
    }
    assert_eq!(
        tree.diagnostics(),
        [
            "[E0064] the file name `bad\u{FFFD}.bs` is not a valid module name; note: the name is \
          not valid UTF-8"
        ]
    );
}

#[test]
fn a_deep_tree_does_not_exhaust_the_stack() {
    let tree = Tree::new();
    let mut relative = String::from("src");
    for _ in 0..200 {
        relative.push_str("/d");
    }
    tree.file(&format!("{relative}/leaf.bs"), "");
    let modules = tree.modules();
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0].0.matches("::").count(), 200);
}

#[test]
fn a_directory_without_project_bs_is_e0062() {
    let root = TempDir::new().unwrap();
    for directory in [
        ProjectDirectory::new(root.path()),
        ProjectDirectory::new(root.path().join("project.bs")),
    ] {
        let error = load(&directory).unwrap_err();
        assert!(
            matches!(
                &error,
                LoadError::NoProjectFile {
                    implicit: false,
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(error.code().as_str(), "E0062");
        assert_eq!(
            error.to_string(),
            format!("no `project.bs` found in `{}`", root.path().display())
        );
        assert_eq!(
            error.note(),
            Some("a project is a directory with `project.bs` and its modules in `src/`")
        );
        assert_eq!(error.help(), None);
    }
}

#[test]
fn the_current_directory_without_project_bs_is_e0062_with_a_help() {
    // The working directory of the test is the crate's directory, which has no `project.bs`.
    let Input::Project(directory) = Input::select(None).unwrap() else {
        panic!("not a project");
    };
    let error = load(&directory).unwrap_err();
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
fn unreadable_or_invalid_files_fail_the_load() {
    // `project.bs` that is a directory cannot be read.
    let tree = Tree {
        root: TempDir::new().unwrap(),
    };
    tree.dir("project.bs");
    let error = load(&tree.project()).unwrap_err();
    assert!(
        matches!(&error, LoadError::ReadInput { path, .. } if *path == tree.path("project.bs")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0027");

    // A module that is not valid UTF-8 is named; nothing is loaded.
    let tree = Tree::new();
    tree.file("src/main.bs", "");
    std::fs::write(tree.path("src/latin1.bs"), b"// \xE4\n").unwrap();
    let error = load(&tree.project()).unwrap_err();
    assert!(
        matches!(&error, LoadError::InvalidUtf8 { path, .. } if *path == tree.path("src/latin1.bs")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0028");
    assert!(
        error.to_string().starts_with(&format!(
            "the source file {} is not valid UTF-8",
            tree.path("src/latin1.bs").display()
        )),
        "{error}"
    );
}

#[test]
fn unreadable_modules_and_directories_fail_the_load() {
    use std::os::unix::fs::PermissionsExt as _;
    let tree = Tree::new();
    tree.file("src/main.bs", "").file("src/locked.bs", "");
    let locked = tree.path("src/locked.bs");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&locked).is_ok() {
        // The tests run with privileges that ignore permissions.
        return;
    }
    let error = load(&tree.project()).unwrap_err();
    assert!(
        matches!(&error, LoadError::ReadInput { path, .. } if *path == locked),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0027");

    std::fs::remove_file(&locked).unwrap();
    tree.file("src/closed/inner.bs", "");
    let closed = tree.path("src/closed");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let error = load(&tree.project()).unwrap_err();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(&error, LoadError::ReadDirectory { path, .. } if *path == closed),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0027");
    assert!(
        error
            .to_string()
            .starts_with(&format!("cannot read the directory {}: ", closed.display())),
        "{error}"
    );
}

/// The names of the program's files in the source map of `loaded`, in order. The embedded
/// `core` library is the last file, after the program's (decision 0033-core-library-and-prelude,
/// §13), and is left out.
fn source_names(loaded: &LoadedProject) -> Vec<String> {
    let mut names: Vec<String> = loaded
        .files()
        .sources()
        .iter()
        .map(|(_, file)| file.name().to_owned())
        .collect();
    assert_eq!(names.pop().as_deref(), Some("<core>/core.bs"));
    names
}

#[test]
fn the_source_map_holds_project_bs_first_then_the_modules_in_module_path_order() {
    let tree = Tree::new();
    tree.file("src/main.bs", "function main() ~> I32 { 0 }\n")
        .file("src/b.bs", "")
        .file("src/a/x.bs", "")
        .file("src/a.bs", "");
    let loaded = load(&tree.project()).unwrap();
    let root = tree.root.path().display();
    assert_eq!(
        source_names(&loaded),
        [
            format!("{root}/project.bs"),
            format!("{root}/src/a.bs"),
            format!("{root}/src/a/x.bs"),
            format!("{root}/src/b.bs"),
            format!("{root}/src/main.bs"),
        ]
    );
    let files = loaded.files();
    assert_eq!(files.name(), Some("demo"));
    assert_eq!(files.project_path(), tree.path("project.bs"));
    let headings: Vec<String> = files
        .modules()
        .iter()
        .map(LoadedModule::relative_file)
        .collect();
    assert_eq!(
        headings,
        ["src/a.bs", "src/a/x.bs", "src/b.bs", "src/main.bs"]
    );
    for module in files.modules() {
        assert_eq!(
            files.sources().get(module.file()).unwrap().name(),
            module.file_path().display().to_string()
        );
    }
    let paths: Vec<String> = loaded
        .input()
        .modules()
        .iter()
        .map(|module| module.path().to_string())
        .collect();
    assert_eq!(paths, ["a", "a::x", "b", "main"]);
    // The database mounts `core` with the file that the loader added.
    let core = loaded.files().sources().iter().last().map(|(file, _)| file);
    let database = backseat_sema::Database::from_project(loaded.input().clone());
    assert_eq!(database.project().core_file(), core);
    assert_eq!(loaded.input().name(), Some("demo"));
    let declaration = loaded.input().declaration().unwrap();
    assert_eq!(declaration.file(), files.project_file());
    assert_eq!(u32::from(declaration.range().start()), 0);
    assert_eq!(u32::from(declaration.range().end()), 13);
}

#[test]
fn display_names_follow_the_path_as_reached_from_the_argument() {
    let tree = Tree::new();
    tree.file("src/main.bs", "");
    // `demo/project.bs` names the same directory as `demo`.
    let loaded = load(&ProjectDirectory::new(tree.path("project.bs"))).unwrap();
    let root = tree.root.path().display();
    assert_eq!(
        source_names(&loaded),
        [format!("{root}/project.bs"), format!("{root}/src/main.bs")]
    );
    // In memory, the names are those of a project in the directory given.
    for (directory, expected) in [
        ("", ["project.bs", "src/main.bs"]),
        (".", ["./project.bs", "./src/main.bs"]),
        ("demo", ["demo/project.bs", "demo/src/main.bs"]),
    ] {
        let loaded = load_in_memory(
            directory,
            "project demo;",
            [(ModulePath::new(["main"]), String::new())],
        )
        .unwrap();
        assert_eq!(source_names(&loaded), expected, "{directory:?}");
    }
}

#[test]
fn a_malformed_project_file_does_not_fail_the_load() {
    let tree = Tree::new();
    tree.file("project.bs", "// no declaration\n")
        .file("src/main.bs", "");
    let loaded = load(&tree.project()).unwrap();
    assert_eq!(loaded.files().name(), None);
    assert_eq!(loaded.input().name(), None);
    let diagnostics = loaded.input().project_diagnostics();
    assert_eq!(diagnostics.len(), 1);
    let diagnostic = &diagnostics.as_slice()[0];
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0063");
    // The help suggests the directory's name if it is a valid project name; the name of a
    // temporary directory (`.tmpXXXXXX`) is not.
    assert_eq!(diagnostic.help(), ["add `project <name>;`"]);

    let suggested = load_in_memory("shapes_demo", "", []).unwrap();
    assert_eq!(
        suggested.input().project_diagnostics().as_slice()[0].help(),
        ["add `project shapes_demo;`"]
    );
}

/// The `(file name, code, message)` of the diagnostics of a database built from `loaded`,
/// preceded by the load diagnostics.
fn all_diagnostics(loaded: LoadedProject) -> Vec<(String, String, String)> {
    let (input, files) = loaded.into_parts();
    let database = backseat_sema::Database::from_project(input);
    let mut diagnostics: Vec<Diagnostic> = files.diagnostics().to_vec();
    diagnostics.extend(database.diagnostics().unwrap().iter().cloned());
    diagnostics
        .iter()
        .map(|diagnostic| {
            let file = diagnostic
                .primary_label()
                .map(|label| {
                    let name = files.sources().get(label.span().file()).unwrap().name();
                    Path::new(name)
                        .strip_prefix(files.directory().path())
                        .unwrap()
                        .display()
                        .to_string()
                })
                .unwrap_or_default();
            (
                file,
                diagnostic.code().unwrap().as_str().to_owned(),
                diagnostic.message().to_owned(),
            )
        })
        .collect()
}

#[test]
fn the_in_memory_constructor_gives_the_diagnostics_of_load() {
    let project = "project demo; extra";
    let modules = [
        (
            "main",
            "import shapes::area;\nfunction main() ~> I32 { area( }\n",
        ),
        ("shapes", "export function area() ~> I32 { missing }\n"),
        ("geometry::Bad", "function f() ~> I32 { 0 }\n"),
        ("Assets::x", "function g() ~> I32 { 0 }\n"),
    ];
    let tree = Tree::new();
    tree.file("project.bs", project);
    for (path, text) in modules {
        tree.file(&format!("src/{}.bs", path.replace("::", "/")), text);
    }
    let from_disk = load(&tree.project()).unwrap();
    let from_memory = load_in_memory(
        tree.root.path(),
        project,
        modules.map(|(path, text)| (ModulePath::new(path.split("::")), text.to_owned())),
    )
    .unwrap();
    assert_eq!(source_names(&from_disk), source_names(&from_memory));
    let expected = all_diagnostics(from_disk);
    assert_eq!(expected, all_diagnostics(from_memory));
    let codes: Vec<(&str, &str)> = expected
        .iter()
        .map(|(file, code, _)| (file.as_str(), code.as_str()))
        .collect();
    assert_eq!(
        codes,
        [
            ("", "E0064"),
            ("", "E0064"),
            ("project.bs", "E0063"),
            ("src/main.bs", "E0021"),
            ("src/shapes.bs", "E0005"),
        ]
    );
}

#[test]
fn in_memory_module_paths_are_checked_like_file_names() {
    let loaded = load_in_memory(
        "demo",
        "project demo;",
        [
            (ModulePath::new(["main"]), String::new()),
            (ModulePath::empty(), String::new()),
            (ModulePath::new(["Bad", "x"]), String::new()),
            (ModulePath::new(["Bad", "y"]), String::new()),
            // A later module with the path of an earlier one replaces it.
            (
                ModulePath::new(["main"]),
                "function main() ~> I32 { 0 }".to_owned(),
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        render(loaded.files().diagnostics()),
        [
            "[E0064] the file name `.bs` is not a valid module name; note: `` is not an identifier",
            "[E0064] the directory name `Bad` is not a valid module name; note: `Bad` starts with \
             an uppercase letter; help: rename it to `bad`",
        ]
    );
    assert_eq!(
        source_names(&loaded),
        ["demo/project.bs", "demo/src/main.bs"]
    );
    assert_eq!(
        loaded.input().modules()[0].text(),
        "function main() ~> I32 { 0 }"
    );
}
