//! The input of the database: a project, its modules and the one program
//! store (decision 0025-modules-imports-and-the-scheduler, §3, §11), and
//! the module tree derived from it.

use std::collections::{BTreeSet, HashMap};

use backseat_ast::{Ast, ModuleId};
use backseat_base::{FileId, ModulePath, Span};
use backseat_diagnostics::{Diagnostic, Diagnostics};

/// The input of a [`Database`](crate::Database): a whole project, replaced
/// as a whole (decision 0025-modules-imports-and-the-scheduler, §11).
///
/// A project is its name and the span of its `project` declaration in
/// `project.bs` (both absent for a malformed `project.bs`), the syntax
/// diagnostics of `project.bs`, and for each module its path, its file ID,
/// its source text and its syntax diagnostics ([`ProjectModule`]), together
/// with the one program store that holds every module
/// ([`backseat_ast::lower_project`]).
///
/// A **single source file** is a project input with one module whose path
/// is empty ([`Project::single_file`]): it has no name, no modules to
/// import from and no `project.bs`; everything that depends on the mode
/// (`E0065`, the import help, the first-segment rule of paths) is decided
/// by this shape.
///
/// ```
/// use backseat_base::{ModulePath, SourceMap};
/// use backseat_sema::{Database, Project, ProjectModule};
///
/// let mut sources = SourceMap::new();
/// let main_text = "import census::count;\nfunction main() ~> I32 { count() }";
/// let census_text = "export function count() ~> I32 { 3 }";
/// let main_file = sources.add("src/main.bs", main_text)?;
/// let census_file = sources.add("src/census.bs", census_text)?;
/// let main = backseat_syntax::parse(main_file, main_text)?;
/// let census = backseat_syntax::parse(census_file, census_text)?;
/// let ast = backseat_ast::lower_project([
///     (ModulePath::new(["main"]), &main),
///     (ModulePath::new(["census"]), &census),
/// ])?;
/// let project = Project::new(ast)
///     .with_module(ProjectModule::new(
///         ModulePath::new(["main"]),
///         main_file,
///         main_text,
///         main.diagnostics().clone(),
///     ))
///     .with_module(ProjectModule::new(
///         ModulePath::new(["census"]),
///         census_file,
///         census_text,
///         census.diagnostics().clone(),
///     ));
/// let db = Database::from_project(project);
/// // `project.bs` is missing in this input, but `src/main.bs` declares the
/// // entry point, and the import resolves.
/// assert!(!db.has_errors()?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Project {
    /// The project's name, from its `project` declaration.
    name: Option<String>,
    /// The span of the `project` declaration in `project.bs`.
    declaration: Option<Span>,
    /// The syntax diagnostics of `project.bs`.
    file_diagnostics: Diagnostics,
    /// The modules with their texts, in module-path order.
    modules: Vec<ProjectModule>,
    /// The program store with one root per module.
    ast: Ast,
    /// Whether the input was made by [`Project::single_file`], or was a
    /// single file when the core library was mounted.
    single_file: bool,
    /// The file ID of the core library's file in the caller's source map,
    /// or `None` to take the ID after the program's last file.
    core_file: Option<FileId>,
    /// Whether the core library is mounted.
    mounted: bool,
    /// The text mounted as the core library: the embedded one, except in
    /// the crate's tests of `core`'s checks.
    core_text: &'static str,
}

/// One module of a [`Project`]: its path, the file ID of its source file,
/// its source text and the syntax diagnostics of parsing it.
#[derive(Clone, Debug)]
pub struct ProjectModule {
    /// The module path.
    path: ModulePath,
    /// The file of the module.
    file: FileId,
    /// The source text of the file.
    text: String,
    /// The lexical and syntax diagnostics of parsing the text.
    syntax_diagnostics: Diagnostics,
}

impl ProjectModule {
    /// A module with the path `path`, whose source file `file` has the text
    /// `text` and the syntax diagnostics `syntax_diagnostics`.
    ///
    /// The spans of the module's root in the program store must refer to
    /// `file`, and the syntax diagnostics must be those of the parse that
    /// the module was lowered from.
    #[must_use]
    pub fn new(
        path: ModulePath,
        file: FileId,
        text: impl Into<String>,
        syntax_diagnostics: Diagnostics,
    ) -> Self {
        Self {
            path,
            file,
            text: text.into(),
            syntax_diagnostics,
        }
    }

