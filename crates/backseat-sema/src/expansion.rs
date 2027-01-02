//! The expansion of operator uses (decision 0034): the operator that a use
//! names, the transformer that its declaration references, the runs of the
//! transformers and the expansions they produce.
//!
//! # Uses and declarations
//!
//! An operator use ([`Expr::Operator`]) names the declaration that the
//! operator set of its **insertion site** activated for its symbol and
//! fixity (decision 0034, §4): the module of the use, or for a use in the
//! output of an expansion, the insertion site of the outer use. The
//! declaration is found as the builder of `backseat-library` finds it: the
//! module's own declaration, then an operator import, then the prelude
//! (`core`'s exported operators) unless the module opts out of it.
//!
//! # The transformer reference
//!
//! The transformer of a declaration is the function that its name or path
//! resolves to in the declaring module (§1): a function of the module by
//! its plain name, an imported function, a module path, or a static
//! function of a class. The reference is checked once per declaration after
//! construction ([`reference_diagnostics`]): a reference that does not
//! resolve is `E0005` (an undeclared name), `E0066` (a path that names no
//! module or declaration), `E0067` (a declaration that is not exported) or
//! `E0068` (an ambiguous first segment); anything but a written function
//! with the signature `(TokenSequence, TokenSequence) ~> TokenSequence`
//! (infix) or `(TokenSequence) ~> TokenSequence` (prefix) is `E0084` (not a
//! transformer). In `core`, every failure is `E0034` (an internal compiler
//! error). The uses of an operator whose reference fails, or whose
//! transformer has errors, are error nodes without diagnostics of their
//! own (§2).
//!
//! # Expansion
//!
//! A use is expanded when semantic analysis checks the root expression
//! that holds it ([`ensure_expanded`], §4): before the root's types are
//! inferred, each **outermost use** of the root (a use in written or
//! injected code) is expanded with the uses in its output, outside-in. The
//! expansion of an outermost use is a derived result with a dependency
//! record (§8): it is reused while valid, and an event that discards what a
//! run read discards it and the results that read it; the whole tree of the
//! use is then expanded again, so the steps counted never depend on reuse.
//!
//! Expanding a use passes the tokens of each operand, wrapped in an
//! invisible group, to a run of the transformer (§3, §5); parses the
//! returned sequence as one expression with the operator set of the
//! insertion site (§4); lowers it into the program store as a detached
//! subtree with [`Provenance::Expanded`] and links it from the use (§8, §10).
//! The link is no edit: the store advances its internal revision without an
//! event, so that the tables of the next revision see the expansion. After
//! construction, every remaining use is expanded once ([`expand_all`]),
//! before the program is finished, so that the constructed program holds
//! every expansion.
//!
//! All runs of an outermost use share one step budget of the execution
//! policy's `max_steps` (`E0042`, the step budget exceeded), to which each
//! token of a run's output that is not whitespace or a comment is charged
//! as 100 steps (§6 as amended, [`STEPS_PER_OUTPUT_TOKEN`]); each run has
//! its own call-depth limit (`E0043`); more than 256 levels of expansion are
//! `E0025` (an expression nested too deeply) (§6). A run is granted no
//! capability (`E0045`, a capability not granted, with the note
//! ``transformers are granted nothing``), cannot inject (`E0049`) and cannot
//! call extern functions (`E0050`); it is one level of nesting of
//! evaluations (`E0044`). The uses of a tree expand level by level: all
//! uses of one level run before those of the next, so an output that
//! multiplies its uses exhausts the shared budget before the depth limit,
//! and a limit ends the whole tree. A failed expansion leaves the use
//! without a link: an error node with the error type, without cascades.
//!
//! # Requests
//!
//! During construction, a run is a request into the module that declares
//! the transformer (§7), made by the unit on the active stack (the check of
//! a body or of a compile-time block): a cycle of modules is `E0041`
//! reported by the scheduler. An expansion whose transformer is being
//! built, or whose transformer's build needs the expansion itself, is
//! `E0041` too (an evaluation that depends on its own result). A canceled
//! run memoizes nothing and cancels the construction.
//!
//! # Labels
//!
//! A diagnostic of a failed run has its primary label on the use's operator
//! token, ``while expanding this use of `<>` ``, followed by the labels of
//! the failure (§11). A diagnostic whose primary label lies in expanded code
//! gets "expanded from this use of `<>`" on the operator token of each
//! level, innermost first, and "operator declared here" on the symbol of
//! each distinct declaration ([`label_expanded`]). Every use of one
//! operator expands to nodes with the same spans, so the span of an
//! expanded node carries its use as a tag ([`Span::tag`]), by which a
//! diagnostic is traced to the expansion that its label comes from, in
//! whichever run or check it was made; the failure of a transformer, hook
//! or attribute run that lies in expanded code gets its labels before it
//! becomes a secondary label ([`label_by_tag`]). A label that would point
//! into the literal of one of `core`'s transformers moves to the use as
//! written, and a syntax error in `core`'s output is `E0034` (an internal
//! compiler error) labeled the same way: on the use, ``in the expansion of
//! this use of `<>` ``, with the expansion labels.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::OnceLock;

use backseat_ast::{
    Ast, Expr, ExprId, FunctionId, Ident, ImportId, ModuleId, NodeId, OperandToken, OperatorId,
    Provenance, Referent,
};
use backseat_base::{ModulePath, Span};
use backseat_diagnostics::{Diagnostic, PrimaryLabel};
use backseat_syntax::{Fixity, Fragment, OperatorEnvironment, SyntaxKind, TokenOrigin};

use crate::database::{Database, Definition};
use crate::evaluation::TransformerRun;
use crate::resolve::with_primary;
use crate::tokens::{Sequence, SequenceToken};
use crate::tracking::{Computed, Memo};
use crate::ty::Type;
use crate::walk::{ExprWalk, WalkEvent};

/// The largest number of levels of expansion (decision 0034, §6).
pub(crate) const MAX_EXPANSION_DEPTH: usize = 256;

/// Code of the diagnostic for an expansion nested too deeply.
const NESTED_TOO_DEEPLY: &str = "E0025";
/// Code of the diagnostic for an evaluation that depends on its own result.
const EVALUATION_CYCLE: &str = "E0041";
/// Code of the diagnostic for a denied capability.
const CAPABILITY_DENIED: &str = "E0045";
/// Code of the diagnostic for an exhausted step budget.
const STEP_BUDGET_EXHAUSTED: &str = "E0042";
/// Code of the diagnostic for a reference that is not a transformer.
const NOT_A_TRANSFORMER: &str = "E0084";
/// Code of the diagnostic for an undeclared name.
const UNRESOLVED_NAME: &str = "E0005";
/// The code of an operator that is not active (decision 0033, §11).
const INACTIVE_OPERATOR: &str = "E0024";

/// The expansions of the input revision and the tables they need.
#[derive(Default, Debug)]
pub(crate) struct Expansions {
    /// The expansion of each outermost use, as a result with its
    /// dependency record: the diagnostics of the whole tree of the use.
    memo: Memo<ExprId, Rc<[Diagnostic]>>,
    /// The outermost uses whose expansion is being computed.
    in_progress: RefCell<HashSet<ExprId>>,
    /// The uses of `in_progress` whose expansion was needed again while it
    /// was computed: an expansion that needs itself (decision 0034, §7).
    reentered: RefCell<HashSet<ExprId>>,
    /// The operator environment of each module, built on first use.
    environments: OnceLock<HashMap<ModuleId, OperatorEnvironment>>,
    /// The transformer reference of each operator declaration, resolved on
    /// first use.
    references: RefCell<HashMap<OperatorId, Rc<Reference>>>,
}

/// What the transformer reference of an operator declaration resolves to.
#[derive(Debug)]
enum Reference {
    /// A function that qualifies as the transformer.
    Transformer(FunctionId),
    /// A reference that fails its check, with the diagnostics of the check
    /// (empty if the parser reported the declaration).
    Failed(Vec<Diagnostic>),
}

