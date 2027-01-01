//! The library side of the Backseat toolchain (decision 0033, §1, §11,
//! §12): the **embedded sources of `core`**, the core library mounted as
//! the module `core` of every program, and the **operator-set builder**,
//! which turns the stage-1 parses of a program's modules into the operator
//! set of each module.
//!
//! The crate depends only on `backseat-base`, `backseat-diagnostics` and
//! `backseat-syntax`, which its dependency test checks with `cargo tree`,
//! and never on LLVM, `backseat-sema` or `backseat-interpreter`, so the
//! formatter may use it. It reads no file and executes no code: `core`'s
//! text is embedded, and the callers pass the modules: the project loader of
//! `backseat-project`, the formatter (`backseat-fmt`, for `backseat fmt`)
//! and the syntax services of the language server (`backseat-ide`), which
//! keep the stage-1 parses of each project on its main loop.
//!
//! # The core library
//!
//! The compiler embeds `core`'s sources from the repository's directory
//! `library/core/` with `include_str!` and an explicit list of files,
//! [`FILES`]; in Milestone 4 `core` is the single file
//! `library/core/core.bs` ([`CORE_FILE`]): the built-in types, the
//! intrinsics, and the precedence groups and operators of the checked `I32`
//! arithmetic and the pipeline (`+`, `-`, `*`, prefix `-`, `|>`), whose
//! exported groups and operators form the prelude of operators of every
//! other module (decision 0033, §4). A test walks `library/core/` and
//! checks the list, and a second test runs the formatter's check on every
//! file (decision 0033, §1). `core`'s file has the reserved source name
//! [`CORE_SOURCE_NAME`], `<core>/core.bs`, and is added to a compilation's
//! source map after the program's own files ([`add_core`]), so their file
//! IDs do not change (§2, §13).
//!
//! ```
//! use backseat_base::SourceMap;
//!
//! let mut sources = SourceMap::new();
//! let file = backseat_library::add_core(&mut sources)?;
//! assert_eq!(sources.get(file).map(|file| file.name()), Some("<core>/core.bs"));
//! let parse = backseat_library::parse_core(file)?;
//! assert!(parse.diagnostics().is_empty());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # The builder
//!
//! [`build`] takes the structural parse ([`backseat_syntax::parse_structure`])
//! of every module of a [`Program`] and reads from it the prelude directive,
//! the imports, the operator and precedence declarations and the names of
//! the other top-level declarations. It returns, in [`OperatorSets`], one
//! [`OperatorEnvironment`] per module for the expression stage
//! ([`backseat_syntax::parse_expression_stage`]) and the builder's
//! diagnostics. [`build_with_core`] does the same for the modules of a
//! program without `core`, which it mounts from the embedded text.
//!
//! - **Groups** (decision 0032, §6): a precedence declaration declares a
//!   group in its module. Groups share the module's namespace with the
//!   functions, extern functions, classes and name imports: a second group
//!   of a name, or a group and another declaration or a name import of one
//!   name, is `E0004` (a name defined more than once), ``the name
//!   `Additive` is defined more than once``, on the later one ("declared
//!   again here", with "first declared here", "first defined here" or
//!   "first imported here"). Only the first group of a name counts.
//! - **Group references** (decision 0033, §11): a group named after
//!   `above` or `below`, or in an operator declaration, is found like a
//!   name: the module's own groups, the module's other declarations (which
//!   are no groups), its name imports, the prelude's groups, or a path from
//!   the root (`digits::Joining`, checked for `export` except in the own
//!   module). One that names nothing is `E0077` (an unknown precedence
//!   group), ``unknown precedence group `Additiv` ``, with the import help
//!   ``import it: `import digits::Joining;` `` and a suggested edit when
//!   exactly one other module exports a group of that name (a note lists
//!   several); one that names something else is ``` `Point` is not a
//!   precedence group ```, with "declared here". A name whose import fails
//!   (`E0065`–`E0067`, which sema reports) gets no `E0077`. A path to a
//!   group without `export` of another module is `E0067` (not exported).
//! - **The relation** (decision 0032, §7): the edges of every precedence
//!   declaration of the program (`A above B` is `A > B`, `A below C` is
//!   `C > A`) are added in module-path order of the declaring modules, then
//!   in source order. An edge that would close a cycle is `E0078` (a cycle
//!   among precedence groups), ``the precedence of `A` depends on itself``,
//!   on its reference ("closes the cycle here"), with a secondary label on
//!   every other edge of the cycle and the note ``cycle: B above A above
//!   B``; the edge is dropped. The relation is the transitive closure of
//!   the remaining edges, identical in every module.
//! - **Operators** (decision 0032, §5): one declaration per symbol and
//!   fixity per module; a second one is `E0004`, ``the infix operator `<>`
//!   is declared more than once in this module``. Declarations whose symbol
//!   or fixity the parser rejected (`E0076`, `E0023`) declare nothing. An
//!   operator's group and associativity are those of its declaration,
//!   resolved in the declaring module; an operator whose group reference
//!   fails stays active with an [error group](OperatorEnvironment::add_error_group).
//! - **Operator imports** (decision 0033, §10): `import digits::operator
//!   <>;` brings every exported fixity of `<>` of the module `digits`. A
//!   missing module or operator is `E0066` (``no module `digit` in this
//!   project``, ``no operator `<>` in module `digits` ``); a symbol declared
//!   only without `export` is `E0067`, ``the infix operator `<>` of module
//!   `digits` is not exported``, with "declared here without `export`"; in
//!   a single file, an import from a module other than `core` is `E0065`
//!   (an import in a single file). A failed import makes its symbol known
//!   but unresolved ([`OperatorEnvironment::add_known`]). Two imports that
//!   bring one symbol and fixity are `E0004`, ``the infix operator `<>` is
//!   imported more than once`` ("imported again here", "first imported
//!   here"), and a module's own declaration against an import is ``the
//!   infix operator `<>` is defined more than once`` ("declared again
//!   here", "first imported here").
//! - **Operator sets** (decision 0033, §11): for each symbol and fixity, the
//!   module's own declaration, else its explicit import, else the prelude
//!   (the exported operators of `core`, unless the module opts out with
//!   `prelude = false;`). The exporters of each symbol and fixity (other
//!   modules; in a single file only `core`) are recorded for the import
//!   help of `E0024` ([`OperatorEnvironment::add_exporter`]).
//!
//! Every diagnostic is reported once, in module-path order.

