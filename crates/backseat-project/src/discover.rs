//! Finding the files of a project (decision 0025-modules-imports-and-the-scheduler, §3, §4):
//! `project.bs` and the modules below `src/`, without reading them.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use backseat_base::ModulePath;
use backseat_diagnostics::Diagnostic;

use crate::error::LoadError;
use crate::input::{ProjectDirectory, has_source_extension};
use crate::names::{self, Entry};
use crate::overlay::Overlay;

/// The files of a project found by [`discover`]: `project.bs`, the modules below `src/` in
/// module-path order, and the `E0064` diagnostics of the files and directories whose names are
/// not valid module names.
#[derive(Clone, Debug)]
pub struct Discovery {
    /// The project directory.
    directory: ProjectDirectory,
    /// The modules, in module-path order.
    modules: Vec<DiscoveredModule>,
    /// The `E0064` diagnostics, in the order of the walk.
    diagnostics: Vec<Diagnostic>,
}

/// A module found by [`discover`]: its path and the path of its file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DiscoveredModule {
    /// The module path.
    path: ModulePath,
    /// The path of the file, as reached from the argument.
    file: PathBuf,
}

impl DiscoveredModule {
    /// The module path, e.g. `geometry::shapes`.
    #[must_use]
    pub const fn path(&self) -> &ModulePath {
        &self.path
    }

    /// The path of the module's file as reached from the argument, e.g.
    /// `demo/src/geometry/shapes.bs`.
    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }
}

impl Discovery {
    /// The project directory.
    #[must_use]
    pub const fn directory(&self) -> &ProjectDirectory {
        &self.directory
    }

    /// The path of `project.bs`, as reached from the argument.
    #[must_use]
    pub fn project_file(&self) -> PathBuf {
        self.directory.project_file()
    }

    /// The modules, in module-path order.
    #[must_use]
    pub fn modules(&self) -> &[DiscoveredModule] {
        &self.modules
    }