/// An operator use, as its expansion needs it.
#[derive(Clone, Debug)]
struct Use {
    /// The use.
    id: ExprId,
    /// The operator token.
    symbol: Ident,
    /// The fixity.
    fixity: Fixity,
    /// The tokens of the operands.
    operands: Rc<[Vec<OperandToken>]>,
    /// The module whose operator set and names apply.
    module: Option<ModuleId>,
}

/// The state of the expansion of one outermost use: the shared step
/// budget and the diagnostics of its tree.
struct Tree {
    /// The steps that remain of the shared budget.
    steps: u64,
    /// The diagnostics of the tree.
    diagnostics: Vec<Diagnostic>,
}

/// The operator environment of the module `module`: the operator set that
/// its file was parsed with, which generated code inserted into it is
/// parsed with too (decision 0034, §9).
pub(crate) fn environment(db: &Database, module: Option<ModuleId>) -> OperatorEnvironment {
    let environments = db
        .expansions()
        .environments
        .get_or_init(|| build_environments(db));
    module
        .and_then(|module| environments.get(&module))
        .cloned()
        .unwrap_or_default()
}

/// Builds the operator sets of the modules of the input with the builder of
/// `backseat-library`, as the loader did for their parses.
fn build_environments(db: &Database) -> HashMap<ModuleId, OperatorEnvironment> {
    let project = db.project();
    let modules = project.modules();
    let parses: Vec<Option<backseat_syntax::Parse>> = modules
        .iter()
        .map(|module| backseat_syntax::parse_structure(module.file(), module.text()).ok())
        .collect();
    let mut sources = Vec::new();
    let mut paths = Vec::new();
    for (module, parse) in modules.iter().zip(&parses) {
        if let Some(parse) = parse {
            sources.push(backseat_library::ModuleSource::new(
                module.path().clone(),
                module.file(),
                module.text(),
                parse.source_file(),
            ));
            paths.push(module.path().clone());
        }
    }
    let core_path = crate::library::core_path();
    let core = paths.iter().position(|path| *path == core_path);
    let mode = if db.tree().is_single_file() {
        backseat_library::Mode::SingleFile
    } else {
        backseat_library::Mode::Project
    };
    let mut program = backseat_library::Program::new(sources, mode);
    if let Some(core) = core {
        program = program.with_core(core);
    }
    let (environments, _) = backseat_library::build(&program).into_parts();
    paths
        .iter()
        .zip(environments)
        .filter_map(|(path, environment)| Some((db.ast().module_by_path(path)?, environment)))
        .collect()
}

/// The module that the expression `expr` of `ast` is inserted into: the
/// module of its declaration, or for a node of an expansion, the insertion
/// site of its use (decision 0034, §4).
fn insertion_module(ast: &Ast, expr: ExprId) -> Option<ModuleId> {
    let mut current = expr;
    // Each step leaves an expansion for its use, one level out.
    for _ in 0..=MAX_EXPANSION_DEPTH + 1 {
        if let Some(module) = ast.module_of(current) {
            return Some(module);
        }
        let mut top = NodeId::from(current);
        while let Some(parent) = ast.parent(top) {
            top = parent;
        }
        let NodeId::Expr(root) = top else {
            return None;
        };
        current = ast.provenance(root).and_then(Provenance::expansion)?.0;
    }
    None
}

/// The use `id` of `ast`, if it is an operator use.
fn use_of(ast: &Ast, id: ExprId) -> Option<Use> {
    let Some(Expr::Operator { symbol, fixity, .. }) = ast.expr(id) else {
        return None;
    };
    Some(Use {
        id,
        symbol: symbol.clone(),
        fixity: *fixity,
        operands: ast
            .operand_tokens(id)
            .map_or_else(|| Rc::from(Vec::new()), Rc::from),
        module: insertion_module(ast, id),
    })
}

/// The module that declares the operator `operator`.
fn operator_module(ast: &Ast, operator: OperatorId) -> Option<ModuleId> {
    ast.modules()
        .find(|&module| ast.operators(module).any(|(id, _)| id == operator))
}

/// The declaration of `symbol` with `fixity` in the module `module`.
fn declared(ast: &Ast, module: ModuleId, symbol: &str, fixity: Fixity) -> Option<OperatorId> {
    ast.operators(module)
        .find(|(_, decl)| decl.symbol() == symbol && decl.fixity() == fixity)
        .map(|(id, _)| id)
}

/// The exported declaration of `symbol` with `fixity` in the module
/// `module`.
fn exported(ast: &Ast, module: ModuleId, symbol: &str, fixity: Fixity) -> Option<OperatorId> {
    declared(ast, module, symbol, fixity).filter(|&id| {
        ast.operator(id)
            .is_some_and(backseat_ast::OperatorDecl::is_exported)
    })
}

/// The operator declaration that the use of `symbol` with `fixity` in the
/// module `module` names (see the [module documentation](self#uses-and-declarations)).
fn resolve_operator(
    db: &Database,
    module: ModuleId,
    symbol: &str,
    fixity: Fixity,
) -> Option<OperatorId> {
    let ast = db.ast();
    if let Some(own) = declared(ast, module, symbol, fixity) {
        return Some(own);
    }
    let imported = ast.imports(module).find_map(|(_, import)| {
        if import.operator() != Some(symbol) || import.is_erroneous() {
            return None;
        }
        let path = ModulePath::new(import.segments().iter().map(Ident::text));
        exported(ast, ast.module_by_path(&path)?, symbol, fixity)
    });
    if imported.is_some() {
        return imported;
    }
    if ast
        .prelude(module)
        .is_some_and(backseat_ast::PreludeDirective::opts_out)
    {
        return None;
    }
    let core = db.core_module().filter(|&core| core != module)?;
    exported(ast, core, symbol, fixity)
}

/// The operator declaration that the use `use_` names, if any.
pub(crate) fn operator_of(db: &Database, use_: ExprId) -> Option<OperatorId> {
    let ast = db.program_now();
    let found = use_of(ast, use_)?;
    resolve_operator(db, found.module?, found.symbol.text(), found.fixity)
}

/// The unit name of the transformer run of the use `use_` (decision 0034,
/// §5): `<module>::<symbol>@L:C` of its operator token, `<symbol>@L:C` in
/// the module with the empty path.
pub(crate) fn unit_name(db: &Database, use_: ExprId) -> String {
    let ast = db.program_now();
    let Some(found) = use_of(ast, use_) else {
        return "?".to_owned();
    };
    let position = found
        .symbol
        .provenance()
        .span()
        .and_then(|span| {
            let lines = db.line_index(span.file())?;
            lines.line_col(span.range().start()).ok()
        })
        .map_or_else(|| "?:?".to_owned(), |position| position.to_string());
    let name = format!("{}@{position}", found.symbol.text());
    match found
        .module
        .and_then(|module| ast.module_path(module))
        .filter(|path| !path.is_empty())
    {
        Some(path) => format!("{path}::{name}"),
        None => name,
    }
}

/// The transformer reference of the operator declaration `operator`,
/// resolved once.
fn reference(db: &Database, operator: OperatorId) -> Rc<Reference> {
    if let Some(known) = db.expansions().references.borrow().get(&operator) {
        return Rc::clone(known);
    }
    let resolved = Rc::new(resolve_reference(db, operator));
    db.expansions()
        .references
        .borrow_mut()
        .insert(operator, Rc::clone(&resolved));
    resolved
}

/// The transformer of the operator declaration `operator`, if its
/// reference names one that qualifies.
pub(crate) fn transformer_of(db: &Database, operator: OperatorId) -> Option<FunctionId> {
    match *reference(db, operator) {
        Reference::Transformer(function) => Some(function),
        Reference::Failed(_) => None,
    }
}

/// The diagnostics of the check of every operator declaration's
/// transformer reference (decision 0034, §2), after construction.
pub(crate) fn reference_diagnostics(db: &Database) -> Vec<Diagnostic> {
    let ast = db.ast();
    let mut diagnostics = Vec::new();
    for module in ast.modules() {
        for (operator, _) in ast.operators(module) {
            if let Reference::Failed(failed) = &*reference(db, operator) {
                diagnostics.extend(failed.iter().cloned());
            }
        }
    }
    diagnostics
}

