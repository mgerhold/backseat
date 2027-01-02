//! Imports (decision 0025-modules-imports-and-the-scheduler, §6): what each
//! import of a module names, the names that it adds to the module's
//! namespace, and its diagnostics.
//!
//! An import is resolved from the root, never against the file's own
//! names: its first segment among the top-level modules, each further one
//! among the child modules and the **written** declarations of the module
//! reached so far ([`segment`]). Resolving needs only the written exported
//! declarations of the input, so it never constructs another module (§6,
//! "Not a request"): the imports of a revision are resolved once, from the
//! input ([`Imports::build`]).
//!
//! An import that resolves to an exported declaration adds the
//! declaration's name to its module's namespace. Every other import adds
//! its name as **unresolved**: the name has the error type, and its uses
//! cause no further diagnostics (§21, "Cascades"). So does every import of
//! a single file (`E0065`) and an import with a syntax error, whose name is
//! the one it would have imported (owner answer 2 on #389).

use std::collections::HashMap;

use backseat_ast::{Ast, DeclId, Ident, ImportId, ModuleId, PrecedenceId};
use backseat_base::{ModulePath, Span, TextRange};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::project::ModuleTree;
use crate::resolve::{DUPLICATE_DEFINITION, duplicate, with_primary};

/// Code of the diagnostic for an import in single-file mode.
const IMPORT_IN_SINGLE_FILE: &str = "E0065";
/// Code of the diagnostic for a path that names no module or declaration.
pub(crate) const NO_SUCH_NAME: &str = "E0066";
/// Code of the diagnostic for a declaration of another module that is not
/// exported.
pub(crate) const NOT_EXPORTED: &str = "E0067";
/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";

/// The names that are reserved for relative paths (decision
/// 0025-modules-imports-and-the-scheduler, §4, owner R8.5).
pub(crate) const RELATIVE: [&str; 3] = ["self", "this", "super"];

/// What a segment of a path names in the module tree (decision
/// 0025-modules-imports-and-the-scheduler, §6, §7).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    /// A module, which continues the module part of the path.
    Module(ModulePath),
    /// A written declaration of the module reached so far, which ends the
    /// module part.
    Decl(DeclId),
    /// Nothing.
    Missing,
}

/// What the segment `name` after the module `at` names (the top-level
/// modules after the empty path): a child module, else a written
/// declaration of `at` in the input `input`; the two cannot both match
/// (`E0004`, decision 0025-modules-imports-and-the-scheduler, §3), and the
/// child module is taken if they do.
pub(crate) fn segment(tree: &ModuleTree, input: &Ast, at: &ModulePath, name: &str) -> Step {
    if tree.has_child(at, name) {
        return Step::Module(at.child(name));
    }
    if at.is_empty() {
        return Step::Missing;
    }
    tree.module(at)
        .and_then(|module| written_decl(input, module, name))
        .map_or(Step::Missing, Step::Decl)
}

/// The first written module-level function, extern function or class named
/// `name` of the module `module` of the input `input`.
pub(crate) fn written_decl(input: &Ast, module: ModuleId, name: &str) -> Option<DeclId> {
    input.decls(module).find(|&decl| {
        !matches!(decl, DeclId::ComptimeBlock(_))
            && input
                .decl_name(decl)
                .is_some_and(|known| known.text() == name)
    })
}

/// The precedence group named `name` of the module `module` of the input
/// `input`, with whether it is written with `export`: a group is a
/// declaration of its module (decision 0032, §6), but no [`DeclId`].
pub(crate) fn written_group(
    input: &Ast,
    module: ModuleId,
    name: &str,
) -> Option<(PrecedenceId, bool)> {
    input
        .precedence_decls(module)
        .find(|(_, group)| group.name().text() == name)
        .map(|(id, group)| (id, group.is_exported()))
}

/// Whether the declaration `decl` of `ast` is written with `export`.
pub(crate) fn is_exported(ast: &Ast, decl: DeclId) -> bool {
    match decl {
        DeclId::Function(id) => ast
            .function(id)
            .is_some_and(backseat_ast::Function::is_exported),
        DeclId::ExternFunction(id) => ast
            .extern_function(id)
            .is_some_and(backseat_ast::ExternFunction::is_exported),
        DeclId::Class(id) => ast.class(id).is_some_and(backseat_ast::Class::is_exported),
        DeclId::ComptimeBlock(_) => false,
    }
}