use std::collections::{BTreeMap, HashMap, VecDeque};

mod embedded;

pub use embedded::{
    CORE_FILE, CORE_MODULE, CORE_SOURCE_NAME, EmbeddedFile, FILES, add_core, core_text, parse_core,
};

use backseat_base::{FileId, ModulePath, Span, TextRange};
use backseat_diagnostics::{Diagnostic, Edit, Suggestion};
use backseat_syntax::cst::{OperatorDecl, PrecedenceDecl, QualifiedName, SourceFile};
use backseat_syntax::{
    Associativity, Fixity, GroupId, OperatorEnvironment, SyntaxToken, TextTooLargeError,
};

/// `E0004`: a name, an operator or an operator import defined more than
/// once.
const DUPLICATE_DEFINITION: &str = "E0004";
/// `E0065`: an import in a single file.
const IMPORT_IN_SINGLE_FILE: &str = "E0065";
/// `E0066`: a path that names no module or declaration.
const NO_SUCH_NAME: &str = "E0066";
/// `E0067`: an import of a declaration without `export`.
const NOT_EXPORTED: &str = "E0067";
/// `E0077`: an unknown precedence group.
const UNKNOWN_GROUP: &str = "E0077";
/// `E0078`: a cycle among precedence groups.
const GROUP_CYCLE: &str = "E0078";

/// One module of a program: its path, its file and the stage-1 parse of
/// its text.
#[derive(Debug)]
pub struct ModuleSource<'text> {
    /// The module's path; empty for a single file.
    path: ModulePath,
    /// The module's file.
    file: FileId,
    /// The text of the file.
    text: &'text str,
    /// The root of the structural CST of the file.
    syntax: SourceFile,
}

impl<'text> ModuleSource<'text> {
    /// The module `path` in the file `file` with the text `text`, whose
    /// structural parse has the root `syntax`.
    #[must_use]
    pub const fn new(path: ModulePath, file: FileId, text: &'text str, syntax: SourceFile) -> Self {
        Self {
            path,
            file,
            text,
            syntax,
        }
    }
}

/// How the program was given (decision 0025, §1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A project: a directory with `project.bs` and its modules.
    Project,
    /// A single source file, whose module has the empty path.
    SingleFile,
}

/// The modules of a program, for [`build`].
#[derive(Debug)]
pub struct Program<'text> {
    /// The modules, in any order.
    modules: Vec<ModuleSource<'text>>,
    /// How the program was given.
    mode: Mode,
    /// The index of the mounted `core` module in `modules`, if any: the
    /// source of the prelude.
    core: Option<usize>,
}

impl<'text> Program<'text> {
    /// The program of `modules`, given in `mode`, without `core`.
    #[must_use]
    pub const fn new(modules: Vec<ModuleSource<'text>>, mode: Mode) -> Self {
        Self {
            modules,
            mode,
            core: None,
        }
    }

    /// The program with the module at `index` of its modules as the mounted
    /// `core`, whose exported operators and groups form the prelude.
    #[must_use]
    pub const fn with_core(mut self, index: usize) -> Self {
        self.core = Some(index);
        self
    }
}

/// What [`build`] returns: the operator set of each module and the
/// builder's diagnostics.
#[derive(Debug)]
pub struct OperatorSets {
    /// The environment of each module, in the order of the program's
    /// modules.
    environments: Vec<OperatorEnvironment>,
    /// The diagnostics, in module-path order of the modules they concern.
    diagnostics: Vec<Diagnostic>,
}

impl OperatorSets {
    /// The operator environment of the module at `index` of the program's
    /// modules.
    #[must_use]
    pub fn environment(&self, index: usize) -> Option<&OperatorEnvironment> {
        self.environments.get(index)
    }

    /// The builder's diagnostics: `E0004`, `E0065`–`E0067`, `E0077` and
    /// `E0078`.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The environments, in the order of the program's modules, and the
    /// diagnostics.
    #[must_use]
    pub fn into_parts(self) -> (Vec<OperatorEnvironment>, Vec<Diagnostic>) {
        (self.environments, self.diagnostics)
    }
}

/// A precedence group of the program.
#[derive(Debug)]
struct Group {
    /// The index of the declaring module.
    module: usize,
    /// The group's name.
    name: String,
    /// The span of the name.
    span: Span,
    /// Whether the declaration is exported.
    exported: bool,
}