    /// The `E0064` diagnostics (without location), in the order of the walk.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}

/// Finds the files of the project in `directory` (decision 0025 §3, §4).
///
/// The modules are the files with the exact extension `.bs` below `src/`, walked recursively in
/// sorted order (by the bytes of the names). An entry whose name starts with `.` is skipped with
/// everything below it, and so is every symbolic link, without a diagnostic. A missing `src/`,
/// or a `src` that is not a directory, gives no modules; `src` itself may be a symbolic link to
/// a directory. A module's path is its file's path relative to `src/` without the extension.
///
/// Each directory name on the way to a module and each file stem must be a valid module name;
/// otherwise the entry is reported once with `E0064` and left out with everything below it. A
/// directory that contains no `.bs` file, directly or further down, is not part of the tree, and
/// its name is not checked. The walk keeps its own stack, so a deep tree does not exhaust the
/// call stack.
///
/// # Errors
///
/// - [`LoadError::NoProjectFile`] (`E0062`) if the directory has no `project.bs`.
/// - [`LoadError::ReadDirectory`] (`E0027`) if a directory below `src/` cannot be read.
pub fn discover(directory: &ProjectDirectory) -> Result<Discovery, LoadError> {
    discover_with(directory, &Overlay::new())
}

/// Finds the files of the project in `directory` as [`discover`] does, with the files of
/// `overlay` that do not exist on disk as if they were there.
///
/// A path of the overlay below `src/` (decision 0028-ide-semantic-services, §2) is a module if
/// its names are valid, and is reported with `E0064` otherwise, in the order of the walk; a
/// directory that only the overlay has is walked like one on disk. A `project.bs` that only the
/// overlay has counts as existing.
///
/// # Errors
///
/// The errors of [`discover`].
pub fn discover_with(
    directory: &ProjectDirectory,
    overlay: &Overlay,
) -> Result<Discovery, LoadError> {
    let project_file = directory.locate(&directory.project_file());
    if !project_file.exists() && overlay.get(&project_file).is_none() {
        return Err(LoadError::NoProjectFile {
            directory: directory
                .location()
                .map_or_else(|| directory.path().to_owned(), Path::to_owned),
            implicit: directory.is_implicit(),
        });
    }
    let source_directory = directory.source_directory();
    let located_sources = directory.locate(&source_directory);
    let mut walk = Walk::default();
    let missing: Vec<&Path> = overlay.missing_below(&located_sources).collect();
    if located_sources.is_dir() || !missing.is_empty() {
        let unsaved = Unsaved {
            root: &located_sources,
            paths: &missing,
        };
        walk.run(&source_directory, &located_sources, &unsaved)?;
    }
    walk.modules
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(Discovery {
        directory: directory.clone(),
        modules: walk.modules,
        diagnostics: walk.diagnostics,
    })
}

/// The [`Discovery`] of an in-memory project in `directory` whose module files have the names
/// `files` below `src/` (each a sequence of directory names and a file name with `.bs`), as
/// [`discover`] would find them on disk: the same diagnostics in the same order and the same
/// modules, with paths below `directory`.
pub(crate) fn discover_names(
    directory: &ProjectDirectory,
    files: impl IntoIterator<Item = Vec<OsString>>,
) -> Discovery {
    let mut files: Vec<Vec<OsString>> = files.into_iter().collect();
    // The order of a depth-first walk in sorted order: name by name.
    files.sort();
    let source_directory = directory.source_directory();
    let mut walk = Walk::default();
    for names in files {
        let path = names
            .iter()
            .fold(source_directory.clone(), |path, name| path.join(name));
        walk.add_file(&names, path);
    }
    walk.modules
        .sort_by(|left, right| left.path.cmp(&right.path));
    Discovery {
        directory: directory.clone(),
        modules: walk.modules,
        diagnostics: walk.diagnostics,
    }
}

/// The state of the walk of `src/`.
#[derive(Default)]
struct Walk {
    /// The modules found so far.
    modules: Vec<DiscoveredModule>,
    /// The `E0064` diagnostics so far.
    diagnostics: Vec<Diagnostic>,
    /// The directories (as name sequences below `src/`) whose names were found valid.
    valid: HashSet<Vec<OsString>>,
    /// The directories whose names were found invalid and reported.
    invalid: HashSet<Vec<OsString>>,
}

/// What an entry of a directory is, for the walk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EntryKind {
    /// A file on disk, or a file of the overlay that does not exist on disk.
    File,
    /// A directory on disk.
    Directory,
    /// A directory that does not exist on disk but holds files of the overlay.
    Unsaved,
    /// A symbolic link or anything else, which the walk skips.
    Other,
}

/// The files of the overlay below `src/` that do not exist on disk.
struct Unsaved<'a> {
    /// Where `src/` is on disk.
    root: &'a Path,
    /// The files, below `root`.
    paths: &'a [&'a Path],
}

impl Unsaved<'_> {
    /// The entries that the files add to the directory `names` below `src/`: each file directly
    /// in it, and each directory on the way to a file further down, by name.
    fn entries(&self, names: &[OsString]) -> BTreeMap<OsString, EntryKind> {
        let directory = names
            .iter()
            .fold(self.root.to_owned(), |path, name| path.join(name));
        let mut entries = BTreeMap::new();
        for path in self.paths {
            let Ok(rest) = path.strip_prefix(&directory) else {
                continue;
            };
            let mut components = rest.components();
            let Some(first) = components.next() else {
                continue;
            };
            let kind = if components.next().is_some() {
                EntryKind::Unsaved
            } else {
                EntryKind::File
            };
            entries.insert(first.as_os_str().to_owned(), kind);
        }
        entries
    }
}

/// A directory being walked: its names below `src/` and its remaining entries.
struct Frame {
    /// The names of the directory below `src/`; empty for `src/` itself.
    names: Vec<OsString>,
    /// The entries not yet visited, in sorted order.
    entries: std::vec::IntoIter<(OsString, EntryKind)>,
}