/// What the name of the declaration `decl` of `ast` denotes: for an
/// intrinsic declaration of `core`, the built-in type or intrinsic (decision
/// 0033-core-library-and-prelude, §3).
pub(crate) fn definition(ast: &Ast, decl: DeclId) -> Option<Definition> {
    if let Some(definition) = ast
        .module_of(decl)
        .and_then(|module| crate::library::intrinsic_definition(ast, module, decl))
    {
        return Some(definition);
    }
    match decl {
        DeclId::Function(id) => Some(Definition::Function(id)),
        DeclId::ExternFunction(id) => Some(Definition::ExternFunction(id)),
        DeclId::Class(id) => Some(Definition::Class(id)),
        DeclId::ComptimeBlock(_) => None,
    }
}

/// The kind of the declaration `decl` in messages: "function", "extern
/// function" or "class".
pub(crate) const fn decl_kind(decl: DeclId) -> &'static str {
    match decl {
        DeclId::Function(_) | DeclId::ComptimeBlock(_) => "function",
        DeclId::ExternFunction(_) => "extern function",
        DeclId::Class(_) => "class",
    }
}

/// What one import names.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Outcome {
    /// An import of a single file (`E0065`).
    SingleFile,
    /// An import with a syntax error, which the parser reported.
    Erroneous,
    /// A relative first segment (`E0023`).
    Relative,
    /// The segment at the index names no module (`E0066`).
    NoModule(usize),
    /// The last segment names no declaration of the module (`E0066`).
    NoDecl(ModulePath),
    /// A class member, from the segment at the index on (`E0023`).
    Member(usize),
    /// A module (`E0023`).
    Module,
    /// A declaration without `export` of another module (`E0067`).
    Private(ModulePath, DeclId),
    /// A declaration that may be imported.
    Resolved(DeclId),
    /// A precedence group that may be imported (decision 0032, §6).
    Group(PrecedenceId),
    /// A precedence group without `export` of another module (`E0067`).
    PrivateGroup(ModulePath, PrecedenceId),
}

/// One import of a module, with what it names.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Resolution {
    /// The import.
    import: ImportId,
    /// What it names.
    outcome: Outcome,
    /// The name that it adds to its module's namespace, if any.
    name: Option<Ident>,
}

/// The imports of all modules of an input, resolved.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Imports {
    /// The imports of each module, in source order.
    modules: HashMap<ModuleId, Vec<Resolution>>,
    /// The name that each module's imports add, with the first import that
    /// adds it and what it denotes: `None` for an unresolved import.
    names: HashMap<ModuleId, HashMap<String, (ImportId, Option<Definition>)>>,
}

impl Imports {
    /// Resolves the imports of every module of the input of `db`.
    pub(crate) fn build(db: &Database) -> Self {
        let input = db.ast();
        let tree = db.tree();
        let mut imports = Self::default();
        for module in input.modules() {
            let mut resolutions = Vec::new();
            let mut names: HashMap<String, (ImportId, Option<Definition>)> = HashMap::new();
            let importing = input.module_path(module).cloned().unwrap_or_default();
            for (id, import) in input.imports(module) {
                // Operator imports are resolved by the operator-set builder
                // of `backseat-library` (decision 0033, §10).
                if import.operator().is_some() {
                    continue;
                }
                let outcome = resolve(tree, input, &importing, import);
                let name = match outcome {
                    Outcome::Erroneous => erroneous_name(db, id, import),
                    Outcome::SingleFile
                    | Outcome::Relative
                    | Outcome::NoModule(_)
                    | Outcome::NoDecl(_)
                    | Outcome::Member(_)
                    | Outcome::Module
                    | Outcome::Private(..)
                    | Outcome::Resolved(_)
                    | Outcome::Group(_)
                    | Outcome::PrivateGroup(..) => import.segments().last().cloned(),
                };
                if let Some(name) = &name {
                    let target = match outcome {
                        Outcome::Resolved(decl) => definition(input, decl),
                        Outcome::Group(group) => Some(Definition::Group(group)),
                        Outcome::SingleFile
                        | Outcome::Erroneous
                        | Outcome::Relative
                        | Outcome::NoModule(_)
                        | Outcome::NoDecl(_)
                        | Outcome::Member(_)
                        | Outcome::Module
                        | Outcome::Private(..)
                        | Outcome::PrivateGroup(..) => None,
                    };
                    names.entry(name.text().to_owned()).or_insert((id, target));
                }
                resolutions.push(Resolution {
                    import: id,
                    outcome,
                    name,
                });
            }
            imports.modules.insert(module, resolutions);
            imports.names.insert(module, names);
        }
        imports
    }