/// Resolves and checks the transformer reference of `operator` in its
/// declaring module (decision 0034, §1, §2).
fn resolve_reference(db: &Database, operator: OperatorId) -> Reference {
    let ast = db.ast();
    let (Some(decl), Some(module)) = (ast.operator(operator), operator_module(ast, operator))
    else {
        return Reference::Failed(Vec::new());
    };
    let segments = decl.transformer();
    let Some(first) = segments.first() else {
        // The parser reported the declaration.
        return Reference::Failed(Vec::new());
    };
    let span = reference_span(segments);
    let symbol = decl.symbol().to_owned();
    let fixity = decl.fixity();
    let result = match resolve_path(db, module, segments) {
        Ok(Definition::Function(function)) => check_function(db, function, &symbol, fixity, span),
        Ok(Definition::ExternFunction(function)) => Err(vec![not_a_transformer(
            format!(
                "the extern function `{}` cannot be the transformer of `{symbol}`",
                db.decl_marker(function.into())
                    .unwrap_or_else(|| "?".to_owned())
            ),
            span,
            fixity,
        )]),
        Ok(Definition::Intrinsic(intrinsic)) => Err(vec![not_a_transformer(
            format!("the intrinsic `{intrinsic}` cannot be the transformer of `{symbol}`"),
            span,
            fixity,
        )]),
        Ok(definition) => Err(vec![not_a_transformer(
            format!(
                "the transformer of `{symbol}` must be a function, but `{}` is {}",
                segments.last().map_or_else(|| first.text(), Ident::text),
                describe(&definition)
            ),
            span,
            fixity,
        )]),
        Err(diagnostics) => Err(diagnostics),
    };
    match result {
        Ok(function) => Reference::Transformer(function),
        Err(diagnostics) if db.core_module() == Some(module) => Reference::Failed(
            diagnostics
                .into_iter()
                .map(crate::library::as_internal_error)
                .collect(),
        ),
        Err(diagnostics) => Reference::Failed(diagnostics),
    }
}

/// The span of a reference from its first to its last name.
fn reference_span(segments: &[Ident]) -> Option<Span> {
    let first = segments.first()?.provenance().span()?;
    let last = segments.last()?.provenance().span()?;
    let (start, end) = (first.range().start(), last.range().end());
    if first.file() != last.file() || end < start {
        return Some(first);
    }
    Some(Span::new(
        first.file(),
        backseat_base::TextRange::new(start, end),
    ))
}

/// What `definition` is, with an article, for the message of `E0084`.
const fn describe(definition: &Definition) -> &'static str {
    match definition {
        Definition::Class(_) | Definition::AnonymousSelf(_) => "a class",
        Definition::BuiltinType(_) => "a type",
        Definition::Group(_) => "a precedence group",
        Definition::Binding(_) | Definition::Param(_) => "a value",
        Definition::Function(_) | Definition::ExternFunction(_) | Definition::Intrinsic(_) => {
            "a function"
        }
    }
}

/// The expected signature of the transformer of an operator of `fixity`.
const fn expected_signature(fixity: Fixity) -> &'static str {
    match fixity {
        Fixity::Prefix => "(TokenSequence) ~> TokenSequence",
        Fixity::Infix => "(TokenSequence, TokenSequence) ~> TokenSequence",
    }
}

/// The diagnostic `E0084` with `message` on the reference at `span`.
fn not_a_transformer(message: String, span: Option<Span>, fixity: Fixity) -> Diagnostic {
    with_primary(
        Diagnostic::error(message).with_code(NOT_A_TRANSFORMER),
        span,
        &format!("expected `{}`", expected_signature(fixity)),
    )
}

/// Resolves the reference `segments` in the module `module` like a name or
/// a path in code (decision 0025, §7).
fn resolve_path(
    db: &Database,
    module: ModuleId,
    segments: &[Ident],
) -> Result<Definition, Vec<Diagnostic>> {
    let Some((first, rest)) = segments.split_first() else {
        return Err(Vec::new());
    };
    let first_span = first.provenance().span();
    let lookup = db.lookup_in_now(module, first.text());
    if rest.is_empty() {
        return match lookup {
            Some(definition) => Ok(definition),
            None if db.is_unresolved_import(Some(module), first.text()) => Err(Vec::new()),
            None => Err(vec![undeclared(db, module, first.text(), first_span)]),
        };
    }
    let names: Vec<Option<(&str, Option<Span>)>> = rest
        .iter()
        .map(|segment| Some((segment.text(), segment.provenance().span())))
        .collect();
    let found = crate::scope::module_candidate(db, Some(module), first.text());
    let Some(chain) = crate::qualified::resolve_segments(
        db,
        (first.text(), first_span),
        &names,
        Some(module),
        found,
    ) else {
        // A path on a name of the module: a static function of a class.
        return match lookup {
            Some(Definition::Class(class)) if rest.len() == 1 => static_function(db, class, rest),
            Some(definition) => Err(vec![not_a_function_path(
                &definition,
                first.text(),
                segments,
            )]),
            None if db.is_unresolved_import(Some(module), first.text()) => Err(Vec::new()),
            None => Err(vec![undeclared(db, module, first.text(), first_span)]),
        };
    };
    match chain.last() {
        Some(crate::qualified::Qualified::Decl(Definition::Class(class)))
            if chain.len() + 1 == rest.len() =>
        {
            static_function(db, *class, rest.get(chain.len()..).unwrap_or_default())
        }
        Some(crate::qualified::Qualified::Decl(definition)) if chain.len() == rest.len() => {
            Ok(definition.clone())
        }
        Some(crate::qualified::Qualified::Decl(definition)) => {
            // The declaration is the one that the last resolved segment names.
            let name = rest
                .get(chain.len().saturating_sub(1))
                .map_or_else(|| first.text(), Ident::text);
            Err(vec![not_a_function_path(definition, name, segments)])
        }
        Some(crate::qualified::Qualified::Module(_)) => Err(vec![with_primary(
            Diagnostic::error("modules are not values or types").with_code("E0023"),
            reference_span(segments),
            "a module",
        )]),
        Some(crate::qualified::Qualified::Error(_) | crate::qualified::Qualified::Poisoned)
        | None => Err(chain
            .iter()
            .filter_map(|qualified| {
                if let crate::qualified::Qualified::Error(diagnostic) = qualified {
                    Some(diagnostic.clone())
                } else {
                    None
                }
            })
            .collect()),
    }
}

/// The static function `rest[0]` of the class `class`, or `E0005` if the
/// class has none of that name.
fn static_function(
    db: &Database,
    class: backseat_ast::ClassId,
    rest: &[Ident],
) -> Result<Definition, Vec<Diagnostic>> {
    let Some(name) = rest.first() else {
        return Err(Vec::new());
    };
    db.static_function_now(class, name.text())
        .map(Definition::Function)
        .ok_or_else(|| {
            vec![with_primary(
                Diagnostic::error(format!(
                    "no static function `{}` in `{}`",
                    name.text(),
                    crate::hooks::class_name(db, class)
                ))
                .with_code(UNRESOLVED_NAME),
                name.provenance().span(),
                "not declared",
            )]
        })
}

/// The diagnostic `E0084` for a path that goes on after the declaration
/// `definition`, named `name`, that is no class.
fn not_a_function_path(definition: &Definition, name: &str, segments: &[Ident]) -> Diagnostic {
    with_primary(
        Diagnostic::error(format!(
            "the transformer reference `{}` names no function: `{name}` is {}, which has no \
             members",
            segments
                .iter()
                .map(Ident::text)
                .collect::<Vec<_>>()
                .join("::"),
            describe(definition)
        ))
        .with_code(NOT_A_TRANSFORMER),
        reference_span(segments),
        "names no function",
    )
}

/// The diagnostic `E0005` for the name `name` at `span` that the module
/// `module` does not declare.
fn undeclared(db: &Database, module: ModuleId, name: &str, span: Option<Span>) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!("cannot find `{name}` in this file")).with_code(UNRESOLVED_NAME),
        span,
        "not declared",
    );
    crate::imports::with_import_help(db, diagnostic, Some(module), name, "a value")
}

