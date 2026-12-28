//! The project of a document (decision 0028-ide-semantic-services, §1) and what the server
//! reports about it (§12).

use std::path::{Path, PathBuf};

use backseat_base::SourceMap;
use backseat_project::{PROJECT_FILE_NAME, SOURCE_DIRECTORY_NAME};

use crate::document::DocumentId;

/// The name of the directory below a project directory into which the command line builds.
const BUILD_DIRECTORY_NAME: &str = "build";

/// What a document belongs to, by the path of its file (decision 0028 §1).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Membership {
    /// The project in `directory`: the nearest ancestor directory that holds `project.bs` and
    /// whose `src/` contains the file; for a file named `project.bs`, its own directory.
    Project {
        /// The project directory.
        directory: PathBuf,
    },
    /// A file below a directory with `project.bs`, but in no project by the rule above
    /// (`P/README.bs`, `P/tests/a.bs`): syntax diagnostics only.
    SyntaxOnly,
    /// A file outside every project directory, or a document without a path (`untitled:`):
    /// analyzed on its own, like `backseat check <file>`.
    SingleFile,
}

impl Membership {
    /// The membership of the file at `path` (`None` for a document without a path), looking for
    /// project files on disk up to the root of the file system.
    #[must_use]
    pub fn of(path: Option<&Path>) -> Self {
        Self::of_with(path, Path::is_file)
    }

    /// The membership of the file at `path`, where `is_file` says whether a path is an existing
    /// file.
    pub(crate) fn of_with(path: Option<&Path>, is_file: impl Fn(&Path) -> bool) -> Self {
        let Some(path) = path else {
            return Self::SingleFile;
        };
        if path
            .file_name()
            .is_some_and(|name| name == PROJECT_FILE_NAME)
            && let Some(directory) = path.parent()
        {
            return Self::Project {
                directory: directory.to_owned(),
            };
        }
        let mut in_project_directory = false;
        for ancestor in path.ancestors().skip(1) {
            if is_file(&ancestor.join(PROJECT_FILE_NAME)) {
                if path.starts_with(ancestor.join(SOURCE_DIRECTORY_NAME)) {
                    return Self::Project {
                        directory: ancestor.to_owned(),
                    };
                }
                in_project_directory = true;
            }
        }
        if in_project_directory {
            Self::SyntaxOnly
        } else {
            Self::SingleFile
        }
    }
}

/// A project that the workspace analyzes: a project directory or a single document.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ProjectId {
    /// The project in this directory.
    Directory(PathBuf),
    /// The document, analyzed on its own (single-file mode).
    SingleFile(DocumentId),
}

/// What the language server reports about the project of a document (decision 0028 §12,
/// `backseat/project`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ProjectInfo {
    /// The project directory.
    directory: PathBuf,
    /// The project's name, if `project.bs` has a valid `project` declaration.
    name: Option<String>,
}

impl ProjectInfo {
    /// The project of the file at `path`, whose `project.bs` has the text `project_text`, or
    /// `None` for a file in no project (decision 0028 §1).
    pub(crate) fn of(path: &Path, project_text: impl Fn(&Path) -> Option<String>) -> Option<Self> {
        let Membership::Project { directory } = Membership::of(Some(path)) else {
            return None;
        };
        let name = project_text(&directory.join(PROJECT_FILE_NAME)).and_then(|text| {
            let mut sources = SourceMap::new();
            let file = sources.add(PROJECT_FILE_NAME, text.as_str()).ok()?;
            let parse = backseat_syntax::parse_project_file(file, &text, None).ok()?;
            parse.name().map(|name| name.text().to_owned())
        });
        Some(Self { directory, name })
    }