    /// The module path.
    #[must_use]
    pub const fn path(&self) -> &ModulePath {
        &self.path
    }

    /// The file of the module.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.file
    }

    /// The source text of the module's file.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The lexical and syntax diagnostics of the module's file.
    #[must_use]
    pub const fn syntax_diagnostics(&self) -> &Diagnostics {
        &self.syntax_diagnostics
    }
}

impl Project {
    /// A project without name and modules whose program store is `ast`;
    /// [`with_module`](Self::with_module) adds the text of each module.
    #[must_use]
    pub fn new(ast: Ast) -> Self {
        Self {
            name: None,
            declaration: None,
            file_diagnostics: Diagnostics::new(),
            modules: Vec::new(),
            ast,
            single_file: false,
            core_file: None,
            mounted: false,
            core_text: backseat_library::core_text(),
        }
    }

    /// The project with the file ID `file` for the core library, which the
    /// caller added to its source map after the program's own files
    /// (`backseat_library::add_core`; decision 0033-core-library-and-prelude,
    /// §2, §13), so that the locations of `core`'s declarations and the
    /// diagnostics in it render from its source map. Without it, the core
    /// library gets the ID after the program's last file, the one that the
    /// source map gives the next file added.
    #[must_use]
    pub const fn with_core_file(mut self, file: FileId) -> Self {
        self.core_file = Some(file);
        self
    }

    /// The project with `text` mounted as the core library instead of the
    /// embedded text, for the tests of `core`'s checks.
    #[cfg(test)]
    pub(crate) const fn with_core_text(mut self, text: &'static str) -> Self {
        self.core_text = text;
        self
    }

    /// The file ID of the core library's file once it is mounted (see
    /// [`with_core_file`](Self::with_core_file)), or `None` before.
    #[must_use]
    pub fn core_file(&self) -> Option<FileId> {
        self.core_module().map(ProjectModule::file)
    }

    /// The module of the core library once it is mounted, `None` before.
    pub(crate) fn core_module(&self) -> Option<&ProjectModule> {
        if !self.mounted {
            return None;
        }
        let path = crate::library::core_path();
        self.modules.iter().find(|module| module.path == path)
    }

    /// Mounts the core library as the module `core` of the project
    /// (decision 0033-core-library-and-prelude, §2): parses its embedded
    /// text as its file, lowers it into the program store, where it takes
    /// its place in module-path order without changing the IDs of the
    /// program's nodes, and adds it to the modules. Its lexical and syntax
    /// diagnostics are internal compiler errors (`E0034`). Mounting twice
    /// changes nothing; a store that already has a module `core` keeps it,
    /// and an internal compiler error is reported.
    pub(crate) fn mount_core(&mut self) {
        if self.mounted {
            return;
        }
        self.single_file = self.is_single_file();
        self.mounted = true;
        let Some(file) = self.core_file.or_else(|| self.next_file()) else {
            self.file_diagnostics.push(crate::library::internal_error(
                "there is no file ID left for `core`",
                None,
            ));
            return;
        };
        let parse = match backseat_syntax::parse(file, self.core_text) {
            Ok(parse) => parse,
            Err(error) => {
                self.file_diagnostics
                    .push(crate::library::internal_error(&error.to_string(), None));
                return;
            }
        };
        let path = crate::library::core_path();
        if let Err(error) = backseat_ast::lower_into(&mut self.ast, path.clone(), &parse) {
            self.file_diagnostics
                .push(crate::library::internal_error(&error.to_string(), None));
            return;
        }
        let diagnostics: Diagnostics = parse
            .diagnostics()
            .iter()
            .cloned()
            .map(crate::library::as_internal_error)
            .collect();
        self.modules.retain(|module| module.path != path);
        let module = ProjectModule::new(path, file, self.core_text, diagnostics);
        let position = self
            .modules
            .partition_point(|known| known.path < module.path);
        self.modules.insert(position, module);
    }