/// Checks that `function`, the function that the reference of the operator
/// `symbol` with `fixity` at `span` names, qualifies as its transformer
/// (decision 0034, §1, §2): written in source, with the transformer
/// signature.
fn check_function(
    db: &Database,
    function: FunctionId,
    symbol: &str,
    fixity: Fixity,
    span: Option<Span>,
) -> Result<FunctionId, Vec<Diagnostic>> {
    let ast = db.program_now();
    let name = db
        .function_name_now(function)
        .unwrap_or_else(|| "?".to_owned());
    if let Some((run, call)) = injection_of(ast, function) {
        let diagnostic = not_a_transformer(
            format!(
                "the function `{name}` was injected and cannot be the transformer of `{symbol}`"
            ),
            span,
            fixity,
        )
        .with_secondary_label(call, crate::inject::INJECTED_HERE)
        .with_note(format!(
            "it was injected by `{}`; a transformer must be written in source",
            crate::construct::run_name(db, run)
        ));
        return Err(vec![diagnostic]);
    }
    let Some(signature) = db.function_signature_now(function) else {
        return Err(Vec::new());
    };
    if signature.return_type().is_error() || signature.params().iter().any(Type::is_error) {
        // The signature's errors are reported where they are; the uses
        // are error nodes.
        return Err(Vec::new());
    }
    let arity = if fixity == Fixity::Prefix { 1 } else { 2 };
    let fits = signature.params().len() == arity
        && signature
            .params()
            .iter()
            .all(|ty| *ty == Type::TokenSequence)
        && *signature.return_type() == Type::TokenSequence;
    if fits {
        return Ok(function);
    }
    let params: Vec<String> = signature
        .params()
        .iter()
        .map(|ty| crate::database::type_name(db, ty).unwrap_or_else(|| "?".to_owned()))
        .collect();
    let written = format!(
        "({}) ~> {}",
        params.join(", "),
        crate::database::type_name(db, signature.return_type()).unwrap_or_else(|| "?".to_owned())
    );
    let mut diagnostic = not_a_transformer(
        format!(
            "function `{name}` cannot be the transformer of `{symbol}`: its signature is \
             `{written}`, not `{}`",
            expected_signature(fixity)
        ),
        span,
        fixity,
    );
    if let Some(declared) = ast
        .function(function)
        .and_then(|node| node.name())
        .and_then(|name| name.provenance().span())
    {
        diagnostic = diagnostic.with_secondary_label(declared, "declared here");
    }
    Err(vec![diagnostic])
}

/// The run and the `inject` call that injected `function`, or the class
/// that contains it, if a run injected it.
fn injection_of(ast: &Ast, function: FunctionId) -> Option<(backseat_ast::Origin, Span)> {
    let mut node = NodeId::from(function);
    loop {
        if let Some(injection) = ast.provenance(node).and_then(Provenance::injection) {
            return Some(injection);
        }
        node = ast.parent(node)?;
        if matches!(node, NodeId::Module(_)) {
            return None;
        }
    }
}

/// The outermost uses of the root `root` of `ast`, in a walk that follows
/// the links to expansions: the uses whose provenance is not
/// [`Provenance::Expanded`].
fn outermost_uses(ast: &Ast, root: ExprId) -> Vec<ExprId> {
    let mut uses = Vec::new();
    for event in ExprWalk::new(ast, root) {
        if let WalkEvent::Enter(id) = event
            && matches!(ast.expr(id), Some(Expr::Operator { .. }))
            && !matches!(ast.provenance(id), Some(Provenance::Expanded { .. }))
        {
            uses.push(id);
        }
    }
    uses
}

/// The uses in the expansion whose root is `root` in `ast`, without those
/// in the expansions of these uses.
fn inner_uses(ast: &Ast, root: ExprId) -> Vec<ExprId> {
    let mut uses = Vec::new();
    for event in ExprWalk::new(ast, root) {
        if let WalkEvent::Enter(id) = event
            && matches!(ast.expr(id), Some(Expr::Operator { .. }))
        {
            uses.push(id);
        }
    }
    uses
}

/// Expands the outermost uses of the body of the compile-time block
/// `block` while its check is the unit on the active stack, so that the
/// runs' requests are the block's (decision 0034, §7).
pub(crate) fn expand_block(db: &Database, block: backseat_ast::ComptimeBlockId) {
    let ast = db.program_now();
    let Some(body) = ast
        .comptime_block(block)
        .and_then(|block| ast.block(block.body()))
    else {
        return;
    };
    for root in crate::typeck::body_roots(db, body) {
        ensure_expanded(db, root);
    }
}

/// Expands every outermost use of the root expression `root` that is not
/// expanded yet, or whose expansion an event discarded, while the program
/// is constructed (see the [module documentation](self#expansion)).
///
/// A canceled run leaves its use unexpanded; the cancellation flag stays
/// set, so the analysis ends as canceled ([`expand_all`] reports it at the
/// latest).
pub(crate) fn ensure_expanded(db: &Database, root: ExprId) {
    // The caller's result is computed either way; a cancellation is
    // reported by the construction (see above).
    if try_ensure_expanded(db, root).is_err() {
        db.tracker().mark_context();
    }
}

/// Like [`ensure_expanded`], but returns whether a run was canceled.
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if a run was canceled.
fn try_ensure_expanded(db: &Database, root: ExprId) -> Result<(), crate::evaluation::Canceled> {
    if db.is_constructed() || !db.construction().is_running() {
        return Ok(());
    }
    let uses = outermost_uses(db.program_now(), root);
    let mut changed = false;
    let mut canceled = false;
    for use_ in uses {
        let before = linked(db, use_);
        canceled |= expanded(db, use_).is_err();
        changed |= linked(db, use_) != before;
    }
    if changed {
        db.advance_for_expansion();
    }
    if canceled {
        Err(crate::evaluation::Canceled)
    } else {
        Ok(())
    }
}

/// The root linked from `use_` in the program store, if any.
fn linked(db: &Database, use_: ExprId) -> Option<ExprId> {
    db.construction()
        .with_program_store(|ast| ast.expansion(use_))
        .flatten()
}

/// The expansion of the outermost use `use_`: its diagnostics, computed now
/// unless valid, or `None` if it is being computed.
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if a run was canceled: nothing
/// is memoized.
fn expanded(
    db: &Database,
    use_: ExprId,
) -> Result<Option<Rc<[Diagnostic]>>, crate::evaluation::Canceled> {
    let expansions = db.expansions();
    if expansions.in_progress.borrow().contains(&use_) {
        expansions.reentered.borrow_mut().insert(use_);
        return Ok(None);
    }
    expansions.in_progress.borrow_mut().insert(use_);
    let entry = expansions
        .memo
        .try_get(db.tracker(), use_, Computed::Expansion(use_), || {
            expand_outermost(db, use_)
        });
    expansions.in_progress.borrow_mut().remove(&use_);
    entry.map(|entry| Some(Rc::clone(&entry.value)))
}

/// Expands every use of the program that is not expanded yet, at the end
/// of the construction, until no new use appears.
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if a run was canceled.
pub(crate) fn expand_all(db: &Database) -> Result<(), crate::evaluation::Canceled> {
    loop {
        let roots: Vec<ExprId> = db.body_scopes().all_roots().collect();
        let ast = db.program_now();
        let pending = roots.iter().any(|&root| {
            outermost_uses(ast, root).iter().any(|&use_| {
                ast.expansion(use_).is_none()
                    && db.expansions().memo.peek(db.tracker(), &use_).is_none()
            })
        });
        if !pending {
            return Ok(());
        }
        let before = db.expansions().memo_len();
        for root in roots {
            try_ensure_expanded(db, root)?;
        }
        if db.expansions().memo_len() == before {
            return Ok(());
        }
    }
}

impl Expansions {
    /// The number of memoized expansions.
    fn memo_len(&self) -> usize {
        self.memo.len()
    }
}

/// The diagnostics of the expansion of the use `use_` that the check of
/// its root reports: those of the tree of an outermost use, nothing for a
/// use in an expansion (the outermost use reports them).
pub(crate) fn use_diagnostics(db: &Database, use_: ExprId) -> Vec<Diagnostic> {
    if matches!(
        db.program_now().provenance(use_),
        Some(Provenance::Expanded { .. })
    ) {
        return Vec::new();
    }
    let expansions = db.expansions();
    // After construction, the latest expansion is the one linked into the
    // program, even if a later event of the construction discarded it (in
    // conservative mode, every event does): nothing expands it again.
    let entry = if db.is_constructed() {
        expansions.memo.latest(&use_)
    } else {
        expansions.memo.read(db.tracker(), &use_)
    };
    entry.map(|entry| entry.value.to_vec()).unwrap_or_default()
}

