//! The stage-1 parses of a project on the main loop (decision 0033-core-library-and-prelude,
//! §11, "The language server", amending decision 0028-ide-semantic-services, §3): the
//! structural parse of every module of a project, read from the open documents first and then
//! from disk (decision 0028, §2), and the operator set of each module, which the builder of
//! `backseat-library` makes from them without executing code. The syntax services parse and
//! format each open module with its set.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use backseat_base::{FileId, ModulePath};
use backseat_library::{Mode, ModuleSource};
use backseat_project::{Overlay, ProjectDirectory};
use backseat_syntax::{OperatorEnvironment, Parse};

/// A module of a project: its path, its file and the stage-1 parse of its text.
#[derive(Debug)]
struct Module {
    /// The module's path.
    path: ModulePath,
    /// The absolute path of the module's file.
    file: PathBuf,
    /// The text: the open document's, or the file's on disk.
    text: String,
    /// The structural parse of the text.
    structure: Parse,
}

/// The stage-1 parses of the modules of one project and their operator sets.
#[derive(Debug, Default)]
pub(crate) struct ProjectSyntax {
    /// The modules, in module-path order.
    modules: Vec<Module>,
    /// The operator set of each module, by the absolute path of its file.
    environments: HashMap<PathBuf, OperatorEnvironment>,
}

impl ProjectSyntax {
    /// Finds the modules of the project in `directory` (decision 0025, §2) and parses each by
    /// its structure: an open document's text from `open`, by the absolute path of its file,
    /// the file on disk otherwise. A project that cannot be walked has no modules, and a file
    /// that cannot be read is left out.
    pub(crate) fn load(directory: &Path, open: &[(PathBuf, String)]) -> Self {
        let mut overlay = Overlay::new();
        for (path, text) in open {
            overlay.insert(path.clone(), text.clone());
        }
        let project = ProjectDirectory::located(directory);
        let Ok(discovery) = backseat_project::discover_with(&project, &overlay) else {
            return Self::default();
        };
        let mut syntax = Self::default();
        for module in discovery.modules() {
            let file = project.locate(module.file());
            let text = match overlay.get(&file) {
                Some(text) => text.to_owned(),
                None => match std::fs::read_to_string(&file) {
                    Ok(text) => text,
                    Err(_) => continue,
                },
            };
            let Some(id) = file_id(syntax.modules.len()) else {
                break;
            };
            let Ok(structure) = backseat_syntax::parse_structure(id, &text) else {
                continue;
            };
            syntax.modules.push(Module {
                path: module.path().clone(),
                file,
                text,
                structure,
            });
        }
        syntax.build();
        syntax
    }

    /// Replaces the text of the module whose file is at `file` by `text` and builds the
    /// operator sets again. Returns `false`, changing nothing, if no module has that file.
    pub(crate) fn update(&mut self, file: &Path, text: &str) -> bool {
        let Some((index, module)) = self
            .modules
            .iter_mut()
            .enumerate()
            .find(|(_, module)| module.file == file)
        else {
            return false;
        };
        if module.text != text {
            let Some(structure) =
                file_id(index).and_then(|id| backseat_syntax::parse_structure(id, text).ok())
            else {
                return false;
            };
            text.clone_into(&mut module.text);
            module.structure = structure;
            self.build();
        }
        true
    }

    /// The operator set of the module whose file is at `file`, or `None` if it is no module of
    /// the project.
    pub(crate) fn environment(&self, file: &Path) -> Option<&OperatorEnvironment> {
        self.environments.get(file)
    }

    /// Builds the operator set of every module.
    fn build(&mut self) {
        let sources = self
            .modules
            .iter()
            .enumerate()
            .filter_map(|(index, module)| {
                Some(ModuleSource::new(
                    module.path.clone(),
                    file_id(index)?,
                    &module.text,
                    module.structure.source_file(),
                ))
            })
            .collect();
        let core = file_id(self.modules.len()).unwrap_or(FileId::FIRST);
        self.environments = match backseat_library::build_with_core(sources, Mode::Project, core) {
            Ok(sets) => self
                .modules
                .iter()
                .map(|module| module.file.clone())
                .zip(sets.into_parts().0)
                .collect(),
            Err(_) => HashMap::new(),
        };
    }
}

/// The file ID of the module at `index`: the modules' parses are labeled with the IDs of a
/// source map that holds their files in order, with `core` after them.
fn file_id(index: usize) -> Option<FileId> {
    let mut id = FileId::FIRST;
    for _ in 0..index {
        id = id.next()?;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_ids_count_from_the_first() {
        assert_eq!(file_id(0), Some(FileId::FIRST));
        assert_eq!(file_id(2), FileId::FIRST.next().and_then(FileId::next));
    }

    #[test]
    fn a_directory_without_a_project_has_no_modules() {
        let directory = tempfile::tempdir().unwrap();
        let mut syntax = ProjectSyntax::load(directory.path(), &[]);
        assert!(syntax.modules.is_empty());
        assert!(!syntax.update(&directory.path().join("src/a.bs"), ""));
        assert_eq!(syntax.environment(&directory.path().join("src/a.bs")), None);
    }
}
