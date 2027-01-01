//! Tests of loading a project for the language server (decision 0028-ide-semantic-services, §2,
//! §4): located project directories, whose files are named relative to them; the overlay of open
//! documents in the place of the files on disk, also of files that do not exist on disk yet; and
//! the cancellation flag, checked between files.
#![cfg(test)]

use backseat_project::{
    LoadError, LoadedProject, Overlay, ProjectDirectory, discover_with, load, load_with,
};
use backseat_sema::{CancellationFlag, Database};
use tempfile::TempDir;

/// A temporary directory with `project.bs` (`project demo;`) and the module `src/main.bs`.
fn project() -> TempDir {
    let root = TempDir::new().unwrap();
    std::fs::write(root.path().join("project.bs"), "project demo;\n").unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    std::fs::write(
        root.path().join("src/main.bs"),
        "function main() ~> I32 { 0 }\n",
    )
    .unwrap();
    root
}

/// Loads the located project in `root` with `overlay` and a fresh flag.
fn load_located(root: &TempDir, overlay: &Overlay) -> Result<LoadedProject, LoadError> {
    load_with(
        &ProjectDirectory::located(root.path()),
        overlay,
        &CancellationFlag::default(),
    )
    .unwrap()
}

/// The display names of the program's files of `loaded` and their texts, in source-map order.
fn files(loaded: &LoadedProject) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = loaded
        .files()
        .sources()
        .iter()
        .map(|(_, file)| (file.name().to_owned(), file.text().to_owned()))
        .collect();
    // The embedded `core` library follows the program's files (decision
    // 0033-core-library-and-prelude, §13).
    let core = files.pop().map(|(name, _)| name);
    assert_eq!(core.as_deref(), Some("<core>/core.bs"));
    files
}

#[test]
fn a_located_directory_names_its_files_relative_to_itself() {
    let root = project();
    let loaded = load_located(&root, &Overlay::new()).unwrap();
    assert_eq!(
        files(&loaded),
        [
            ("project.bs".to_owned(), "project demo;\n".to_owned()),
            (
                "src/main.bs".to_owned(),
                "function main() ~> I32 { 0 }\n".to_owned()
            ),
        ]
    );
    assert_eq!(loaded.files().name(), Some("demo"));
    let directory = ProjectDirectory::located(root.path());
    assert_eq!(directory.location(), Some(root.path()));
    assert_eq!(directory.display_name(), root.path().display().to_string());
    assert_eq!(
        directory.locate(std::path::Path::new("src/a.bs")),
        root.path().join("src/a.bs")
    );
    // The help of a missing declaration suggests the name of the located directory.
    let named = root.path().join("shapes_demo");
    std::fs::create_dir(&named).unwrap();
    std::fs::write(named.join("project.bs"), "").unwrap();
    let loaded = load_with(
        &ProjectDirectory::located(&named),
        &Overlay::new(),
        &CancellationFlag::default(),
    )
    .unwrap()
    .unwrap();
    let helps: Vec<String> = loaded
        .files()
        .project_parse()
        .diagnostics()
        .iter()
        .flat_map(|diagnostic| diagnostic.help().to_vec())
        .collect();
    assert!(
        helps.iter().any(|help| help.contains("shapes_demo")),
        "{helps:?}"
    );
}

#[test]
fn load_errors_name_files_relative_to_a_located_directory() {
    let root = project();
    std::fs::write(root.path().join("src/bad.bs"), [0xFF, 0xFE]).unwrap();
    let error = load_located(&root, &Overlay::new()).unwrap_err();
    assert_eq!(error.code().as_str(), "E0028");
    assert!(
        error
            .to_string()
            .starts_with("the source file src/bad.bs is not valid UTF-8"),
        "{error}"
    );
    // Without `project.bs`, `E0062` names the location.
    let empty = TempDir::new().unwrap();
    let error = load_located(&empty, &Overlay::new()).unwrap_err();
    assert_eq!(error.code().as_str(), "E0062");
    assert_eq!(
        error.to_string(),
        format!("no `project.bs` found in `{}`", empty.path().display())
    );
}

#[test]
fn the_overlay_takes_the_place_of_files_on_disk() {
    let root = project();
    let overlay: Overlay = [
        (
            root.path().join("src/main.bs"),
            "function main() ~> I32 { 1 }\n",
        ),
        (root.path().join("project.bs"), "project changed;\n"),
    ]
    .into_iter()
    .collect();
    let loaded = load_located(&root, &overlay).unwrap();
    assert_eq!(
        files(&loaded),
        [
            ("project.bs".to_owned(), "project changed;\n".to_owned()),
            (
                "src/main.bs".to_owned(),
                "function main() ~> I32 { 1 }\n".to_owned()
            ),
        ]
    );
    assert_eq!(loaded.files().name(), Some("changed"));
    // The overlay of an unreadable file replaces it, so the load does not fail.
    std::fs::write(root.path().join("src/main.bs"), [0xFF]).unwrap();
    assert!(load_located(&root, &overlay).is_ok());
    // The command line's loader reads from disk.
    assert_eq!(
        load(&ProjectDirectory::located(root.path()))
            .unwrap_err()
            .code()
            .as_str(),
        "E0028"
    );
}