    /// The file ID after the program's last file: the file of a module, of
    /// the project declaration or of a module root of the store; the first
    /// ID without any file.
    fn next_file(&self) -> Option<FileId> {
        let modules = self.modules.iter().map(ProjectModule::file);
        let declaration = self.declaration.map(Span::file);
        let roots = self.ast.modules().filter_map(|module| {
            self.ast
                .provenance(module)
                .and_then(backseat_ast::Provenance::span)
                .map(Span::file)
        });
        modules
            .chain(declaration)
            .chain(roots)
            .max()
            .map_or(Some(FileId::FIRST), FileId::next)
    }

    /// The input of a single source file: the text `text`, the AST `ast`
    /// lowered from it ([`backseat_ast::lower`]) and the syntax diagnostics
    /// of parsing it, as one module with the empty path.
    ///
    /// The file ID is that of the AST's module root.
    #[must_use]
    pub fn single_file(text: impl Into<String>, ast: Ast, syntax_diagnostics: Diagnostics) -> Self {
        let file = ast
            .modules()
            .next()
            .and_then(|module| ast.provenance(module))
            .and_then(backseat_ast::Provenance::span)
            .map(Span::file);
        let mut project = Self::new(ast);
        project.single_file = true;
        match file {
            Some(file) => {
                project.modules.push(ProjectModule::new(
                    ModulePath::empty(),
                    file,
                    text,
                    syntax_diagnostics,
                ));
            }
            // A store without a module root has no file whose text could be
            // quoted; its syntax diagnostics are still reported.
            None => project.file_diagnostics = syntax_diagnostics,
        }
        project
    }

    /// The project with the name `name`, declared by the `project`
    /// declaration at `declaration` in `project.bs`.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>, declaration: Span) -> Self {
        self.name = Some(name.into());
        self.declaration = Some(declaration);
        self
    }

    /// The project with the syntax diagnostics `diagnostics` of
    /// `project.bs`, which the database reports first.
    #[must_use]
    pub fn with_project_diagnostics(mut self, diagnostics: Diagnostics) -> Self {
        self.file_diagnostics = diagnostics;
        self
    }

    /// The project with the module `module`, whose path names a module root
    /// of the program store. The modules are kept in module-path order; a
    /// module with the path of an earlier one replaces it.
    #[must_use]
    pub fn with_module(mut self, module: ProjectModule) -> Self {
        let position = self
            .modules
            .partition_point(|known| known.path < module.path);
        match self.modules.get_mut(position) {
            Some(known) if known.path == module.path => *known = module,
            Some(_) | None => self.modules.insert(position, module),
        }
        self
    }

    /// The project's name, or `None` without a valid `project` declaration
    /// or in single-file mode.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The span of the `project` declaration, or `None` without one.
    #[must_use]
    pub const fn declaration(&self) -> Option<Span> {
        self.declaration
    }

    /// The syntax diagnostics of `project.bs`.
    #[must_use]
    pub const fn project_diagnostics(&self) -> &Diagnostics {
        &self.file_diagnostics
    }

    /// The modules with their texts, in module-path order.
    #[must_use]
    pub fn modules(&self) -> &[ProjectModule] {
        &self.modules
    }

    /// The program store with one root per module.
    #[must_use]
    pub const fn ast(&self) -> &Ast {
        &self.ast
    }

    /// Whether the input is a single source file: one module whose path is
    /// empty (decision 0025-modules-imports-and-the-scheduler, §11).
    #[must_use]
    pub fn is_single_file(&self) -> bool {
        let mut paths = self
            .ast
            .modules()
            .filter_map(|module| self.ast.module_path(module));
        self.single_file
            || matches!((paths.next(), paths.next()), (Some(path), None) if path.is_empty())
    }
}