    /// The first import of the module `module` that adds `name`, with what
    /// the name denotes: `None` for an unresolved import.
    pub(crate) fn name(
        &self,
        module: ModuleId,
        name: &str,
    ) -> Option<(ImportId, Option<Definition>)> {
        self.names.get(&module)?.get(name).cloned()
    }

    /// The diagnostics of the imports of every module (memoized by the
    /// caller): `E0065`, `E0066`, `E0067`, `E0023` and the duplicate
    /// imports (`E0004`). They are computed against the program as it
    /// stands, so that a declaration that a block injected is named in
    /// `E0067` (decision 0025-modules-imports-and-the-scheduler, §8).
    pub(crate) fn diagnostics(&self, db: &Database) -> Vec<Diagnostic> {
        let input = db.ast();
        let mut diagnostics = Vec::new();
        for module in input.modules() {
            let mut first: HashMap<&str, &Ident> = HashMap::new();
            for resolution in self.modules.get(&module).into_iter().flatten() {
                let Some(import) = input.import(resolution.import) else {
                    continue;
                };
                diagnostics.extend(outcome_diagnostic(db, resolution, import.segments()));
                let Some(name) = &resolution.name else {
                    continue;
                };
                if matches!(resolution.outcome, Outcome::SingleFile | Outcome::Erroneous) {
                    continue;
                }
                match first.get(name.text()) {
                    Some(&earlier) => diagnostics.push(duplicate_import(name, earlier)),
                    None => {
                        first.insert(name.text(), name);
                    }
                }
            }
        }
        diagnostics
    }
}

/// Resolves the import `import` of the module `importing` in the module tree
/// `tree` against the written declarations of the input `input`.
fn resolve(
    tree: &ModuleTree,
    input: &Ast,
    importing: &ModulePath,
    import: &backseat_ast::Import,
) -> Outcome {
    if import.is_erroneous() {
        return Outcome::Erroneous;
    }
    let segments = import.segments();
    // In a single file, only imports from `core` are allowed (decision
    // 0033-core-library-and-prelude, §2).
    if tree.is_single_file()
        && !segments
            .first()
            .is_some_and(|first| tree.has_child(&ModulePath::empty(), first.text()))
    {
        return Outcome::SingleFile;
    }
    if segments
        .first()
        .is_some_and(|first| RELATIVE.contains(&first.text()))
    {
        return Outcome::Relative;
    }
    let mut at = ModulePath::empty();
    let last = segments.len().saturating_sub(1);
    for (index, name) in segments.iter().enumerate() {
        match segment(tree, input, &at, name.text()) {
            Step::Module(path) => at = path,
            Step::Decl(decl) if index == last => {
                // An import of a declaration of its own module is not
                // checked for `export`: it is a conflict with the
                // declaration (`E0004`).
                return if is_exported(input, decl) || at == *importing {
                    Outcome::Resolved(decl)
                } else {
                    Outcome::Private(at, decl)
                };
            }
            Step::Decl(_) => return Outcome::Member(index.saturating_add(1)),
            Step::Missing if index == last && !at.is_empty() => {
                // A precedence group is a declaration of its module
                // (decision 0032, §6), imported by name.
                let group = tree
                    .module(&at)
                    .and_then(|module| written_group(input, module, name.text()));
                return match group {
                    Some((id, exported)) if exported || at == *importing => Outcome::Group(id),
                    Some((id, _)) => Outcome::PrivateGroup(at, id),
                    None => Outcome::NoDecl(at),
                };
            }
            Step::Missing => return Outcome::NoModule(index),
        }
    }
    Outcome::Module
}

