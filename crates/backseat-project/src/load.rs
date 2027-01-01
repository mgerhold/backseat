//! Loading a project (decision 0025-modules-imports-and-the-scheduler, §11, as amended by
//! decision 0028-ide-semantic-services, §2): reading and parsing `project.bs` and every module,
//! the multi-file source map, and lowering all modules into the project input of the database.

use std::convert::Infallible;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use backseat_base::{FileId, ModulePath, SourceMap, Span};
use backseat_diagnostics::Diagnostic;
use backseat_library::Mode;
use backseat_sema::{Canceled, CancellationFlag, Project, ProjectModule};
use backseat_syntax::{Parse, ProjectParse, SyntaxKind};

use crate::discover::{Discovery, discover_names, discover_with};
use crate::error::LoadError;
use crate::input::{ProjectDirectory, SOURCE_DIRECTORY_NAME, SOURCE_EXTENSION};
use crate::overlay::Overlay;

/// A loaded project: the input of the semantic database ([`Project`]) and everything else the
/// loader read ([`ProjectFiles`]).
#[derive(Debug)]
pub struct LoadedProject {
    /// The input of the database.
    input: Project,
    /// The files, their parses, the source map and the load diagnostics.
    files: ProjectFiles,
}

impl LoadedProject {
    /// The input of the database: the project's name and declaration, the syntax diagnostics of
    /// `project.bs`, every module with its text and syntax diagnostics, and the program store
    /// with one root per module (`backseat_sema::Database::from_project`).
    #[must_use]
    pub const fn input(&self) -> &Project {
        &self.input
    }

    /// The files of the project.
    #[must_use]
    pub const fn files(&self) -> &ProjectFiles {
        &self.files
    }

    /// The input of the database and the files, for a caller that builds the database.
    #[must_use]
    pub fn into_parts(self) -> (Project, ProjectFiles) {
        (self.input, self.files)
    }
}

/// The files of a loaded project.
///
/// They are the directory, the project's name, the source map with `project.bs` first and then
/// the modules in module-path order, the parses of all files, and the diagnostics of the load
/// (`E0064`, without location).
#[derive(Debug)]
pub struct ProjectFiles {
    /// The project directory.
    directory: ProjectDirectory,
    /// The source map of every file.
    sources: SourceMap,
    /// The path of `project.bs` as reached from the argument.
    project_path: PathBuf,
    /// The parse of `project.bs`.
    project_parse: ProjectParse,
    /// The modules, in module-path order.
    modules: Vec<LoadedModule>,
    /// The diagnostics of the load.
    diagnostics: Vec<Diagnostic>,
}

/// A module of a loaded project: its path, its file and its parse.
#[derive(Debug)]
pub struct LoadedModule {
    /// The module path.
    path: ModulePath,
    /// The path of the file as reached from the argument.
    file_path: PathBuf,
    /// The CST and the syntax diagnostics of the file.
    parse: Parse,
}

impl LoadedModule {
    /// The module path.
    #[must_use]
    pub const fn path(&self) -> &ModulePath {
        &self.path
    }

    /// The path of the module's file as reached from the argument, its display name in the
    /// source map (`demo/src/shapes.bs`).
    #[must_use]
    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    /// The ID of the module's file in the source map.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.parse.file()
    }

    /// The CST of the module's file and its syntax diagnostics.
    #[must_use]
    pub const fn parse(&self) -> &Parse {
        &self.parse
    }

    /// The path of the module's file relative to the project directory, as the headings of the
    /// dumps show it: `src/geometry/shapes.bs`.
    #[must_use]
    pub fn relative_file(&self) -> String {
        format!(
            "{SOURCE_DIRECTORY_NAME}/{}.{SOURCE_EXTENSION}",
            self.path.segments().join("/")
        )
    }
}

impl ProjectFiles {
    /// The project directory.
    #[must_use]
    pub const fn directory(&self) -> &ProjectDirectory {
        &self.directory
    }

    /// The project's name, or `None` without a valid `project` declaration.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.project_parse
            .name()
            .map(backseat_syntax::ProjectName::text)
    }

    /// The source map: `project.bs` first, then the modules in module-path order, each named by
    /// its path as reached from the argument, and last the embedded `core` library, named
    /// `<core>/core.bs` (decision 0033-core-library-and-prelude, §13).
    #[must_use]
    pub const fn sources(&self) -> &SourceMap {
        &self.sources
    }

    /// The path of `project.bs` as reached from the argument.
    #[must_use]
    pub fn project_path(&self) -> &Path {
        &self.project_path
    }

    /// The ID of `project.bs` in the source map.
    #[must_use]
    pub const fn project_file(&self) -> FileId {
        self.project_parse.file()
    }

    /// The parse of `project.bs`.
    #[must_use]
    pub const fn project_parse(&self) -> &ProjectParse {
        &self.project_parse
    }

    /// The modules, in module-path order.
    #[must_use]
    pub fn modules(&self) -> &[LoadedModule] {
        &self.modules
    }

    /// The diagnostics of the load, which come before all others (decision 0025 §12): `E0064`
    /// for every file or directory below `src/` whose name is not a valid module name, in the
    /// order of the walk.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}