#[test]
fn an_unsaved_file_below_src_is_a_module_if_its_name_is_valid() {
    let root = project();
    let mut overlay = Overlay::new();
    assert!(overlay.is_empty());
    overlay.insert(
        root.path().join("src/shapes.bs"),
        "export function area() ~> I32 { 6 }\n",
    );
    // In directories that do not exist on disk either.
    overlay.insert(
        root.path().join("src/geometry/lines.bs"),
        "function length() ~> I32 { 2 }\n",
    );
    overlay.insert(root.path().join("src/My-Shapes.bs"), "");
    overlay.insert(root.path().join("src/.hidden/a.bs"), "");
    overlay.insert(root.path().join("src/notes.txt"), "");
    // Outside `src/`, a file is no module.
    overlay.insert(root.path().join("tests/a.bs"), "");
    assert!(!overlay.is_empty());
    let loaded = load_located(&root, &overlay).unwrap();
    let modules: Vec<(String, String)> = loaded
        .files()
        .modules()
        .iter()
        .map(|module| {
            (
                module.path().to_string(),
                module.file_path().display().to_string(),
            )
        })
        .collect();
    assert_eq!(
        modules,
        [
            (
                "geometry::lines".to_owned(),
                "src/geometry/lines.bs".to_owned()
            ),
            ("main".to_owned(), "src/main.bs".to_owned()),
            ("shapes".to_owned(), "src/shapes.bs".to_owned()),
        ]
    );
    let messages: Vec<&str> = loaded
        .files()
        .diagnostics()
        .iter()
        .map(backseat_diagnostics::Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        ["the file name `My-Shapes.bs` is not a valid module name"]
    );
    let database = Database::from_project(loaded.into_parts().0);
    assert!(!database.has_errors().unwrap());
}

#[test]
fn unsaved_files_are_walked_in_order_with_the_files_on_disk() {
    let root = project();
    std::fs::create_dir(root.path().join("src/b")).unwrap();
    std::fs::write(root.path().join("src/b/x.bs"), "").unwrap();
    let overlay: Overlay = [
        (root.path().join("src/a.bs"), ""),
        (root.path().join("src/b/w.bs"), ""),
        (root.path().join("src/c/Bad/y.bs"), ""),
        (root.path().join("src/b/Bad.bs"), ""),
    ]
    .into_iter()
    .collect();
    let discovery = discover_with(&ProjectDirectory::located(root.path()), &overlay).unwrap();
    let modules: Vec<String> = discovery
        .modules()
        .iter()
        .map(|module| module.path().to_string())
        .collect();
    assert_eq!(modules, ["a", "b::w", "b::x", "main"]);
    let messages: Vec<&str> = discovery
        .diagnostics()
        .iter()
        .map(backseat_diagnostics::Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "the file name `Bad.bs` is not a valid module name",
            "the directory name `Bad` is not a valid module name",
        ]
    );
}

#[test]
fn an_unsaved_project_file_and_sources_make_a_project() {
    let root = TempDir::new().unwrap();
    let overlay: Overlay = [
        (root.path().join("project.bs"), "project fresh;\n"),
        (
            root.path().join("src/main.bs"),
            "function main() ~> I32 { 0 }\n",
        ),
    ]
    .into_iter()
    .collect();
    let loaded = load_located(&root, &overlay).unwrap();
    assert_eq!(loaded.files().name(), Some("fresh"));
    assert_eq!(loaded.files().modules().len(), 1);
}

#[test]
fn a_set_flag_cancels_the_load_before_the_first_file() {
    let root = project();
    let flag = CancellationFlag::default();
    flag.cancel();
    assert!(
        load_with(
            &ProjectDirectory::located(root.path()),
            &Overlay::new(),
            &flag
        )
        .is_err()
    );
    // A load that fails before reading a file reports its error, not the cancellation.
    let empty = TempDir::new().unwrap();
    let result = load_with(
        &ProjectDirectory::located(empty.path()),
        &Overlay::new(),
        &flag,
    )
    .unwrap();
    assert_eq!(result.unwrap_err().code().as_str(), "E0062");
}