/// The name that the import `id` with a syntax error would have added, so
/// that its uses cause no further diagnostics (owner answer 2 on #389): the
/// alias after `as`, else the last segment if the path ends with a name;
/// none for a glob or a group.
fn erroneous_name(db: &Database, id: ImportId, import: &backseat_ast::Import) -> Option<Ident> {
    let text = db
        .ast()
        .provenance(id)
        .and_then(backseat_ast::Provenance::span)
        .and_then(|span| db.source_text_of(span))
        .unwrap_or_default();
    if text.contains(['*', '{']) {
        return None;
    }
    let last = import.segments().last()?;
    if let Some((_, alias)) = text.split_once(" as ") {
        let alias: String = alias
            .trim_start()
            .chars()
            .take_while(|&c| c == '_' || c.is_alphanumeric())
            .collect();
        return (!alias.is_empty()).then(|| Ident::new(alias, last.provenance().clone()));
    }
    let after = last
        .provenance()
        .span()
        .and_then(|span| {
            let import_span = db.ast().provenance(id)?.span()?;
            let offset = usize::from(span.range().end())
                .checked_sub(usize::from(import_span.range().start()))?;
            text.get(offset..)
        })
        .unwrap_or_default();
    // A path that ends with `::` names nothing.
    (!after.trim_start().starts_with("::")).then(|| last.clone())
}

/// The diagnostic of the import whose segments are `segments`, resolved as
/// `resolution`, if it has one.
fn outcome_diagnostic(
    db: &Database,
    resolution: &Resolution,
    segments: &[Ident],
) -> Option<Diagnostic> {
    let span_of = |index: usize| {
        segments
            .get(index)
            .and_then(|name| name.provenance().span())
    };
    let from = |index: usize| {
        let start = span_of(index)?;
        let end = segments.last()?.provenance().span()?;
        Some(Span::new(
            start.file(),
            TextRange::new(start.range().start(), end.range().end()),
        ))
    };
    let import_span = db
        .ast()
        .provenance(resolution.import)
        .and_then(backseat_ast::Provenance::span);
    match &resolution.outcome {
        Outcome::Erroneous | Outcome::Resolved(_) | Outcome::Group(_) => None,
        Outcome::PrivateGroup(module, group) => {
            let name = segments.last()?;
            Some(private_group(
                db,
                module,
                *group,
                name.text(),
                name.provenance().span(),
            ))
        }
        Outcome::SingleFile => Some(
            with_primary(
                Diagnostic::error("imports are not available in a single file")
                    .with_code(IMPORT_IN_SINGLE_FILE),
                import_span,
                "an import in a single file",
            )
            .with_note(
                "a single source file is compiled on its own; a project is a directory with \
                 `project.bs` and its modules in `src/`",
            ),
        ),
        Outcome::Relative => Some(relative_path(
            "relative imports are not supported yet",
            span_of(0),
        )),
        Outcome::NoModule(index) => {
            let path = ModulePath::new(
                segments
                    .iter()
                    .take(index.saturating_add(1))
                    .map(Ident::text),
            );
            Some(no_module(&path, span_of(*index)))
        }
        Outcome::NoDecl(module) => {
            let name = segments.last()?;
            Some(missing_decl(
                db,
                module,
                name.text(),
                name.provenance().span(),
            ))
        }
        Outcome::Member(index) => Some(with_primary(
            Diagnostic::error("importing class members is not supported yet")
                .with_code(NOT_SUPPORTED),
            from(*index),
            "a class member",
        )),
        Outcome::Module => Some(with_primary(
            Diagnostic::error("importing modules is not supported yet").with_code(NOT_SUPPORTED),
            from(0),
            "a module",
        )),
        Outcome::Private(module, decl) => {
            let name = segments.last()?;
            Some(not_exported(
                db,
                module,
                *decl,
                name.text(),
                name.provenance().span(),
            ))
        }
    }
}