/// The root of the expansion of the use `use_`, if it is expanded; reading
/// it records the expansion of an outermost use as a dependency.
pub(crate) fn expansion_root(db: &Database, use_: ExprId) -> Option<ExprId> {
    let ast = db.program_now();
    if !db.is_constructed() && !matches!(ast.provenance(use_), Some(Provenance::Expanded { .. })) {
        let _ = db.expansions().memo.read(db.tracker(), &use_);
    }
    ast.expansion(use_)
}

/// The expression whose value `expr` is: through operator uses, the root
/// of the innermost expansion (decision 0034, §11), so a mismatch of an
/// expanded value is labeled where the value's tokens are; `expr` itself
/// for any other expression or an unexpanded use.
pub(crate) fn value_expr(db: &Database, expr: ExprId) -> ExprId {
    let mut current = expr;
    for _ in 0..=MAX_EXPANSION_DEPTH + 1 {
        match db.program_now().expr(current) {
            Some(Expr::Operator { .. }) => match expansion_root(db, current) {
                Some(root) => current = root,
                None => break,
            },
            _ => break,
        }
    }
    current
}

/// Computes the expansion of the outermost use `use_` with the uses in its
/// output (decision 0034, §4–§8).
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if a run was canceled or stopped: nothing
/// is memoized.
fn expand_outermost(
    db: &Database,
    use_: ExprId,
) -> Result<Rc<[Diagnostic]>, crate::evaluation::Canceled> {
    let mut tree = Tree {
        steps: db.execution_policy().max_steps,
        diagnostics: Vec::new(),
    };
    // Level by level (decision 0034, §6): all uses of one level run before
    // those of the next, so an output that multiplies its uses exhausts the
    // shared budget (`E0042`) long before the depth limit (`E0025`). Each
    // entry is a use with its outer uses, outermost first.
    let mut pending: VecDeque<(ExprId, Rc<[ExprId]>)> = VecDeque::new();
    pending.push_back((use_, Rc::from(Vec::new())));
    while let Some((use_, chain)) = pending.pop_front() {
        match expand(db, use_, &chain, &mut tree)? {
            Expanded::Inner(inner) => {
                let mut outer = chain.to_vec();
                outer.push(use_);
                let outer: Rc<[ExprId]> = outer.into();
                pending.extend(inner.into_iter().map(|inner| (inner, Rc::clone(&outer))));
            }
            Expanded::Done => {}
            // A limit ends the whole tree: every remaining use would
            // exceed it again.
            Expanded::Limit => break,
        }
    }
    Ok(tree.diagnostics.into())
}

/// What expanding one use gave.
enum Expanded {
    /// The use expanded; the uses in its output are to be expanded next.
    Inner(Vec<ExprId>),
    /// The use expanded without uses in its output, or it failed.
    Done,
    /// The use exceeded the depth limit or exhausted the shared budget.
    Limit,
}

/// Expands the use `use_`, whose outer uses are `chain` (outermost first),
/// and returns the uses in its output.
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if the run was canceled or
/// stopped.
fn expand(
    db: &Database,
    use_: ExprId,
    chain: &[ExprId],
    tree: &mut Tree,
) -> Result<Expanded, crate::evaluation::Canceled> {
    let Some(found) = db
        .construction()
        .with_program_store(|ast| use_of(ast, use_))
        .flatten()
    else {
        return Ok(Expanded::Done);
    };
    // The parser applies only operators of the module's operator set, so
    // each use names a declaration; a use without one is a compiler bug.
    let Some(operator) = found
        .module
        .and_then(|module| resolve_operator(db, module, found.symbol.text(), found.fixity))
    else {
        tree.diagnostics.push(without_declaration(&found));
        return Ok(Expanded::Done);
    };
    // A reference that fails its check is reported once, after
    // construction; the use is an error node.
    let Some(transformer) = transformer_of(db, operator) else {
        return Ok(Expanded::Done);
    };
    if chain.len() >= MAX_EXPANSION_DEPTH {
        tree.diagnostics.push(too_deep(db, chain, use_, &found));
        return Ok(Expanded::Limit);
    }
    // During construction, a run is a request into the module that
    // declares the transformer (decision 0034, §7); a cycle is reported by
    // the scheduler (`E0041`) and leaves the use an error node.
    if let Some(target) = db.program_now().module_of(transformer) {
        let span = found.symbol.provenance().span();
        match crate::scheduler::request(db, target, span) {
            Ok(crate::scheduler::Requested::Served) => {}
            Ok(crate::scheduler::Requested::Failed) => return Ok(Expanded::Done),
            Err(canceled) => return Err(canceled),
        }
    }
    // A transformer with errors is not run (decision 0010, §7–§8).
    if db.has_own_errors(transformer) {
        return Ok(Expanded::Done);
    }
    let span = found.symbol.provenance().span();
    if db.evaluation_state().is_building(transformer) {
        tree.diagnostics
            .push(needs_itself(db, &found, transformer, span));
        return Ok(Expanded::Done);
    }
    let Some(output) = run(db, &found, operator, transformer, chain, tree)? else {
        // Building the transformer needed this very expansion: its body,
        // or a function it calls, uses the operator (decision 0034, §7).
        if db.expansions().reentered.borrow_mut().remove(&use_) {
            tree.diagnostics
                .push(needs_itself(db, &found, transformer, span));
        }
        return Ok(if tree.steps == 0 {
            Expanded::Limit
        } else {
            Expanded::Done
        });
    };
    let Some(root) = insert(db, &found, (operator, transformer), &output, chain, tree) else {
        return Ok(Expanded::Done);
    };
    let inner = db
        .construction()
        .with_program_store(|ast| inner_uses(ast, root))
        .unwrap_or_default();
    Ok(Expanded::Inner(inner))
}