    /// The project directory.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The project's name, or `None` without a valid `project` declaration.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The executable that `backseat build` writes for the project, `build/<name>` in the
    /// project directory; `None` without a name.
    #[must_use]
    pub fn executable(&self) -> Option<PathBuf> {
        self.name
            .as_ref()
            .map(|name| self.directory.join(BUILD_DIRECTORY_NAME).join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The membership of `path` where exactly the files `files` exist.
    fn membership(path: &str, files: &[&str]) -> Membership {
        Membership::of_with(Some(Path::new(path)), |candidate| {
            files.iter().any(|file| Path::new(file) == candidate)
        })
    }

    /// The membership of a project in `directory`.
    fn project(directory: &str) -> Membership {
        Membership::Project {
            directory: PathBuf::from(directory),
        }
    }

    #[test]
    fn a_file_below_src_belongs_to_the_project() {
        let files = ["/u/demo/project.bs"];
        assert_eq!(
            membership("/u/demo/src/main.bs", &files),
            project("/u/demo")
        );
        assert_eq!(
            membership("/u/demo/src/a/b/c.bs", &files),
            project("/u/demo")
        );
        // Also a file that the walk does not make a module.
        assert_eq!(
            membership("/u/demo/src/My-Shapes.bs", &files),
            project("/u/demo")
        );
        assert_eq!(
            membership("/u/demo/src/.hidden/a.bs", &files),
            project("/u/demo")
        );
    }

    #[test]
    fn a_file_inside_a_project_directory_but_outside_src_gets_syntax_only() {
        let files = ["/u/demo/project.bs"];
        for path in [
            "/u/demo/README.bs",
            "/u/demo/tests/a.bs",
            "/u/demo/srcx/a.bs",
        ] {
            assert_eq!(membership(path, &files), Membership::SyntaxOnly, "{path}");
        }
    }

    #[test]
    fn a_file_outside_every_project_directory_is_a_single_file() {
        assert_eq!(
            membership("/u/notes/scratch.bs", &["/u/demo/project.bs"]),
            Membership::SingleFile
        );
        assert_eq!(Membership::of(None), Membership::SingleFile);
    }

    #[test]
    fn the_nearest_project_whose_src_contains_the_file_wins() {
        let files = ["/root/project.bs", "/root/src/vendor/project.bs"];
        assert_eq!(
            membership("/root/src/vendor/src/a.bs", &files),
            project("/root/src/vendor")
        );
        // `vendor/tests/` is not in `vendor`'s `src/`, so the search goes on to `root`.
        assert_eq!(
            membership("/root/src/vendor/tests/a.bs", &files),
            project("/root")
        );
        assert_eq!(membership("/root/src/main.bs", &files), project("/root"));
    }

    #[test]
    fn a_project_file_belongs_to_its_own_directory() {
        let files = ["/root/project.bs", "/root/src/vendor/project.bs"];
        assert_eq!(membership("/root/project.bs", &files), project("/root"));
        assert_eq!(
            membership("/root/src/vendor/project.bs", &files),
            project("/root/src/vendor")
        );
        // Also before it exists on disk.
        assert_eq!(membership("/new/project.bs", &[]), project("/new"));
    }

    #[test]
    fn project_info_reads_the_name_from_the_project_file() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("demo");
        std::fs::create_dir_all(directory.join("src")).unwrap();
        std::fs::write(directory.join("project.bs"), "project demo;\n").unwrap();
        let module = directory.join("src/main.bs");
        let info = ProjectInfo::of(&module, |path| std::fs::read_to_string(path).ok()).unwrap();
        assert_eq!(info.directory(), directory);
        assert_eq!(info.name(), Some("demo"));
        assert_eq!(info.executable(), Some(directory.join("build/demo")));
        // Without a valid declaration, there is no name and no executable.
        let info = ProjectInfo::of(&module, |_| Some("project ;".to_owned())).unwrap();
        assert_eq!(info.name(), None);
        assert_eq!(info.executable(), None);
        let info = ProjectInfo::of(&module, |_| None).unwrap();
        assert_eq!(info.name(), None);
        // A file in no project has none.
        assert_eq!(ProjectInfo::of(&root.path().join("a.bs"), |_| None), None);
    }
}
