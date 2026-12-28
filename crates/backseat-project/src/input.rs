//! Selecting the mode by the kind of the argument (decision 0025-modules-imports-and-the-scheduler,
//! §2): a `.bs` file other than `project.bs` is a single file, a directory or a file named exactly
//! `project.bs` a project, and no argument the project in the current directory.

use std::path::{Path, PathBuf};

use crate::error::LoadError;

/// The name of the project file.
pub const PROJECT_FILE_NAME: &str = "project.bs";

/// The name of the directory of the modules, next to `project.bs`.
pub const SOURCE_DIRECTORY_NAME: &str = "src";

/// The extension of Backseat source files, without the dot.
pub const SOURCE_EXTENSION: &str = "bs";

/// What a command-line argument names.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Input {
    /// A single source file, compiled on its own (single-file mode).
    SourceFile(PathBuf),
    /// A project.
    Project(ProjectDirectory),
}

impl Input {
    /// Selects the mode for `argument` (decision 0025 §2), without a search of parent
    /// directories:
    ///
    /// - no argument: the project in the current directory ([`ProjectDirectory::current`]);
    /// - an existing directory: the project in it;
    /// - a path whose file name is exactly `project.bs` (and that is not a directory): the
    ///   project in its directory;
    /// - another path with the extension `.bs` (exact and case-sensitive): a single file;
    ///   whether it exists is found out when it is read.
    ///
    /// # Errors
    ///
    /// [`LoadError::NotBackseatSource`] (`E0026`) for any other path.
    pub fn select(argument: Option<&Path>) -> Result<Self, LoadError> {
        let Some(path) = argument else {
            return Ok(Self::Project(ProjectDirectory::current()));
        };
        if path.is_dir()
            || path
                .file_name()
                .is_some_and(|name| name == PROJECT_FILE_NAME)
        {
            return Ok(Self::Project(ProjectDirectory::new(path)));
        }
        if has_source_extension(path) {
            Ok(Self::SourceFile(path.to_owned()))
        } else {
            Err(LoadError::NotBackseatSource {
                path: path.to_owned(),
            })
        }
    }
}

/// Whether `path` has the extension `.bs`, exactly and case-sensitively.
#[must_use]
pub fn has_source_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == SOURCE_EXTENSION)
}

/// The directory of a project, as reached from the argument.
///
/// Its path is the prefix of the display names of the project's files: `src/main.bs` for the
/// current directory (the empty path), `./src/main.bs` for `.`, and `demo/src/main.bs` for
/// `demo` or `demo/project.bs` (owner, #388). A directory [located](ProjectDirectory::located)
/// elsewhere names its files relative to itself, as the current directory does (`src/main.bs`,
/// `project.bs`), but reads them from where it is; the language server loads projects so
/// (decision 0028-ide-semantic-services, §2; owner, #409).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ProjectDirectory {
    /// The directory as the display names show it; empty for the current directory and for a
    /// located directory.
    path: PathBuf,
    /// Whether no argument was given.
    implicit: bool,
    /// Where the directory is, for a located directory: the paths of the files are relative to
    /// it.
    base: Option<PathBuf>,
}