/// `diagnostic`, a diagnostic of generated code inserted into the module
/// `module`, with the suggested edits of the import help of `E0024` (an
/// inactive operator, decision 0033, §11): generated code has no file text
/// of its own, so the import goes into the file of the insertion site
/// (decision 0034, §4), one edit per module that the help or its note
/// names.
pub(crate) fn with_import_suggestions(
    db: &Database,
    diagnostic: Diagnostic,
    module: Option<ModuleId>,
) -> Diagnostic {
    if diagnostic
        .code()
        .map(backseat_diagnostics::DiagnosticCode::as_str)
        != Some(INACTIVE_OPERATOR)
    {
        return diagnostic;
    }
    let Some(symbol) = diagnostic.message().split('`').nth(1).map(str::to_owned) else {
        return diagnostic;
    };
    // The help names one module, the note several (decision 0033, §11).
    let mut modules: Vec<String> = diagnostic
        .help()
        .iter()
        .filter_map(|help| help.strip_prefix("import it: `import "))
        .filter_map(|rest| rest.split_once("::operator "))
        .map(|(module, _)| module.to_owned())
        .collect();
    for note in diagnostic.notes() {
        if let Some(list) = note.strip_prefix("exported by ") {
            modules.extend(list.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    let Some(path) = module.and_then(|module| db.ast().module_path(module)) else {
        return diagnostic;
    };
    let Some(target) = db
        .project()
        .modules()
        .iter()
        .find(|candidate| candidate.path() == path)
    else {
        return diagnostic;
    };
    let mut diagnostic = diagnostic;
    for exporter in modules {
        let operator = format!("operator {symbol}");
        let segments: Vec<&str> = exporter
            .split("::")
            .chain(std::iter::once(operator.as_str()))
            .collect();
        if let Some((offset, inserted)) =
            backseat_syntax::import_insertion(target.file(), target.text(), &segments)
        {
            diagnostic = diagnostic.with_suggestion(backseat_diagnostics::Suggestion::new(
                format!("import the operator `{symbol}` from `{exporter}`"),
                backseat_diagnostics::Edit::new(
                    Span::new(target.file(), backseat_base::TextRange::empty(offset)),
                    inserted,
                ),
            ));
        }
    }
    diagnostic
}

/// The internal compiler error (`E0034`) of the use `found` whose operator
/// names no declaration.
fn without_declaration(found: &Use) -> Diagnostic {
    let diagnostic = Diagnostic::error(format!(
        "internal compiler error: the operator `{}` of this use has no declaration",
        found.symbol.text()
    ))
    .with_code(crate::library::INTERNAL_COMPILER_ERROR)
    .with_note(crate::library::BUG_NOTE);
    match found.symbol.provenance().span() {
        Some(span) => diagnostic.with_primary_label(PrimaryLabel::with_message(
            span,
            "no declaration of this operator",
        )),
        None => diagnostic,
    }
}

/// Runs the transformer `transformer` of the use `found` with its operand
/// sequences and returns the output sequence, or `None` if the run failed
/// (its diagnostics are in `tree`).
///
/// # Errors
///
/// Returns [`crate::evaluation::Canceled`] if the run was canceled or stopped.
fn run(
    db: &Database,
    found: &Use,
    operator: OperatorId,
    transformer: FunctionId,
    chain: &[ExprId],
    tree: &mut Tree,
) -> Result<Option<Sequence>, crate::evaluation::Canceled> {
    let symbol = found.symbol.text();
    let mut handles = Vec::new();
    for operand in found.operands.iter() {
        let sequence = grouped(symbol, operand);
        let Some(handle) = db.created_sequences().add(sequence) else {
            tree.diagnostics
                .push(internal("all token-sequence handles are in use"));
            return Ok(None);
        };
        handles.push(handle);
    }
    let name = unit_name(db, found.id);
    let unit = match crate::bir::transformer_unit(db, &name, transformer, &handles) {
        Ok(unit) => Rc::new(unit),
        Err(crate::bir::BuildFailure::Internal(error)) => {
            tree.diagnostics.push(internal(&error.to_string()));
            return Ok(None);
        }
        Err(_) => return Ok(None),
    };
    db.record_compile_time_call_of(transformer);
    let span = found.symbol.provenance().span();
    let (result, used) = crate::evaluation::run_transformer(db, found.id, unit, tree.steps, span);
    tree.steps = tree.steps.saturating_sub(used);
    match result {
        TransformerRun::Output(handle) => {
            let Some(output) = db.sequence(handle) else {
                return Ok(None);
            };
            if charge_output(tree, &output) {
                Ok(Some(output))
            } else {
                let exhausted = output_exhausted_budget(db);
                tree.diagnostics
                    .push(failed_run(db, &exhausted, found, operator, chain));
                Ok(None)
            }
        }
        TransformerRun::Failed(diagnostics) => {
            for diagnostic in diagnostics {
                let labeled = failed_run(db, &diagnostic, found, operator, chain);
                tree.diagnostics.push(labeled);
            }
            Ok(None)
        }
        TransformerRun::Stopped => Err(crate::evaluation::Canceled),
        TransformerRun::Internal(description) => {
            tree.diagnostics.push(internal(&description));
            Ok(None)
        }
    }
}

/// The steps that each token of a run's output costs (decision 0034, §6,
/// amended by the owner on #495).
///
/// A token of an output lives on in several copies while its tree expands:
/// the output sequence, its parse tree, its AST nodes, the operand tokens
/// of the uses in it and the operand sequences of their runs, about 1.5 KB
/// in all. At one step per token, the default budget of 10 000 000 steps
/// would let one outermost use hold some 15 GB; at 100, it produces at most
/// 100 000 output tokens, about 150 MB.
pub(crate) const STEPS_PER_OUTPUT_TOKEN: u64 = 100;

/// The number of steps that the output `output` of a run costs (decision
/// 0034, §6, amended): [`STEPS_PER_OUTPUT_TOKEN`] per token of the returned
/// sequence that is not whitespace or a comment, whether written in the
/// transformer's literal or spliced in (an operand's tokens with the
/// invisible group around them, a spliced value).
fn output_cost(output: &Sequence) -> u64 {
    let tokens = output
        .tokens
        .iter()
        .filter(|token| !token.kind().is_trivia())
        .count();
    u64::try_from(tokens)
        .unwrap_or(u64::MAX)
        .saturating_mul(STEPS_PER_OUTPUT_TOKEN)
}

/// Charges the tokens of the output `output` to the shared budget of
/// `tree`; `false` if they exceed what remains, which then is nothing.
fn charge_output(tree: &mut Tree, output: &Sequence) -> bool {
    let cost = output_cost(output);
    if cost > tree.steps {
        tree.steps = 0;
        return false;
    }
    tree.steps -= cost;
    true
}

/// The failure `E0042` (the step budget exceeded) of a run whose output has
/// more tokens than the shared budget has steps left; [`failed_run`] labels
/// it like a failed run.
fn output_exhausted_budget(db: &Database) -> Diagnostic {
    Diagnostic::error(format!(
        "compile-time evaluation exceeded its budget of {} steps",
        db.execution_policy().max_steps
    ))
    .with_code(STEP_BUDGET_EXHAUSTED)
    .with_help(format!(
        "each token of a transformer's output costs {STEPS_PER_OUTPUT_TOKEN} steps; an output \
         that grows with each level of expansion exhausts the budget"
    ))
}

/// The sequence of an operand's tokens wrapped in an invisible group of the
/// operator `symbol` (decision 0034, §3).
fn grouped(symbol: &str, operand: &[OperandToken]) -> Sequence {
    let mut tokens = Vec::with_capacity(operand.len() + 2);
    tokens.push(SequenceToken::new(
        SyntaxKind::GroupOpen,
        symbol,
        TokenOrigin::without_span(),
    ));
    for token in operand {
        tokens.push(token.referent().map_or_else(
            || SequenceToken::new(token.kind(), token.text(), token.origin()),
            |referent| SequenceToken::bound(token.text(), token.origin(), Some(referent.clone())),
        ));
    }
    tokens.push(SequenceToken::new(
        SyntaxKind::GroupClose,
        "",
        TokenOrigin::without_span(),
    ));
    Sequence {
        tokens: tokens.into(),
        end: None,
    }
}

/// Parses the output `output` of the run of the use `found` with the
/// operator set of its insertion site, lowers it into the program store
/// and links it from the use; returns the root of the expansion, or `None`
/// if the output does not parse (its diagnostics are in `tree`).
fn insert(
    db: &Database,
    found: &Use,
    (operator, transformer): (OperatorId, FunctionId),
    output: &Sequence,
    chain: &[ExprId],
    tree: &mut Tree,
) -> Option<ExprId> {
    let environment = environment(db, found.module);
    let span = found.symbol.provenance().span();
    let file = output
        .tokens
        .iter()
        .find_map(|token| token.origin().span())
        .or(span)
        .map(Span::file)?;
    let parse = match backseat_syntax::parse_with_origins(
        file,
        output
            .tokens
            .iter()
            .map(|token| (token.kind(), token.text(), token.origin())),
        // An empty output is labeled at the operator token.
        output.end.or(span),
        Fragment::Expression,
        &environment,
    ) {
        Ok(parse) => parse,
        Err(error) => {
            tree.diagnostics.push(internal(&error.to_string()));
            return None;
        }
    };
    if !parse.diagnostics().is_empty() {
        let core = db.core_module().is_some()
            && db.program_now().module_of(transformer) == db.core_module();
        for diagnostic in parse.diagnostics() {
            // In `core`'s output the error is an internal compiler error
            // whose labels move to the use as written, like every label in
            // `core`'s literal (decision 0034, §11).
            let diagnostic = if core {
                core_output_error(diagnostic, found)
            } else {
                with_import_suggestions(db, diagnostic.clone(), found.module)
            };
            let diagnostic = with_labels(db, diagnostic, found.id, Some((found, operator)), chain);
            tree.diagnostics.push(diagnostic);
        }
        return None;
    }
    let referents: Vec<Referent> = output
        .tokens
        .iter()
        .filter(|token| token.kind() == SyntaxKind::BoundName)
        .map(|token| token.referent().cloned())
        .collect::<Option<Vec<_>>>()?;
    let lowered = db.construction().with_program_store(|ast| {
        let root = backseat_ast::lower_expanded(
            &parse,
            ast,
            (found.id, operator, transformer),
            &referents,
        )?;
        ast.link_expansion(found.id, root)?;
        Ok::<ExprId, backseat_ast::AstError>(root)
    })?;
    match lowered {
        Ok(root) => Some(root),
        Err(error) => {
            tree.diagnostics.push(internal(&error.to_string()));
            None
        }
    }
}

/// An internal compiler error (`E0034`) of an expansion.
fn internal(description: &str) -> Diagnostic {
    crate::library::internal_error(&format!("an expansion failed: {description}"), None)
}

/// The diagnostic `E0025` for the use `found`, whose outer uses are
/// `chain`, at more than 256 levels of expansion (decision 0034, §6),
/// labeled at the outermost use.
fn too_deep(db: &Database, chain: &[ExprId], use_: ExprId, found: &Use) -> Diagnostic {
    let ast = db.program_now();
    let outermost = chain.first().copied().unwrap_or(use_);
    let span = use_of(ast, outermost)
        .and_then(|outer| outer.symbol.provenance().span())
        .or_else(|| found.symbol.provenance().span());
    let symbols: Vec<String> = chain
        .iter()
        .map(|&id| {
            db.construction()
                .with_program_store(|store| {
                    use_of(store, id).map(|found| found.symbol.text().to_owned())
                })
                .flatten()
                .unwrap_or_else(|| "?".to_owned())
        })
        .chain(std::iter::once(found.symbol.text().to_owned()))
        .collect();
    let levels = symbols.len();
    with_primary(
        Diagnostic::error(format!(
            "operator expansions are nested more than {MAX_EXPANSION_DEPTH} levels deep"
        ))
        .with_code(NESTED_TOO_DEEPLY),
        span,
        "expanding this use exceeds the limit",
    )
    .with_note(format!(
        "expansion: {} ({levels} levels)",
        crate::chain::chain_note(&symbols, false)
    ))
    .with_help(
        "each operator in the output of a transformer adds a level; a transformer whose output \
         contains its own operator again never ends",
    )
}

/// The diagnostic `E0041` for the use `found`, whose transformer
/// `transformer` is being built: the expansion needs itself (decision
/// 0034, §7).
fn needs_itself(
    db: &Database,
    found: &Use,
    transformer: FunctionId,
    span: Option<Span>,
) -> Diagnostic {
    let symbol = found.symbol.text();
    let name = db
        .function_name_now(transformer)
        .unwrap_or_else(|| "?".to_owned());
    with_primary(
        Diagnostic::error("compile-time evaluation depends on its own result")
            .with_code(EVALUATION_CYCLE),
        span,
        &format!("needs the checked body of `{name}`, which is still being checked"),
    )
    .with_note(format!(
        "cycle: expansion of `{symbol}` → {name} → expansion of `{symbol}`"
    ))
}

/// The syntax error `diagnostic` in the output of one of `core`'s
/// transformers for the use `found` as an internal compiler error
/// (`E0034`, decision 0034, §11): its primary label keeps its span, which
/// [`with_labels`] moves to the use, and says where the error arose.
fn core_output_error(diagnostic: &Diagnostic, found: &Use) -> Diagnostic {
    let internal = crate::library::as_internal_error(diagnostic.clone());
    match diagnostic.primary_label() {
        Some(label) => internal.with_primary_label_message(
            label.span(),
            format!("in the expansion of this use of `{}`", found.symbol.text()),
        ),
        None => internal,
    }
}

/// The failure `diagnostic` of the run of the use `found` with the labels
/// of a failed run (decision 0034, §11): the primary label on the operator
/// token, ``while expanding this use of `<>` ``, then the labels that the
/// failure has in a block's run as secondary labels, then the expansion
/// labels of the outer levels and "operator declared here".
fn failed_run(
    db: &Database,
    diagnostic: &Diagnostic,
    found: &Use,
    operator: OperatorId,
    chain: &[ExprId],
) -> Diagnostic {
    let symbol = found.symbol.text();
    let diagnostic = &label_by_tag(db, diagnostic.clone());
    let mut rebuilt = Diagnostic::new(diagnostic.severity(), diagnostic.message());
    if let Some(code) = diagnostic.code() {
        rebuilt = rebuilt.with_code(code.clone());
    }
    if let Some(span) = found.symbol.provenance().span() {
        rebuilt = rebuilt
            .with_primary_label_message(span, format!("while expanding this use of `{symbol}`"));
    }
    if let Some(label) = diagnostic.primary_label() {
        rebuilt = rebuilt.with_secondary_label(
            label.span(),
            label.message().unwrap_or("evaluated at compile time here"),
        );
    }
    for label in diagnostic.secondary_labels() {
        if label.message() != "evaluated at compile time here" {
            rebuilt = rebuilt.with_secondary_label(label.span(), label.message());
        }
    }
    let code = diagnostic
        .code()
        .map(backseat_diagnostics::DiagnosticCode::as_str);
    if code == Some(CAPABILITY_DENIED) {
        rebuilt = rebuilt.with_note("transformers are granted nothing");
    } else {
        for note in diagnostic.notes() {
            rebuilt = rebuilt.with_note(note.clone());
        }
        if code == Some(STEP_BUDGET_EXHAUSTED) {
            rebuilt = rebuilt.with_note(format!(
                "all expansions of this use share one budget of {} steps",
                db.execution_policy().max_steps
            ));
        }
        for help in diagnostic.help() {
            rebuilt = rebuilt.with_help(help.clone());
        }
    }
    let rebuilt = outer_labels(db, rebuilt, chain);
    declared_here(
        db,
        rebuilt,
        std::iter::once(operator).chain(chain_operators(db, chain)),
    )
}

/// The operators of the uses `chain`.
fn chain_operators(db: &Database, chain: &[ExprId]) -> Vec<OperatorId> {
    chain
        .iter()
        .filter_map(|&id| {
            let found = db
                .construction()
                .with_program_store(|ast| use_of(ast, id))
                .flatten()
                .or_else(|| use_of(db.program_now(), id))?;
            resolve_operator(db, found.module?, found.symbol.text(), found.fixity)
        })
        .collect()
}

/// `diagnostic` with "expanded from this use of `<>`" on the operator
/// token of each use of `chain`, innermost first.
fn outer_labels(db: &Database, mut diagnostic: Diagnostic, chain: &[ExprId]) -> Diagnostic {
    let labels: Vec<(Span, String)> = chain
        .iter()
        .rev()
        .filter_map(|&id| {
            let found = db
                .construction()
                .with_program_store(|ast| use_of(ast, id))
                .flatten()
                .or_else(|| use_of(db.program_now(), id))?;
            let span = found.symbol.provenance().span()?;
            Some((
                span,
                format!("expanded from this use of `{}`", found.symbol.text()),
            ))
        })
        .collect();
    for (span, message) in shortened(labels) {
        diagnostic = diagnostic.with_secondary_label(span, message);
    }
    diagnostic
}

/// The labels `labels`, shortened like call-stack labels: at most 8; a
/// longer list shows the first three and the last.
fn shortened(labels: Vec<(Span, String)>) -> Vec<(Span, String)> {
    const MAX_LABELS: usize = 8;
    if labels.len() <= MAX_LABELS {
        return labels;
    }
    let last = labels.last().cloned();
    let mut shown: Vec<(Span, String)> = labels.into_iter().take(3).collect();
    shown.extend(last);
    shown
}

/// `diagnostic` with "operator declared here" on the symbol of each
/// distinct declaration of `operators`.
fn declared_here(
    db: &Database,
    mut diagnostic: Diagnostic,
    operators: impl IntoIterator<Item = OperatorId>,
) -> Diagnostic {
    let mut seen = HashSet::new();
    for operator in operators {
        if !seen.insert(operator) {
            continue;
        }
        if let Some(span) = db
            .ast()
            .operator(operator)
            .and_then(backseat_ast::OperatorDecl::symbol_span)
        {
            diagnostic = diagnostic.with_secondary_label(span, "operator declared here");
        }
    }
    diagnostic
}

/// `diagnostic`, a diagnostic in the expansion of the use `use_` (or of the
/// output of its run, `output`), with the expansion labels: "expanded from
/// this use" for `use_` and each outer use, innermost first, and "operator
/// declared here"; a label in the literal of one of `core`'s transformers
/// moves to the outermost use outside `core` as written (decision 0034,
/// §11).
fn with_labels(
    db: &Database,
    diagnostic: Diagnostic,
    use_: ExprId,
    output: Option<(&Use, OperatorId)>,
    chain: &[ExprId],
) -> Diagnostic {
    let mut levels: Vec<ExprId> = chain.to_vec();
    levels.push(use_);
    let diagnostic = move_core_labels(db, diagnostic, &levels);
    let diagnostic = outer_labels(db, diagnostic, &levels);
    let mut operators = Vec::new();
    if let Some((_, operator)) = output {
        operators.push(operator);
    }
    operators.extend(chain_operators(db, &levels));
    declared_here(db, diagnostic, operators)
}

/// `diagnostic` with every label in `core`'s file moved to the span of the
/// innermost use of `uses` (outermost first) that is written outside
/// `core`.
fn move_core_labels(db: &Database, diagnostic: Diagnostic, uses: &[ExprId]) -> Diagnostic {
    let Some(core_file) = db.project().core_file() else {
        return diagnostic;
    };
    let target = uses.iter().rev().find_map(|&id| {
        let span = db
            .construction()
            .with_program_store(|ast| ast.provenance(id).and_then(Provenance::span))
            .flatten()
            .or_else(|| db.program_now().provenance(id).and_then(Provenance::span))?;
        (span.file() != core_file).then_some(span)
    });
    let Some(target) = target else {
        return diagnostic;
    };
    diagnostic.map_spans(|span| {
        if span.file() == core_file {
            target
        } else {
            span
        }
    })
}

/// The uses of the spans of the expanded nodes of the program as it stands:
/// the key by which a diagnostic in expanded code is traced to its use
/// (decision 0034, §11). Every use of one operator expands to nodes with
/// the same spans, so the span alone is ambiguous; the span of an expanded
/// node carries its use as its tag ([`Span::tag`]), which decides.
pub(crate) struct ExpandedSpans {
    /// The uses whose expansions have an expression at each span, with the
    /// length of their chains of uses, in allocation order.
    uses: HashMap<Span, Vec<(usize, ExprId)>>,
}

impl ExpandedSpans {
    /// The uses of the spans of the expanded nodes of the program of `db`.
    pub(crate) fn new(db: &Database) -> Self {
        let ast = db.program_now();
        let mut uses: HashMap<Span, Vec<(usize, ExprId)>> = HashMap::new();
        for id in ast.all_exprs() {
            let Some(Provenance::Expanded {
                use_,
                span: Some(span),
                ..
            }) = ast.provenance(id)
            else {
                continue;
            };
            let found = uses.entry(*span).or_default();
            if !found.iter().any(|&(_, known)| known == *use_) {
                found.push((chain_of(ast, *use_).len(), *use_));
            }
        }
        Self { uses }
    }

    /// The innermost use to which a diagnostic whose primary label is
    /// `span` is traced, if `span` is the span of an expanded node: the use
    /// of its tag, the expansion the labeled node belongs to. A span
    /// without such a tag, such as one made from the tokens of a literal,
    /// is traced to the innermost of its uses, and among those to the one
    /// whose outermost use is written first, so that the trace never
    /// depends on the order in which the uses were expanded.
    fn use_at(&self, db: &Database, span: Span) -> Option<ExprId> {
        let uses = self.uses.get(&span)?;
        let ast = db.program_now();
        let tagged = span.tag().and_then(|tag| ast.expr_at(tag));
        if let Some(use_) = tagged.filter(|&use_| uses.iter().any(|&(_, known)| known == use_)) {
            return Some(use_);
        }
        uses.iter()
            .map(|&(level, use_)| {
                let written = chain_of(ast, use_)
                    .first()
                    .and_then(|&outermost| ast.provenance(outermost))
                    .and_then(Provenance::span)
                    .map(|span| (span.file(), span.range().start()));
                (Reverse(level), written, use_)
            })
            .min()
            .map(|(_, _, use_)| use_)
    }

    /// The outermost use, as written, of the expansion to which a
    /// diagnostic whose primary label is `span` is traced (see
    /// [`label_expanded`]), if `span` is the span of an expanded node: the
    /// use in whose body the expanded code runs.
    pub(crate) fn outermost_use_at(&self, db: &Database, span: Span) -> Option<ExprId> {
        let use_ = self.use_at(db, span)?;
        chain_of(db.program_now(), use_).first().copied()
    }
}

/// The expansion labels of every diagnostic of `diagnostics` whose primary
/// label lies in expanded code of the program (see [`with_labels`]),
/// after construction.
pub(crate) fn label_expanded(db: &Database, diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let spans = ExpandedSpans::new(db);
    if spans.uses.is_empty() {
        return diagnostics;
    }
    let ast = db.program_now();
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let Some(label) = diagnostic.primary_label().map(PrimaryLabel::span) else {
                return diagnostic;
            };
            let Some(use_) = spans.use_at(db, label) else {
                return diagnostic;
            };
            let chain = chain_of(ast, use_);
            let (outer, _) = chain.split_at(chain.len().saturating_sub(1));
            with_labels(db, diagnostic, use_, None, outer)
        })
        .collect()
}

/// `diagnostic`, the failure of a run that another diagnostic wraps (a
/// transformer run, [`failed_run`], or a hook or attribute run), with the
/// expansion labels if its primary label lies in expanded code, traced by
/// the tag of the label's span (decision 0034, §11; #537): a label in the
/// literal of one of `core`'s transformers moves to the use as written. The
/// wrapping diagnostic's primary label lies elsewhere, so
/// [`label_expanded`] does not trace it.
pub(crate) fn label_by_tag(db: &Database, diagnostic: Diagnostic) -> Diagnostic {
    let Some(tag) = diagnostic
        .primary_label()
        .and_then(|label| label.span().tag())
    else {
        return diagnostic;
    };
    let chain = db
        .construction()
        .with_program_store(|ast| ast.expr_at(tag).map(|use_| chain_of(ast, use_)))
        .flatten()
        .or_else(|| {
            let ast = db.program_now();
            ast.expr_at(tag).map(|use_| chain_of(ast, use_))
        });
    let Some((&use_, outer)) = chain.as_deref().and_then(<[ExprId]>::split_last) else {
        return diagnostic;
    };
    with_labels(db, diagnostic, use_, None, outer)
}

/// The uses from the outermost use to `use_`, outermost first.
fn chain_of(ast: &Ast, use_: ExprId) -> Vec<ExprId> {
    let mut chain = vec![use_];
    let mut current = use_;
    while chain.len() <= MAX_EXPANSION_DEPTH + 1 {
        let Some((outer, _, _)) = ast.provenance(current).and_then(Provenance::expansion) else {
            break;
        };
        chain.push(outer);
        current = outer;
    }
    chain.reverse();
    chain
}

/// The declarations that the operator import `import` brings, infix
/// before prefix, for hover and go-to-definition (decision 0034, §12):
/// the exported declarations of its symbol in the module it names.
pub(crate) fn imported_operators(db: &Database, import: ImportId) -> Vec<OperatorId> {
    let ast = db.ast();
    let Some(import) = ast.import(import).filter(|import| !import.is_erroneous()) else {
        return Vec::new();
    };
    let Some(symbol) = import.operator() else {
        return Vec::new();
    };
    let path = ModulePath::new(import.segments().iter().map(Ident::text));
    let Some(module) = ast.module_by_path(&path) else {
        return Vec::new();
    };
    [Fixity::Infix, Fixity::Prefix]
        .into_iter()
        .filter_map(|fixity| exported(ast, module, symbol, fixity))
        .collect()
}

/// The module that declares the operator `operator`.
pub(crate) fn module_of_operator(db: &Database, operator: OperatorId) -> Option<ModuleId> {
    operator_module(db.ast(), operator)
}

#[cfg(test)]
mod tests;