/// An operator declaration of the program that declares an operator.
#[derive(Debug)]
struct Operator {
    /// The index of the declaring module.
    module: usize,
    /// The symbol.
    symbol: String,
    /// The fixity.
    fixity: Fixity,
    /// The associativity.
    associativity: Associativity,
    /// The span of the symbol.
    span: Span,
    /// Whether the declaration is exported.
    exported: bool,
    /// The group reference.
    group: Option<QualifiedName>,
    /// Whether an earlier declaration of the module has the symbol and
    /// fixity (`E0004`).
    duplicate: bool,
}

/// A name import of a module: its path and the span of its last segment.
#[derive(Debug)]
struct NameImport {
    /// The segments of the path.
    segments: Vec<String>,
    /// The span of the last segment.
    span: Span,
}

/// A name in a module's namespace other than a group: a function, an
/// extern function or a class.
#[derive(Debug)]
struct Named {
    /// The span of the name.
    span: Span,
}

/// What a module declares, read from its structural parse.
#[derive(Debug, Default)]
struct ModuleFacts {
    /// Whether the module opts out of the prelude.
    opts_out: bool,
    /// The global indices of the module's groups that count (the first of
    /// each name), by name.
    groups: HashMap<String, usize>,
    /// The first function, extern function or class of each name.
    names: HashMap<String, Named>,
    /// The name imports, in source order.
    imports: Vec<NameImport>,
}

/// What a group reference names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Resolved {
    /// The group at the global index.
    Group(usize),
    /// Nothing usable; a diagnostic was reported or is reported elsewhere.
    Error,
}

/// The span of `token` in `file`.
fn span(file: FileId, token: &SyntaxToken) -> Span {
    Span::new(file, token.text_range())
}

/// The span of the node `node` in `file`, without its leading and trailing
/// trivia.
fn node_span(file: FileId, name: &QualifiedName) -> Span {
    let segments: Vec<SyntaxToken> = name.segments().collect();
    let range = match (segments.first(), segments.last()) {
        (Some(first), Some(last)) => {
            TextRange::new(first.text_range().start(), last.text_range().end())
        }
        _ => TextRange::empty(0.into()),
    };
    Span::new(file, range)
}

/// The fixity's word in messages.
const fn fixity_name(fixity: Fixity) -> &'static str {
    match fixity {
        Fixity::Infix => "infix",
        Fixity::Prefix => "prefix",
    }
}

/// The items joined as in prose: `a`, `a and b`, `a, b and c`.
fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The builder's state while it builds the operator sets of a program.
struct Builder<'program, 'text> {
    /// The program.
    program: &'program Program<'text>,
    /// The module indices in module-path order.
    order: Vec<usize>,
    /// The module index of each module path.
    paths: HashMap<&'program ModulePath, usize>,
    /// What each module declares.
    facts: Vec<ModuleFacts>,
    /// The groups of the program, in module-path order, then source order.
    groups: Vec<Group>,
    /// The operators of the program, in module-path order, then source
    /// order.
    operators: Vec<Operator>,
    /// The diagnostics.
    diagnostics: Vec<Diagnostic>,
}

/// Builds the operator set of every module of `program` (decision 0033,
/// §11). See the [crate documentation](crate).
#[must_use]
pub fn build(program: &Program<'_>) -> OperatorSets {
    let mut order: Vec<usize> = (0..program.modules.len()).collect();
    order.sort_by(|&a, &b| {
        let path = |index: usize| program.modules.get(index).map(|module| &module.path);
        path(a).cmp(&path(b))
    });
    let paths = program
        .modules
        .iter()
        .enumerate()
        .map(|(index, module)| (&module.path, index))
        .collect();
    let mut builder = Builder {
        program,
        facts: program
            .modules
            .iter()
            .map(|_| ModuleFacts::default())
            .collect(),
        order,
        paths,
        groups: Vec::new(),
        operators: Vec::new(),
        diagnostics: Vec::new(),
    };
    builder.collect();
    let edges = builder.relation();
    let groups = builder.operator_groups();
    let environments = builder.environments(&edges, &groups);
    OperatorSets {
        environments,
        diagnostics: builder.diagnostics,
    }
}

/// Builds the operator set of every module of `modules`, a program given in
/// `mode`, with the embedded `core` mounted in the file `core`.
///
/// `core` is the module `core` (decision 0033, §2, §11): its exported
/// operators and groups form the prelude, and operator imports from `core`
/// resolve against it, also in a single file.
///
/// This is [`build`] for callers that have only the program's own modules:
/// the formatter and the language server's syntax services, which need the
/// environments and not `core`'s. The result has one environment per module
/// of `modules`, in their order, and the builder's diagnostics, those about
/// `core` included. The file `core` is only used for spans; it must differ
/// from the files of `modules`.
///
/// # Errors
///
/// Never in practice: parsing `core`'s embedded text fails only for a text
/// longer than `u32::MAX` bytes.
pub fn build_with_core(
    mut modules: Vec<ModuleSource<'_>>,
    mode: Mode,
    core: FileId,
) -> Result<OperatorSets, TextTooLargeError> {
    let structure = backseat_syntax::parse_structure(core, core_text())?;
    let count = modules.len();
    modules.push(ModuleSource::new(
        ModulePath::new([CORE_MODULE]),
        core,
        core_text(),
        structure.source_file(),
    ));
    let mut sets = build(&Program::new(modules, mode).with_core(count));
    sets.environments.truncate(count);
    Ok(sets)
}