/// Loads the project in `directory` from disk (decision 0025 §1, §3, §4, §11).
///
/// The files are found by [`discover`](crate::discover()); `project.bs` and then every module, in module-path
/// order, are read, added to a new source map under their paths as reached from the argument,
/// and parsed: `project.bs` with `backseat_syntax::parse_project_file`, whose help for a missing
/// declaration suggests the directory's name, and the modules in the three stages of decision
/// 0033 §11: the structural parse of every module (`backseat_syntax::parse_structure`), the
/// operator sets of the builder of `backseat-library`, and the expression stage of each module
/// with its set (`backseat_syntax::parse_expression_stage`). The builder's diagnostics join the
/// syntax diagnostics of the module whose file they label. A malformed `project.bs` does not
/// fail the load; its diagnostics are part of the input. The modules are lowered into one store
/// (`backseat_ast::lower_project`).
///
/// # Errors
///
/// - [`LoadError::NoProjectFile`] (`E0062`) if the directory has no `project.bs`.
/// - [`LoadError::ReadInput`] or [`LoadError::ReadDirectory`] (`E0027`) if a file or a directory
///   below `src/` cannot be read, and [`LoadError::InvalidUtf8`] (`E0028`) if a file is not
///   valid UTF-8; the first such file in the order above is named.
/// - [`LoadError::Source`] (`E0029`) if a file is too large or there are more files than the
///   source map holds.
/// - [`LoadError::Parse`] or [`LoadError::Ast`] for a compiler bug.
pub fn load(directory: &ProjectDirectory) -> Result<LoadedProject, LoadError> {
    match load_checked(directory, &Overlay::new(), || Ok::<(), Infallible>(())) {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Loads the project in `directory` as [`load`] does, with the texts of `overlay` in the place
/// of the files on disk, for the language server (decision 0028-ide-semantic-services, §2, §4).
///
/// A file of the overlay below `src/` that does not exist on disk is a module if its names are
/// valid ([`discover_with`]). Before it reads and before it parses each
/// file, the loader checks `cancellation`; once it is set, the load stops with [`Canceled`].
///
/// # Errors
///
/// [`Canceled`] if `cancellation` is set; otherwise the result of the load, with the errors of
/// [`load`].
pub fn load_with(
    directory: &ProjectDirectory,
    overlay: &Overlay,
    cancellation: &CancellationFlag,
) -> Result<Result<LoadedProject, LoadError>, Canceled> {
    load_checked(directory, overlay, || {
        if cancellation.is_canceled() {
            Err(Canceled)
        } else {
            Ok(())
        }
    })
}

/// Loads the project in `directory` with `overlay`, calling `check` before reading and before
/// parsing each file; an error of `check` stops the load.
fn load_checked<E>(
    directory: &ProjectDirectory,
    overlay: &Overlay,
    check: impl Fn() -> Result<(), E>,
) -> Result<Result<LoadedProject, LoadError>, E> {
    let discovery = match discover_with(directory, overlay) {
        Ok(discovery) => discovery,
        Err(error) => return Ok(Err(error)),
    };
    let project_path = discovery.project_file();
    check()?;
    let project_text = match read(directory, overlay, &project_path) {
        Ok(text) => text,
        Err(error) => return Ok(Err(error)),
    };
    let mut modules = Vec::with_capacity(discovery.modules().len());
    for module in discovery.modules() {
        check()?;
        match read(directory, overlay, module.file()) {
            Ok(text) => modules.push((module.path().clone(), module.file().to_owned(), text)),
            Err(error) => return Ok(Err(error)),
        }
    }
    assemble(
        &discovery,
        directory.directory_name().as_deref(),
        &project_text,
        modules,
        &check,
    )
}

/// Loads a project from memory, for tests and the IDE: the project file's text
/// `project_text` and each module's path and text (decision 0025 §11).
///
/// The result is the one that [`load`] gives for a project directory `directory` whose
/// `project.bs` has the text `project_text` and whose module files below `src/` have the given
/// paths and texts: the same source map, display names, diagnostics and input. Nothing is read
/// from disk; `directory` only names the files, and its last component is the name that the
/// help of a missing `project` declaration suggests. A module path whose segments are not
/// valid module names is reported with `E0064` as the walk reports the file or directory, and
/// the module with the empty path as the file `.bs`. Of two modules with one path, the later
/// one is kept.
///
/// # Errors
///
/// [`LoadError::Source`] (`E0029`) if a text is too large or there are more files than the
/// source map holds, and [`LoadError::Parse`] or [`LoadError::Ast`] for a compiler bug.
pub fn load_in_memory(
    directory: impl Into<PathBuf>,
    project_text: &str,
    modules: impl IntoIterator<Item = (ModulePath, String)>,
) -> Result<LoadedProject, LoadError> {
    let directory = ProjectDirectory::in_memory(directory.into());
    let texts: std::collections::BTreeMap<ModulePath, String> = modules.into_iter().collect();
    let discovery = discover_names(
        &directory,
        texts.keys().map(|path| {
            let mut names: Vec<OsString> = path.segments().iter().map(OsString::from).collect();
            let stem = names.pop().unwrap_or_default();
            let mut file_name = stem;
            file_name.push(".");
            file_name.push(SOURCE_EXTENSION);
            names.push(file_name);
            names
        }),
    );
    let modules = discovery
        .modules()
        .iter()
        .filter_map(|module| {
            texts.get(module.path()).map(|text| {
                (
                    module.path().clone(),
                    module.file().to_owned(),
                    text.clone(),
                )
            })
        })
        .collect();
    let suggested = directory
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    match assemble(
        &discovery,
        suggested.as_deref(),
        project_text,
        modules,
        &|| Ok::<(), Infallible>(()),
    ) {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Reads the file `path` of the project in `directory` (as the display names show it) as UTF-8
/// text: from `overlay` if it holds the file, otherwise from disk.
fn read(directory: &ProjectDirectory, overlay: &Overlay, path: &Path) -> Result<String, LoadError> {
    let located = directory.locate(path);
    if let Some(text) = overlay.get(&located) {
        return Ok(text.to_owned());
    }
    let bytes = std::fs::read(&located).map_err(|source| LoadError::ReadInput {
        path: path.to_owned(),
        source,
    })?;
    String::from_utf8(bytes).map_err(|error| LoadError::InvalidUtf8 {
        path: path.to_owned(),
        source: error.utf8_error(),
    })
}

/// Builds the loaded project of `discovery` from the text of `project.bs` and the paths, file
/// paths and texts of the modules, in module-path order; `suggested_name` is the name that the
/// help of a missing `project` declaration suggests. `check` is called before each file is
/// parsed; its error stops the load.
fn assemble<E>(
    discovery: &Discovery,
    suggested_name: Option<&str>,
    project_text: &str,
    modules: Vec<(ModulePath, PathBuf, String)>,
    check: &impl Fn() -> Result<(), E>,
) -> Result<Result<LoadedProject, LoadError>, E> {
    let mut sources = SourceMap::new();
    let project_path = discovery.project_file();
    check()?;
    let parsed = sources
        .add(project_path.display().to_string(), project_text)
        .map_err(LoadError::from)
        .and_then(|project_file| {
            Ok(backseat_syntax::parse_project_file(
                project_file,
                project_text,
                suggested_name,
            )?)
        });
    let project_parse = match parsed {
        Ok(parse) => parse,
        Err(error) => return Ok(Err(error)),
    };
    let project_file = project_parse.file();

    let mut files = Vec::with_capacity(modules.len());
    for (_, file_path, text) in &modules {
        check()?;
        match sources.add(file_path.display().to_string(), text.as_str()) {
            Ok(file) => files.push(file),
            Err(error) => return Ok(Err(error.into())),
        }
    }
    // The embedded `core` library follows the program's files, so their IDs do not change
    // (decision 0033-core-library-and-prelude, §13); the operator-set builder and the database
    // mount it.
    let core_file = match backseat_library::add_core(&mut sources) {
        Ok(file) => file,
        Err(error) => return Ok(Err(error.into())),
    };
    let program: Vec<crate::operators::Source<'_>> = modules
        .iter()
        .zip(&files)
        .map(|((path, _, text), file)| (path.clone(), *file, text.as_str()))
        .collect();
    check()?;
    let parsed = match crate::operators::parse_program(&program, Mode::Project, core_file) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(Err(error.into())),
    };
    let mut loaded = Vec::with_capacity(modules.len());
    let mut texts = Vec::with_capacity(modules.len());
    let mut diagnostics = Vec::with_capacity(modules.len());
    for ((path, file_path, text), (parse, module_diagnostics)) in modules.into_iter().zip(parsed) {
        loaded.push(LoadedModule {
            path,
            file_path,
            parse,
        });
        texts.push(text);
        diagnostics.push(module_diagnostics);
    }
    let lowered = backseat_ast::lower_project(
        loaded
            .iter()
            .map(|module| (module.path.clone(), &module.parse)),
    );
    let ast = match lowered {
        Ok(ast) => ast,
        Err(error) => return Ok(Err(error.into())),
    };

    let mut input = Project::new(ast)
        .with_project_diagnostics(project_parse.diagnostics().clone())
        .with_core_file(core_file);
    if let Some(name) = project_parse.name()
        && let Some(declaration) = project_parse
            .syntax()
            .children()
            .find(|node| node.kind() == SyntaxKind::ProjectDecl)
    {
        let span = Span::new(project_file, declaration.text_range());
        input = input.with_name(name.text(), span);
    }
    for ((module, text), diagnostics) in loaded.iter().zip(texts).zip(diagnostics) {
        input = input.with_module(ProjectModule::new(
            module.path.clone(),
            module.file(),
            text,
            diagnostics,
        ));
    }
    Ok(Ok(LoadedProject {
        input,
        files: ProjectFiles {
            directory: discovery.directory().clone(),
            sources,
            project_path,
            project_parse,
            modules: loaded,
            diagnostics: discovery.diagnostics().to_vec(),
        },
    }))
}