/// The diagnostic `E0023` for a relative first segment at `span` with the
/// message `message`.
pub(crate) fn relative_path(message: &str, span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error(message).with_code(NOT_SUPPORTED),
        span,
        "reserved for relative paths",
    )
}

/// The diagnostic `E0066` for the module `path`, which does not exist, at
/// `span`.
pub(crate) fn no_module(path: &ModulePath, span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error(format!("no module `{path}` in this project")).with_code(NO_SUCH_NAME),
        span,
        "no such module",
    )
}

/// The diagnostic `E0067` for the precedence group `group` named `name` at
/// `span`, which the module `module` declares without `export` (decision
/// 0032, §6; decision 0025-modules-imports-and-the-scheduler, §8), for an
/// import of it and for a path to it.
pub(crate) fn private_group(
    db: &Database,
    module: &ModulePath,
    group: PrecedenceId,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!(
            "precedence group `{name}` of module `{module}` is not exported"
        ))
        .with_code(NOT_EXPORTED),
        span,
        "not exported",
    );
    let declared = db
        .ast()
        .precedence(group)
        .and_then(|group| group.name().provenance().span());
    let diagnostic = match declared {
        Some(span) => diagnostic.with_secondary_label(span, "declared here without `export`"),
        None => diagnostic,
    };
    export_help(module, diagnostic)
}

/// `diagnostic` with the help ``add `export` to its declaration`` for a
/// declaration of `module`, unless `module` is `core`, whose embedded
/// source a program cannot change (decision
/// 0033-core-library-and-prelude, §2).
fn export_help(module: &ModulePath, diagnostic: Diagnostic) -> Diagnostic {
    if *module == crate::library::core_path() {
        diagnostic
    } else {
        diagnostic.with_help("add `export` to its declaration")
    }
}

/// The diagnostic for `name` at `span`, which names no written declaration
/// of the module `module`: `E0066`, or `E0067` with the note on the
/// injection if a block of the module injected a declaration of that name
/// into the program as it stands (decision
/// 0025-modules-imports-and-the-scheduler, §8).
pub(crate) fn missing_decl(
    db: &Database,
    module: &ModulePath,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    let program = db.program_now();
    let injected = db.tree().module(module).and_then(|id| {
        // The help reads the name slot like a lookup (decision
        // 0027-dependency-tracking-and-invalidation, §3).
        db.read_name(id, name);
        program.decls(id).find(|&decl| {
            !matches!(decl, DeclId::ComptimeBlock(_))
                && program
                    .decl_name(decl)
                    .is_some_and(|known| known.text() == name)
        })
    });
    if let Some(decl) = injected {
        return not_exported(db, module, decl, name, span);
    }
    with_primary(
        Diagnostic::error(format!("no declaration `{name}` in module `{module}`"))
            .with_code(NO_SUCH_NAME),
        span,
        "no such declaration",
    )
}

/// The diagnostic `E0067` for the declaration `decl` of the module
/// `module`, named `name` at `span`, which is not exported (decision
/// 0025-modules-imports-and-the-scheduler, §8): with a secondary label on
/// the declaration and the help to export it, or, for a declaration that a
/// block injected, the note that injected declarations cannot be exported.
pub(crate) fn not_exported(
    db: &Database,
    module: &ModulePath,
    decl: DeclId,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    let program = db.program_now();
    let kind = decl_kind(decl);
    let diagnostic = with_primary(
        Diagnostic::error(format!(
            "{kind} `{name}` of module `{module}` is not exported"
        ))
        .with_code(NOT_EXPORTED),
        span,
        "not exported",
    );
    let declared = program.decl_name(decl).or_else(|| db.ast().decl_name(decl));
    let injected = declared.and_then(|name| name.provenance().injection());
    if let Some((run, _)) = injected {
        // Unit names are qualified by their module (decision
        // 0025-modules-imports-and-the-scheduler, §10).
        let unit = crate::construct::run_name(db, run);
        return diagnostic.with_note(format!(
            "it was injected by `{unit}`, and injected declarations cannot be exported"
        ));
    }
    let diagnostic = match declared.and_then(|name| name.provenance().span()) {
        Some(span) => diagnostic.with_secondary_label(span, "declared here without `export`"),
        None => diagnostic,
    };
    export_help(module, diagnostic)
}