impl<'text> Builder<'_, 'text> {
    /// The module at `index`.
    fn module(&self, index: usize) -> Option<&ModuleSource<'text>> {
        self.program.modules.get(index)
    }

    /// Whether the module at `index` may name the module `path` in an
    /// import or a path: always in a project, only `core` in a single file.
    fn reachable(&self, path: &ModulePath) -> Option<usize> {
        let index = self.paths.get(path).copied()?;
        match self.program.mode {
            Mode::Project => Some(index),
            Mode::SingleFile => (self.program.core == Some(index)).then_some(index),
        }
    }

    /// Reads the declarations of every module and reports the duplicate
    /// groups and operators.
    fn collect(&mut self) {
        for position in 0..self.order.len() {
            let Some(&index) = self.order.get(position) else {
                continue;
            };
            let Some(module) = self.module(index) else {
                continue;
            };
            let file = module.file;
            let source = module.syntax.clone();
            let mut facts = ModuleFacts {
                opts_out: source
                    .prelude_directive()
                    .is_some_and(|directive| directive.opts_out()),
                ..ModuleFacts::default()
            };
            for import in source.imports() {
                if import.operator().is_some() || import.semicolon().is_none() {
                    continue;
                }
                let tokens: Vec<SyntaxToken> = import.segments().collect();
                if let Some(last) = tokens.last() {
                    facts.imports.push(NameImport {
                        segments: tokens.iter().map(|token| token.text().to_owned()).collect(),
                        span: span(file, last),
                    });
                }
            }
            self.namespace(index, file, &source, &mut facts);
            let mut declared: HashMap<(String, Fixity), Span> = HashMap::new();
            for decl in source.operator_decls() {
                let Some(operator) = operator_of(index, file, &decl) else {
                    continue;
                };
                let key = (operator.symbol.clone(), operator.fixity);
                let duplicate = if let Some(&earlier) = declared.get(&key) {
                    self.diagnostics.push(
                        Diagnostic::error(format!(
                            "the {} operator `{}` is declared more than once in this module",
                            fixity_name(operator.fixity),
                            operator.symbol
                        ))
                        .with_code(DUPLICATE_DEFINITION)
                        .with_primary_label_message(operator.span, "declared again here")
                        .with_secondary_label(earlier, "first declared here"),
                    );
                    true
                } else {
                    declared.insert(key, operator.span);
                    false
                };
                self.operators.push(Operator {
                    duplicate,
                    ..operator
                });
            }
            if let Some(slot) = self.facts.get_mut(index) {
                *slot = facts;
            }
        }
    }

    /// Adds the groups and the other names of the module at `index` in
    /// `file`, whose CST is `source`, to `facts` and the program's groups,
    /// and reports the names defined more than once that involve a group.
    fn namespace(
        &mut self,
        index: usize,
        file: FileId,
        source: &SourceFile,
        facts: &mut ModuleFacts,
    ) {
        // The names of the namespace in source order, with the group
        // declaration of a group.
        let mut entries: Vec<(SyntaxToken, Option<PrecedenceDecl>)> = Vec::new();
        entries.extend(
            source
                .functions()
                .filter_map(|f| f.name())
                .map(|n| (n, None)),
        );
        entries.extend(
            source
                .extern_decls()
                .filter_map(|f| f.name())
                .map(|n| (n, None)),
        );
        entries.extend(source.classes().filter_map(|c| c.name()).map(|n| (n, None)));
        for decl in source.precedence_decls() {
            if let Some(name) = decl.name() {
                entries.push((name, Some(decl)));
            }
        }
        entries.sort_by_key(|(name, _)| name.text_range().start());
        let mut first: HashMap<String, (Span, bool)> = HashMap::new();
        for (name, decl) in entries {
            let text = name.text().to_owned();
            let here = span(file, &name);
            let is_group = decl.is_some();
            let import = facts
                .imports
                .iter()
                .find(|import| import.segments.last().is_some_and(|last| *last == text));
            if is_group && let Some(import) = import {
                self.diagnostics.push(duplicate_name(
                    &text,
                    here,
                    import.span,
                    "first imported here",
                ));
            } else if let Some(&(earlier, earlier_group)) = first.get(&text) {
                if is_group || earlier_group {
                    let label = if earlier_group {
                        "first declared here"
                    } else {
                        "first defined here"
                    };
                    self.diagnostics
                        .push(duplicate_name(&text, here, earlier, label));
                }
            } else {
                first.insert(text.clone(), (here, is_group));
            }
            match decl {
                Some(decl) => {
                    if !facts.groups.contains_key(&text) {
                        facts.groups.insert(text.clone(), self.groups.len());
                        self.groups.push(Group {
                            module: index,
                            name: text,
                            span: here,
                            exported: decl.export_kw().is_some(),
                        });
                    }
                }
                None => {
                    facts.names.entry(text).or_insert(Named { span: here });
                }
            }
        }
    }

    /// Resolves the group reference `reference` of the module at `module`
    /// and reports `E0067` and `E0077` for it.
    fn resolve(&mut self, module: usize, reference: &QualifiedName) -> Resolved {
        let Some(source) = self.module(module) else {
            return Resolved::Error;
        };
        let file = source.file;
        let segments: Vec<String> = reference
            .segments()
            .map(|token| token.text().to_owned())
            .collect();
        let text = reference.text();
        let at = node_span(file, reference);
        if text.ends_with("::") || segments.is_empty() {
            // The parser reported the incomplete path.
            return Resolved::Error;
        }
        if let [name] = segments.as_slice() {
            return self.resolve_name(module, name, at);
        }
        let (name, path) = match segments.split_last() {
            Some((name, path)) => (name.clone(), ModulePath::new(path.iter().cloned())),
            None => return Resolved::Error,
        };
        let target = self.reachable(&path);
        let group = target.and_then(|target| {
            self.facts
                .get(target)
                .and_then(|facts| facts.groups.get(&name))
                .copied()
        });
        if let Some(group) = group {
            let Some(info) = self.groups.get(group) else {
                return Resolved::Error;
            };
            if info.exported || info.module == module {
                return Resolved::Group(group);
            }
            let declared = info.span;
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "the precedence group `{name}` of module `{path}` is not exported"
                ))
                .with_code(NOT_EXPORTED)
                .with_primary_label_message(at, "not exported")
                .with_secondary_label(declared, "declared here without `export`")
                .with_help("add `export` to its declaration"),
            );
            return Resolved::Error;
        }
        let other = target.and_then(|target| {
            self.facts
                .get(target)
                .and_then(|facts| facts.names.get(&name))
                .map(|named| named.span)
        });
        self.diagnostics.push(other.map_or_else(
            || unknown_group(&text, at),
            |declared| not_a_group(&text, at, declared),
        ));
        Resolved::Error
    }

    /// Resolves the plain group name `name` at `at` in the module at
    /// `module`.
    fn resolve_name(&mut self, module: usize, name: &str, at: Span) -> Resolved {
        let Some(facts) = self.facts.get(module) else {
            return Resolved::Error;
        };
        if let Some(&group) = facts.groups.get(name) {
            return Resolved::Group(group);
        }
        if let Some(named) = facts.names.get(name) {
            let diagnostic = not_a_group(name, at, named.span);
            self.diagnostics.push(diagnostic);
            return Resolved::Error;
        }
        if let Some(import) = facts
            .imports
            .iter()
            .find(|import| import.segments.last().is_some_and(|last| last == name))
        {
            let path = ModulePath::new(
                import
                    .segments
                    .iter()
                    .take(import.segments.len().saturating_sub(1))
                    .cloned(),
            );
            let target = self
                .reachable(&path)
                .and_then(|target| self.facts.get(target));
            if let Some(target) = target {
                if let Some(&group) = target.groups.get(name) {
                    let usable = self
                        .groups
                        .get(group)
                        .is_some_and(|info| info.exported || info.module == module);
                    // A group without `export` is the import's `E0067`,
                    // which sema reports.
                    return if usable {
                        Resolved::Group(group)
                    } else {
                        Resolved::Error
                    };
                }
                if let Some(named) = target.names.get(name) {
                    let diagnostic = not_a_group(name, at, named.span);
                    self.diagnostics.push(diagnostic);
                }
            }
            // A failed import is reported by sema.
            return Resolved::Error;
        }
        if let Some(group) = self.prelude_group(module, name) {
            return Resolved::Group(group);
        }
        let diagnostic = self.with_group_help(unknown_group(name, at), module, name);
        self.diagnostics.push(diagnostic);
        Resolved::Error
    }

    /// The exported group `name` of the prelude of the module at `module`,
    /// if it has a prelude.
    fn prelude_group(&self, module: usize, name: &str) -> Option<usize> {
        let core = self.program.core?;
        if core == module || self.facts.get(module)?.opts_out {
            return None;
        }
        let group = *self.facts.get(core)?.groups.get(name)?;
        self.groups
            .get(group)
            .is_some_and(|info| info.exported)
            .then_some(group)
    }

    /// `diagnostic`, an `E0077` for `name` in the module at `module`, with
    /// the import help: the modules other than `module` that export a group
    /// named `name` (in a single file only `core`).
    fn with_group_help(&self, diagnostic: Diagnostic, module: usize, name: &str) -> Diagnostic {
        let exporters: Vec<&ModulePath> = self
            .order
            .iter()
            .filter(|&&index| index != module)
            .filter(|&&index| {
                self.program.mode == Mode::Project || self.program.core == Some(index)
            })
            .filter(|&&index| {
                self.facts
                    .get(index)
                    .and_then(|facts| facts.groups.get(name))
                    .and_then(|&group| self.groups.get(group))
                    .is_some_and(|group| group.exported)
            })
            .filter_map(|&index| self.module(index).map(|module| &module.path))
            .collect();
        let diagnostic = match exporters.as_slice() {
            [] => return diagnostic,
            [path] => diagnostic.with_help(format!("import it: `import {path}::{name};`")),
            paths => {
                let names: Vec<String> = paths.iter().map(|path| format!("`{path}`")).collect();
                diagnostic.with_note(format!("exported by {}", list(&names)))
            }
        };
        let Some(source) = self.module(module) else {
            return diagnostic;
        };
        exporters.iter().fold(diagnostic, |diagnostic, path| {
            let segments: Vec<&str> = path
                .segments()
                .iter()
                .map(String::as_str)
                .chain([name])
                .collect();
            match backseat_syntax::import_insertion(source.file, source.text, &segments) {
                Some((offset, inserted)) => diagnostic.with_suggestion(Suggestion::new(
                    format!("import `{name}` from `{path}`"),
                    Edit::new(Span::new(source.file, TextRange::empty(offset)), inserted),
                )),
                None => diagnostic,
            }
        })
    }

    /// Resolves the references of every precedence declaration and builds
    /// the relation: the accepted edges `(higher, lower)` in the order they
    /// were added. Reports `E0077` and `E0078`.
    fn relation(&mut self) -> Vec<(usize, usize)> {
        let mut edges: Vec<(usize, usize, Span)> = Vec::new();
        for position in 0..self.order.len() {
            let Some(&index) = self.order.get(position) else {
                continue;
            };
            let Some(module) = self.module(index) else {
                continue;
            };
            let file = module.file;
            for decl in module.syntax.precedence_decls() {
                let declared = decl.name().and_then(|name| {
                    let group = *self.facts.get(index)?.groups.get(name.text())?;
                    // Only the first group of a name has edges.
                    let first = self.groups.get(group)?.span == span(file, &name);
                    first.then_some(group)
                });
                for relation in decl.relations() {
                    let above = relation.is_above();
                    for reference in relation.groups() {
                        let resolved = self.resolve(index, &reference);
                        let (Some(declared), Resolved::Group(other)) = (declared, resolved) else {
                            continue;
                        };
                        let (higher, lower) = if above {
                            (declared, other)
                        } else {
                            (other, declared)
                        };
                        let at = node_span(file, &reference);
                        if let Some(diagnostic) = self.cycle(&edges, higher, lower, at, &reference)
                        {
                            self.diagnostics.push(diagnostic);
                        } else {
                            edges.push((higher, lower, at));
                        }
                    }
                }
            }
        }
        edges
            .into_iter()
            .map(|(higher, lower, _)| (higher, lower))
            .collect()
    }

    /// The `E0078` for the edge `higher > lower` written at `at` (the
    /// reference `reference`) if it would close a cycle with the accepted
    /// `edges`: a path from `lower` down to `higher`.
    fn cycle(
        &self,
        edges: &[(usize, usize, Span)],
        higher: usize,
        lower: usize,
        at: Span,
        reference: &QualifiedName,
    ) -> Option<Diagnostic> {
        let path = if higher == lower {
            Vec::new()
        } else {
            path_between(edges, lower, higher)?
        };
        let name = |group: usize| {
            self.groups
                .get(group)
                .map_or_else(String::new, |group| group.name.clone())
        };
        let mut cycle = vec![name(higher), name(lower)];
        let mut diagnostic = Diagnostic::error(format!(
            "the precedence of `{}` depends on itself",
            reference.text()
        ))
        .with_code(GROUP_CYCLE)
        .with_primary_label_message(at, "closes the cycle here");
        for &edge in &path {
            if let Some(&(_, below, span)) = edges.get(edge) {
                cycle.push(name(below));
                diagnostic = diagnostic.with_secondary_label(span, "part of the cycle");
            }
        }
        Some(diagnostic.with_note(format!("cycle: {}", cycle.join(" above "))))
    }

    /// Resolves the group of every operator declaration: the global group,
    /// or `None` for an error group, with its printable name.
    fn operator_groups(&mut self) -> Vec<(Option<usize>, String)> {
        let mut groups = Vec::new();
        for operator in 0..self.operators.len() {
            let Some((module, reference)) = self
                .operators
                .get(operator)
                .map(|operator| (operator.module, operator.group.clone()))
            else {
                continue;
            };
            let Some(reference) = reference else {
                groups.push((None, String::from("?")));
                continue;
            };
            let resolved = self.resolve(module, &reference);
            groups.push(match resolved {
                Resolved::Group(group) => (Some(group), reference.text()),
                Resolved::Error => (None, reference.text()),
            });
        }
        groups
    }

    /// The operator environment of every module, from the relation `edges`
    /// and the operators' `groups`. Reports the diagnostics of the
    /// operator imports.
    fn environments(
        &mut self,
        edges: &[(usize, usize)],
        groups: &[(Option<usize>, String)],
    ) -> Vec<OperatorEnvironment> {
        let mut environments: Vec<OperatorEnvironment> = self
            .program
            .modules
            .iter()
            .map(|_| OperatorEnvironment::new())
            .collect();
        for position in 0..self.order.len() {
            let Some(&index) = self.order.get(position) else {
                continue;
            };
            let environment = self.environment(index, edges, groups);
            if let Some(slot) = environments.get_mut(index) {
                *slot = environment;
            }
        }
        environments
    }

    /// The operator environment of the module at `module`.
    fn environment(
        &mut self,
        module: usize,
        edges: &[(usize, usize)],
        groups: &[(Option<usize>, String)],
    ) -> OperatorEnvironment {
        let mut environment = OperatorEnvironment::new();
        let ids: Vec<GroupId> = self
            .groups
            .iter()
            .map(|group| environment.add_group(group.name.clone()))
            .collect();
        for &(higher, lower) in edges {
            if let (Some(&higher), Some(&lower)) = (ids.get(higher), ids.get(lower)) {
                // The edges are acyclic: no error.
                let _ = environment.add_relation(higher, lower);
            }
        }
        // The active operator of each symbol and fixity, lowest source
        // first.
        let mut active: BTreeMap<(String, Fixity), usize> = BTreeMap::new();
        if let Some(core) = self.program.core
            && core != module
            && !self.facts.get(module).is_some_and(|facts| facts.opts_out)
        {
            for (operator, info) in self.operators.iter().enumerate() {
                if info.module == core && info.exported && !info.duplicate {
                    active.insert((info.symbol.clone(), info.fixity), operator);
                }
            }
        }
        for (key, operator) in self.imported(module, &mut environment) {
            active.insert(key, operator);
        }
        for (operator, info) in self.operators.iter().enumerate() {
            if info.module == module && !info.duplicate {
                active.insert((info.symbol.clone(), info.fixity), operator);
            }
        }
        for ((symbol, fixity), operator) in active {
            let (Some(info), Some((group, name))) =
                (self.operators.get(operator), groups.get(operator))
            else {
                continue;
            };
            let group = match group.and_then(|group| ids.get(group)) {
                Some(&group) => group,
                None => environment.add_error_group(name.clone()),
            };
            match fixity {
                Fixity::Infix => environment.add_infix(symbol, group, info.associativity),
                Fixity::Prefix => environment.add_prefix(symbol, group),
            }
        }
        for info in &self.operators {
            if info.module == module || !info.exported || info.duplicate {
                continue;
            }
            let reachable =
                self.program.mode == Mode::Project || self.program.core == Some(info.module);
            if let (true, Some(declaring)) = (reachable, self.module(info.module)) {
                environment.add_exporter(
                    info.symbol.clone(),
                    info.fixity,
                    declaring.path.to_string(),
                );
            }
        }
        environment
    }

    /// The operators that the operator imports of the module at `module`
    /// bring, by symbol and fixity. Reports their diagnostics and makes the
    /// symbols of failed imports known in `environment`.
    fn imported(
        &mut self,
        module: usize,
        environment: &mut OperatorEnvironment,
    ) -> Vec<((String, Fixity), usize)> {
        let Some(source) = self.module(module) else {
            return Vec::new();
        };
        let file = source.file;
        let syntax = source.syntax.clone();
        let mut brought: Vec<((String, Fixity), usize)> = Vec::new();
        // The first import of each symbol and fixity.
        let mut first: HashMap<(String, Fixity), Span> = HashMap::new();
        for import in syntax.imports() {
            let Some(operator) = import.operator() else {
                continue;
            };
            let Some(symbol_node) = operator.symbol() else {
                continue;
            };
            let Some(symbol) = symbol_node.valid() else {
                // `E0076`, which the parser reported.
                continue;
            };
            if import.semicolon().is_none() {
                continue;
            }
            let at = Span::new(file, symbol_node_range(&symbol_node));
            let segments: Vec<SyntaxToken> = import.segments().collect();
            let path = ModulePath::new(segments.iter().map(|token| token.text().to_owned()));
            match self.import_target(module, &segments, &path, &symbol, at, &import) {
                Ok(operators) => {
                    for operator in operators {
                        let Some(info) = self.operators.get(operator) else {
                            continue;
                        };
                        let key = (info.symbol.clone(), info.fixity);
                        if let Some(&earlier) = first.get(&key) {
                            self.diagnostics.push(
                                Diagnostic::error(format!(
                                    "the {} operator `{}` is imported more than once",
                                    fixity_name(key.1),
                                    key.0
                                ))
                                .with_code(DUPLICATE_DEFINITION)
                                .with_primary_label_message(at, "imported again here")
                                .with_secondary_label(earlier, "first imported here"),
                            );
                            continue;
                        }
                        // The module's own declaration conflicts with the
                        // import, which comes first.
                        let own = self.operators.iter().find(|own| {
                            own.module == module
                                && !own.duplicate
                                && own.symbol == key.0
                                && own.fixity == key.1
                        });
                        if let Some(own) = own {
                            self.diagnostics.push(
                                Diagnostic::error(format!(
                                    "the {} operator `{}` is defined more than once",
                                    fixity_name(key.1),
                                    key.0
                                ))
                                .with_code(DUPLICATE_DEFINITION)
                                .with_primary_label_message(own.span, "declared again here")
                                .with_secondary_label(at, "first imported here"),
                            );
                        }
                        first.insert(key.clone(), at);
                        brought.push((key, operator));
                    }
                }
                Err(diagnostic) => {
                    self.diagnostics.push(diagnostic);
                    environment.add_known(symbol);
                }
            }
        }
        brought
    }

    /// The exported operators of `symbol` that the operator import
    /// `import`, whose module path is `path` (written as `segments`) and
    /// whose symbol is at `at`, of the module at `module` brings, or its
    /// diagnostic: `E0065`, `E0066` or `E0067`.
    #[expect(
        clippy::result_large_err,
        reason = "the diagnostic is pushed right away; boxing it gains nothing"
    )]
    fn import_target(
        &self,
        module: usize,
        segments: &[SyntaxToken],
        path: &ModulePath,
        symbol: &str,
        at: Span,
        import: &backseat_syntax::cst::ImportDecl,
    ) -> Result<Vec<usize>, Diagnostic> {
        let Some(source) = self.module(module) else {
            return Ok(Vec::new());
        };
        let file = source.file;
        let is_core = self
            .program
            .core
            .and_then(|core| self.module(core))
            .is_some_and(|core| core.path == *path);
        if self.program.mode == Mode::SingleFile && !is_core {
            let whole = match (import.import_kw(), import.semicolon()) {
                (Some(first), Some(last)) => Span::new(
                    file,
                    TextRange::new(first.text_range().start(), last.text_range().end()),
                ),
                _ => at,
            };
            return Err(Diagnostic::error("imports are not available in a single file")
                .with_code(IMPORT_IN_SINGLE_FILE)
                .with_primary_label_message(whole, "an import in a single file")
                .with_note(
                    "a single source file is compiled on its own; a project is a directory with \
                     `project.bs` and its modules in `src/`",
                ));
        }
        let Some(&target) = self.paths.get(path) else {
            // The first segment whose prefix names no module.
            let mut prefix = ModulePath::empty();
            for token in segments {
                prefix = prefix.child(token.text());
                let exists = self
                    .paths
                    .keys()
                    .any(|known| known.segments().starts_with(prefix.segments()));
                if !exists {
                    return Err(
                        Diagnostic::error(format!("no module `{prefix}` in this project"))
                            .with_code(NO_SUCH_NAME)
                            .with_primary_label_message(span(file, token), "no such module"),
                    );
                }
            }
            return Err(no_operator(symbol, path, at));
        };
        let declared: Vec<usize> = self
            .operators
            .iter()
            .enumerate()
            .filter(|(_, info)| info.module == target && !info.duplicate && info.symbol == symbol)
            .map(|(operator, _)| operator)
            .collect();
        let exported: Vec<usize> = declared
            .iter()
            .copied()
            .filter(|&operator| {
                self.operators
                    .get(operator)
                    .is_some_and(|info| info.exported || target == module)
            })
            .collect();
        match (declared.first(), exported.is_empty()) {
            (None, _) => Err(no_operator(symbol, path, at)),
            (Some(&private), true) => {
                let Some(info) = self.operators.get(private) else {
                    return Err(no_operator(symbol, path, at));
                };
                Err(Diagnostic::error(format!(
                    "the {} operator `{symbol}` of module `{path}` is not exported",
                    fixity_name(info.fixity)
                ))
                .with_code(NOT_EXPORTED)
                .with_primary_label_message(at, "not exported")
                .with_secondary_label(info.span, "declared here without `export`")
                .with_help("add `export` to its declaration"))
            }
            (Some(_), false) => Ok(exported),
        }
    }
}