impl Walk {
    /// Walks `source_directory` (as the display names show it; on disk at `located`)
    /// depth-first in sorted order with an explicit stack, with the files of `unsaved`.
    fn run(
        &mut self,
        source_directory: &Path,
        located: &Path,
        unsaved: &Unsaved<'_>,
    ) -> Result<(), LoadError> {
        let mut stack = vec![Frame {
            names: Vec::new(),
            entries: entries(located, source_directory, true, unsaved, &[])?.into_iter(),
        }];
        while let Some(frame) = stack.last_mut() {
            let Some((name, kind)) = frame.entries.next() else {
                stack.pop();
                continue;
            };
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let mut names = frame.names.clone();
            names.push(name);
            let path = names
                .iter()
                .fold(source_directory.to_owned(), |path, name| path.join(name));
            match kind {
                EntryKind::Directory | EntryKind::Unsaved => {
                    let on_disk = names
                        .iter()
                        .fold(located.to_owned(), |path, name| path.join(name));
                    let entries = entries(
                        &on_disk,
                        &path,
                        kind == EntryKind::Directory,
                        unsaved,
                        &names,
                    )?
                    .into_iter();
                    stack.push(Frame { names, entries });
                }
                EntryKind::File if has_source_extension(&path) => self.add_file(&names, path),
                EntryKind::File | EntryKind::Other => {}
            }
        }
        Ok(())
    }

    /// Adds the `.bs` file `path`, whose names below `src/` are `names`, as a module if every
    /// name on the way is a valid module name; otherwise reports the first invalid directory
    /// (once) or the file.
    fn add_file(&mut self, names: &[OsString], path: PathBuf) {
        let Some((file_name, directories)) = names.split_last() else {
            return;
        };
        for end in 1..=directories.len() {
            let prefix = directories.get(..end).unwrap_or_default();
            if self.invalid.contains(prefix) {
                return;
            }
            if self.valid.contains(prefix) {
                continue;
            }
            let Some(name) = prefix.last() else {
                continue;
            };
            if let Some(diagnostic) = names::diagnostic(Entry::Directory, name, end == 1) {
                self.diagnostics.push(diagnostic);
                self.invalid.insert(prefix.to_vec());
                return;
            }
            self.valid.insert(prefix.to_vec());
        }
        if let Some(diagnostic) = names::diagnostic(Entry::File, file_name, directories.is_empty())
        {
            self.diagnostics.push(diagnostic);
            return;
        }
        let segments = directories
            .iter()
            .map(|name| name.to_string_lossy().into_owned())
            .chain(
                Path::new(file_name)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned()),
            );
        self.modules.push(DiscoveredModule {
            path: ModulePath::new(segments),
            file: path,
        });
    }
}

/// The entries of the directory `names` below `src/`, sorted by name: those on disk at
/// `on_disk` (shown as `shown` in errors) if `read` is set, and those that the files of
/// `unsaved` add.
fn entries(
    on_disk: &Path,
    shown: &Path,
    read: bool,
    unsaved: &Unsaved<'_>,
    names: &[OsString],
) -> Result<Vec<(OsString, EntryKind)>, LoadError> {
    let mut entries = unsaved.entries(names);
    if read && on_disk.is_dir() {
        // An entry on disk wins over the overlay's: the overlay holds only missing paths, but a
        // directory on the way to one of them exists.
        entries.extend(read_sorted(on_disk, shown)?);
    }
    Ok(entries.into_iter().collect())
}

/// The entries of the directory `path` with their kinds (not following symbolic links); errors
/// name the directory `shown`.
fn read_sorted(path: &Path, shown: &Path) -> Result<Vec<(OsString, EntryKind)>, LoadError> {
    let error = |source| LoadError::ReadDirectory {
        path: shown.to_owned(),
        source,
    };
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        let file_type = entry.file_type().map_err(error)?;
        let kind = if file_type.is_symlink() {
            EntryKind::Other
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else if file_type.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        entries.push((entry.file_name(), kind));
    }
    Ok(entries)
}