impl ProjectDirectory {
    /// The project in the current directory, without an argument.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            path: PathBuf::new(),
            implicit: true,
            base: None,
        }
    }

    /// The project in the directory `location`, whose files are named relative to it
    /// (`project.bs`, `src/main.bs`) and read from it, wherever the current directory is. The
    /// language server loads projects so (owner, #409).
    #[must_use]
    pub fn located(location: impl Into<PathBuf>) -> Self {
        Self {
            path: PathBuf::new(),
            implicit: false,
            base: Some(location.into()),
        }
    }

    /// The project named by `path`: the directory itself, or the directory of `path` if its
    /// file name is `project.bs` and it is not a directory.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let path = if !path.is_dir()
            && path
                .file_name()
                .is_some_and(|name| name == PROJECT_FILE_NAME)
        {
            path.parent().map(Path::to_owned).unwrap_or_default()
        } else {
            path
        };
        Self {
            path,
            implicit: false,
            base: None,
        }
    }

    /// The project in `path` without looking at the file system, for a project in memory.
    pub(crate) const fn in_memory(path: PathBuf) -> Self {
        Self {
            path,
            implicit: false,
            base: None,
        }
    }

    /// The location of a [located](Self::located) directory, `None` for others.
    #[must_use]
    pub fn location(&self) -> Option<&Path> {
        self.base.as_deref()
    }

    /// Where the file or directory `path`, as the display names show it, is on disk: `path`
    /// itself, or below the location of a [located](Self::located) directory.
    #[must_use]
    pub fn locate(&self, path: &Path) -> PathBuf {
        self.base
            .as_ref()
            .map_or_else(|| path.to_owned(), |base| base.join(path))
    }

    /// The directory as reached from the argument; empty for the current directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the directory was not named by an argument, so the current directory is used.
    #[must_use]
    pub const fn is_implicit(&self) -> bool {
        self.implicit
    }

    /// The path of `project.bs` in the directory.
    #[must_use]
    pub fn project_file(&self) -> PathBuf {
        self.path.join(PROJECT_FILE_NAME)
    }

    /// The path of `src/` in the directory.
    #[must_use]
    pub fn source_directory(&self) -> PathBuf {
        self.path.join(SOURCE_DIRECTORY_NAME)
    }

    /// The directory as the error summary names a project without a name: its path, or `.`
    /// for the current directory; the location of a [located](Self::located) directory.
    #[must_use]
    pub fn display_name(&self) -> String {
        if let Some(base) = &self.base {
            base.display().to_string()
        } else if self.path.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            self.path.display().to_string()
        }
    }

    /// The name of the directory itself, which `E0063` suggests as the project's name: the
    /// last component of its canonical path, if it is valid UTF-8.
    #[must_use]
    pub fn directory_name(&self) -> Option<String> {
        let path = if self.path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            self.path.as_path()
        };
        let canonical = std::fs::canonicalize(self.locate(path)).ok()?;
        canonical.file_name()?.to_str().map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_argument_is_the_current_directory() {
        let Input::Project(directory) = Input::select(None).unwrap() else {
            panic!("not a project");
        };
        assert!(directory.is_implicit());
        assert_eq!(directory.path(), Path::new(""));
        assert_eq!(directory.project_file(), Path::new("project.bs"));
        assert_eq!(directory.source_directory(), Path::new("src"));
        assert_eq!(directory.display_name(), ".");
    }

    #[test]
    fn project_bs_names_its_directory() {
        for (argument, directory) in [
            ("project.bs", ""),
            ("demo/project.bs", "demo"),
            ("/missing/demo/project.bs", "/missing/demo"),
        ] {
            let Input::Project(selected) = Input::select(Some(Path::new(argument))).unwrap() else {
                panic!("not a project: {argument}");
            };
            assert_eq!(selected.path(), Path::new(directory), "{argument}");
            assert!(!selected.is_implicit());
        }
    }

    #[test]
    fn other_bs_files_are_single_files_and_other_paths_errors() {
        assert_eq!(
            Input::select(Some(Path::new("missing/answer.bs"))).unwrap(),
            Input::SourceFile(PathBuf::from("missing/answer.bs"))
        );
        for argument in ["prog.txt", "answer.BS", "missing", "answer.bs.txt"] {
            let error = Input::select(Some(Path::new(argument))).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!(
                    "expected a Backseat source file with the extension `.bs` or a project \
                     directory, found `{argument}`"
                )
            );
            assert_eq!(error.code().as_str(), "E0026");
        }
    }

    #[test]
    fn a_directory_is_a_project_whatever_its_name() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("odd.bs");
        std::fs::create_dir(&directory).unwrap();
        let named_like_the_project_file = root.path().join("project.bs");
        std::fs::create_dir(&named_like_the_project_file).unwrap();
        for path in [&directory, &named_like_the_project_file] {
            assert_eq!(
                Input::select(Some(path)).unwrap(),
                Input::Project(ProjectDirectory {
                    path: path.clone(),
                    implicit: false,
                    base: None,
                })
            );
        }
        assert_eq!(
            ProjectDirectory::new(&directory)
                .directory_name()
                .as_deref(),
            Some("odd.bs")
        );
        assert_eq!(
            ProjectDirectory::new(&directory).display_name(),
            directory.display().to_string()
        );
    }
}