/// The range of the symbol `symbol`, without trivia.
fn symbol_node_range(symbol: &backseat_syntax::cst::OperatorSymbol) -> TextRange {
    use backseat_syntax::cst::AstNode as _;
    symbol.syntax().text_range()
}

/// The operator that the declaration `decl` of the module at `module` in
/// `file` declares, if it declares one: a valid symbol and fixity.
fn operator_of(module: usize, file: FileId, decl: &OperatorDecl) -> Option<Operator> {
    let fixity = decl.fixity()?;
    let symbol = decl.symbol()?;
    let text = symbol.valid()?;
    Some(Operator {
        module,
        symbol: text,
        fixity,
        associativity: decl.associativity(),
        span: Span::new(file, symbol_node_range(&symbol)),
        exported: decl.export_kw().is_some(),
        group: decl.group(),
        duplicate: false,
    })
}

/// The `E0004` for the name `name` at `here`, which the namespace already
/// has at `first`, labeled `label`.
fn duplicate_name(name: &str, here: Span, first: Span, label: &str) -> Diagnostic {
    Diagnostic::error(format!("the name `{name}` is defined more than once"))
        .with_code(DUPLICATE_DEFINITION)
        .with_primary_label_message(here, "declared again here")
        .with_secondary_label(first, label)
        .with_help("rename one of them")
}