/// The module tree of a project input (decision
/// 0025-modules-imports-and-the-scheduler, §3): the modules of the program
/// store, the empty modules that only have children (a directory without a
/// file of its name), the children of each module, and the files of the
/// modules in module-path order.
#[derive(Clone, Default, Debug)]
pub(crate) struct ModuleTree {
    /// Whether the input is a single source file.
    single_file: bool,
    /// The child modules of each module, the empty path for the top-level
    /// modules, by segment.
    children: HashMap<ModulePath, BTreeSet<String>>,
    /// The module root of each module of the store, by path.
    modules: HashMap<ModulePath, ModuleId>,
    /// The paths that have a file of their own in the input.
    with_file: HashMap<ModulePath, FileId>,
    /// The position of each module file in module-path order.
    ranks: HashMap<FileId, usize>,
    /// The index of each module file in the input's list of modules.
    indexes: HashMap<FileId, usize>,
}

impl ModuleTree {
    /// The module tree of `project`.
    pub(crate) fn of(project: &Project) -> Self {
        let mut tree = Self {
            single_file: project.is_single_file(),
            ..Self::default()
        };
        let ast = project.ast();
        for module in ast.modules() {
            let Some(path) = ast.module_path(module) else {
                continue;
            };
            tree.modules.insert(path.clone(), module);
            // Every prefix of a module path is a module: the parent of its
            // last segment, an empty module if it has no file.
            let mut parent = ModulePath::empty();
            for segment in path.segments() {
                tree.children
                    .entry(parent.clone())
                    .or_default()
                    .insert(segment.clone());
                parent = parent.child(segment.clone());
            }
        }
        for (index, module) in project.modules().iter().enumerate() {
            tree.with_file.insert(module.path().clone(), module.file());
            tree.indexes.insert(module.file(), index);
        }
        let mut files: Vec<(&ModulePath, FileId)> = tree
            .with_file
            .iter()
            .map(|(path, &file)| (path, file))
            .collect();
        files.sort();
        tree.ranks = files
            .into_iter()
            .enumerate()
            .map(|(rank, (_, file))| (file, rank))
            .collect();
        tree
    }

    /// Whether the input is a single source file, without modules to
    /// import from.
    pub(crate) const fn is_single_file(&self) -> bool {
        self.single_file
    }

    /// Whether `parent` has the child module `segment`; the empty path has
    /// the top-level modules as children. A single file has no modules but
    /// the core library's, `core`, a top-level module in both modes
    /// (decision 0033-core-library-and-prelude, §2).
    pub(crate) fn has_child(&self, parent: &ModulePath, segment: &str) -> bool {
        self.children
            .get(parent)
            .is_some_and(|children| children.contains(segment))
    }

    /// The module root of the module `path`, or `None` for an empty module
    /// or a path that names no module.
    pub(crate) fn module(&self, path: &ModulePath) -> Option<ModuleId> {
        self.modules.get(path).copied()
    }

    /// The file of the module `path`, or `None` for an empty module.
    pub(crate) fn file(&self, path: &ModulePath) -> Option<FileId> {
        self.with_file.get(path).copied()
    }

    /// The index of the module of `file` in the input's list of modules.
    pub(crate) fn index(&self, file: FileId) -> Option<usize> {
        self.indexes.get(&file).copied()
    }

    /// The key by which diagnostics are sorted (decision
    /// 0025-modules-imports-and-the-scheduler, §12): those of `project.bs`
    /// (any file that is not a module's) first, then the modules in
    /// module-path order, each by the start of the primary label;
    /// diagnostics without a primary label last.
    pub(crate) fn sort_key(&self, diagnostic: &Diagnostic) -> (bool, usize, u32) {
        diagnostic.primary_label().map_or((true, 0, 0), |label| {
            let span = label.span();
            let rank = self
                .ranks
                .get(&span.file())
                .map_or(0, |rank| rank.saturating_add(1));
            (false, rank, u32::from(span.range().start()))
        })
    }
}

/// The display path of the module `path` in notes:
/// `src/shapes.bs`, or `src/geometry/` for an empty module, and the source
/// name `<core>/core.bs` for the core library.
pub(crate) fn module_file_name(path: &ModulePath, has_file: bool) -> String {
    if *path == crate::library::core_path() {
        return backseat_library::CORE_SOURCE_NAME.to_owned();
    }
    let joined = path.segments().join("/");
    if has_file {
        format!("src/{joined}.bs")
    } else {
        format!("src/{joined}/")
    }
}