/// The diagnostic `E0004` for the import of `name`, which the earlier
/// import of `first` already adds.
fn duplicate_import(name: &Ident, first: &Ident) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!(
            "the name `{}` is defined more than once",
            name.text()
        ))
        .with_code(DUPLICATE_DEFINITION),
        name.provenance().span(),
        "imported again here",
    );
    match first.provenance().span() {
        Some(span) => diagnostic.with_secondary_label(span, "first imported here"),
        None => diagnostic,
    }
}

/// The `E0004` for a declaration `name` whose name the import `first`
/// adds: the declaration is the duplicate (decision
/// 0025-modules-imports-and-the-scheduler, §6).
pub(crate) fn declared_after_import(name: &Ident, first: &Ident) -> Diagnostic {
    duplicate(
        Diagnostic::error(format!(
            "the name `{}` is defined more than once",
            name.text()
        )),
        name,
        Some(first),
        "first imported here",
    )
}

/// The modules other than `except` with a written exported declaration
/// named `name`, in module-path order: the modules that the import help of
/// `E0005` and `E0006` names (decision
/// 0025-modules-imports-and-the-scheduler, §7, owner R9.7), `core`
/// included; in a single file only `core` (decision
/// 0033-core-library-and-prelude, §9).
pub(crate) fn exporters(db: &Database, name: &str, except: Option<ModuleId>) -> Vec<ModulePath> {
    let input = db.ast();
    // `core`'s exported declarations count, and in a single file only they
    // (decision 0033-core-library-and-prelude, §9).
    let single_file = db.tree().is_single_file();
    input
        .modules()
        .filter(|&module| !single_file || crate::library::is_core(input, module))
        .filter(|&module| Some(module) != except)
        .filter(|&module| {
            written_decl(input, module, name).is_some_and(|decl| is_exported(input, decl))
        })
        .filter_map(|module| input.module_path(module).cloned())
        .collect()
}

/// `diagnostic`, an `E0005` or `E0006` for the plain name `name` in the
/// module `module`, with the import help (decision
/// 0025-modules-imports-and-the-scheduler, §7, owner R9.7): the help to
/// import it from the one module that exports it, or a note that lists the
/// modules that do; and with the note that `name` is a module, if a
/// top-level module has that name. With the help or the note comes one
/// suggestion per exporting module, in module-path order, that inserts the
/// import into the file of `module` (decision 0028-ide-semantic-services,
/// §10).
pub(crate) fn with_import_help(
    db: &Database,
    diagnostic: Diagnostic,
    module: Option<ModuleId>,
    name: &str,
    what: &str,
) -> Diagnostic {
    let mut diagnostic = diagnostic;
    if db.tree().has_child(&ModulePath::empty(), name) {
        diagnostic = diagnostic.with_note(format!("`{name}` is a module, which is not {what}"));
    }
    let exporters = exporters(db, name, module);
    diagnostic = match exporters.as_slice() {
        [] => return diagnostic,
        [module] => diagnostic.with_help(format!("import it: `import {module}::{name};`")),
        modules => {
            let names: Vec<String> = modules.iter().map(|path| format!("`{path}`")).collect();
            diagnostic.with_note(format!("exported by {}", list(&names)))
        }
    };
    let file = module
        .and_then(|module| db.ast().module_path(module))
        .and_then(|path| {
            db.project()
                .modules()
                .iter()
                .find(|written| written.path() == path)
        });
    let Some(file) = file else {
        return diagnostic;
    };
    exporters
        .iter()
        .filter_map(|exporter| {
            crate::import_fix::import_suggestion(file.file(), file.text(), exporter, name)
        })
        .fold(diagnostic, Diagnostic::with_suggestion)
}

/// The items joined as in prose: `a`, `a and b`, `a, b and c`.
pub(crate) fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}