/// The `E0077` for the reference `text` at `at`, which names nothing.
fn unknown_group(text: &str, at: Span) -> Diagnostic {
    Diagnostic::error(format!("unknown precedence group `{text}`"))
        .with_code(UNKNOWN_GROUP)
        .with_primary_label_message(at, "no precedence group of this name")
}

/// The `E0077` for the reference `text` at `at`, which names the
/// declaration at `declared`, which is no group.
fn not_a_group(text: &str, at: Span, declared: Span) -> Diagnostic {
    Diagnostic::error(format!("`{text}` is not a precedence group"))
        .with_code(UNKNOWN_GROUP)
        .with_primary_label_message(at, "not a precedence group")
        .with_secondary_label(declared, "declared here")
}

/// The `E0066` for an operator import of `symbol` at `at` from the module
/// `path`, which declares no such operator.
fn no_operator(symbol: &str, path: &ModulePath, at: Span) -> Diagnostic {
    Diagnostic::error(format!("no operator `{symbol}` in module `{path}`"))
        .with_code(NO_SUCH_NAME)
        .with_primary_label_message(at, "no such operator")
}

/// The indices into `edges` (higher, lower, span) of a path of edges from
/// `from` down to `to`, the shortest in the order of the edges, or `None`
/// if `to` is not below `from`.
fn path_between(edges: &[(usize, usize, Span)], from: usize, to: usize) -> Option<Vec<usize>> {
    // The edge by which each group was first reached.
    let mut reached: HashMap<usize, Option<usize>> = HashMap::new();
    reached.insert(from, None);
    let mut queue = VecDeque::from([from]);
    while let Some(group) = queue.pop_front() {
        if group == to {
            let mut path = Vec::new();
            let mut at = to;
            while let Some(Some(edge)) = reached.get(&at).copied() {
                path.push(edge);
                at = edges.get(edge).map_or(from, |&(higher, _, _)| higher);
            }
            path.reverse();
            return Some(path);
        }
        for (index, &(higher, lower, _)) in edges.iter().enumerate() {
            if higher == group && !reached.contains_key(&lower) {
                reached.insert(lower, Some(index));
                queue.push_back(lower);
            }
        }
    }
    None
}
