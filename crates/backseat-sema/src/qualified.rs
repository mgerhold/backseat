//! Module-qualified paths in code (decision
//! 0025-modules-imports-and-the-scheduler, §7): `census::count()`,
//! `p: shapes::Point;`, `shapes::Point::seen()`.
//!
//! A path `a::b::c` is a chain of [`Expr::Path`] nodes whose left sides are
//! type positions: the innermost path's left side is the name of the first
//! segment. The **first segment** is looked up both among the names of the
//! file (its declarations and imports, the prelude, and the
//! parameters, bindings and `Self` in scope) and among the top-level
//! modules:
//!
//! - only a name of the file: the path is a path on that name, as in
//!   Milestone 3b (decision 0020-classes-and-type-values, §8), and nothing
//!   here applies;
//! - only a module: the path is **module-qualified**; each further segment
//!   is looked up among the module's child modules and its written
//!   exported declarations, or, in the path's own module, among all of its
//!   declarations (owner R9.11). A child module continues the module part;
//!   a declaration ends it, and the path up to it denotes the declaration
//!   exactly as a plain name of it would. What follows is a path on the
//!   declaration;
//! - both: the ambiguity error `E0068`.
//!
//! A segment that names nothing is `E0066`, a declaration without `export`
//! of another module `E0067`, and a path that ends at a module is `E0023`.
//! Each of them gives the path the error type, so that its uses cause no
//! further diagnostics (§21, "Cascades"). In single-file mode there are no
//! modules, and no path is module-qualified.

use backseat_ast::{Ast, DeclId, Expr, ExprId, ImportId, ModuleId, NodeId, TypeExpr};
use backseat_base::{ModulePath, Span};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::imports::{
    RELATIVE, Step, decl_kind, definition, is_exported, missing_decl, no_module, not_exported,
    private_group, relative_path, segment as segment_step,
};
use crate::project::module_file_name;
use crate::resolve::{node_span, with_primary};

/// Code of the diagnostic for an ambiguous first segment.
pub(crate) const AMBIGUOUS: &str = "E0068";
/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";

/// What a path of the module part of a module-qualified path denotes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Qualified {
    /// A module; a path that ends here is `E0023`.
    Module(ModulePath),
    /// A declaration, which the path denotes as a plain name of it would.
    Decl(Definition),
    /// An error, reported at this path; the path has the error type.
    Error(Diagnostic),
    /// A path after an erroneous one: it has the error type, without a
    /// diagnostic of its own.
    Poisoned,
}

/// What the first segment of a path names among the names of the file
/// (see the [module documentation](self)).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Candidate {
    /// A declaration of the file.
    Decl(DeclId),
    /// An import of the file.
    Import(ImportId),
    /// A name of the prelude: a type or an intrinsic.
    Builtin(&'static str),
    /// A parameter or a compile-time binding in scope, with its node.
    Local(NodeId, &'static str),
}

/// The paths of the chain of `outer`, from the innermost out, whose
/// innermost left side is the first segment, with that segment's name and
/// node; `None` if the innermost left side is no name.
fn chain(ast: &Ast, outer: ExprId) -> Option<(Vec<ExprId>, &str, NodeId)> {
    let mut chain = Vec::new();
    let mut current = outer;
    let (first, first_node) = loop {
        let Some(Expr::Path { left, .. }) = ast.expr(current) else {
            return None;
        };
        chain.push(current);
        match ast.type_expr(*left)? {
            TypeExpr::Name(name) => break (name.as_str(), NodeId::from(*left)),
            TypeExpr::Expr(inner) if matches!(ast.expr(*inner), Some(Expr::Path { .. })) => {
                current = *inner;
            }
            TypeExpr::Expr(_) | TypeExpr::Error => return None,
        }
    };
    chain.reverse();
    Some((chain, first, first_node))
}

/// Resolves the module-qualified path whose outermost path is `outer`:
/// each path of its module part with what it denotes, from the innermost
/// path out, or `None` if `outer` is not module-qualified.
///
/// `candidate` looks up the first segment among the names of the file at
/// the node of the first segment; `own` is the module of `outer`
/// ([`Database::module_of_node`]).
pub(crate) fn resolve(
    db: &Database,
    outer: ExprId,
    own: Option<ModuleId>,
    candidate: &dyn Fn(&str, NodeId) -> Option<Candidate>,
) -> Option<Vec<(ExprId, Qualified)>> {
    let ast = db.program_now();
    let (chain, first, first_node) = chain(ast, outer)?;
    let first_span = ast
        .provenance(first_node)
        .and_then(backseat_ast::Provenance::span);
    let rest: Vec<Option<(&str, Option<Span>)>> = chain
        .iter()
        .map(|&path| match ast.expr(path) {
            Some(Expr::Path {
                name: Some(name), ..
            }) => Some((name.text(), name.provenance().span())),
            _ => None,
        })
        .collect();
    let found = candidate(first, first_node);
    let resolved = resolve_segments(db, (first, first_span), &rest, own, found)?;
    Some(chain.into_iter().zip(resolved).collect())
}

/// Resolves the module-qualified path whose first segment is `first`, the
/// name and its span, and whose further segments are `rest`: what each
/// path of its module part, up to and including each segment of `rest`,
/// denotes, from the innermost path out, or `None` if the path is not
/// module-qualified. A segment of `rest` that is `None` has no name, an
/// error-recovery artifact. The result is shorter than `rest` if the module
/// part ends at a declaration before the last segment.
///
/// `found` is what the first segment names among the names of the file;
/// `own` is the module of the path.
pub(crate) fn resolve_segments(
    db: &Database,
    (first, first_span): (&str, Option<Span>),
    rest: &[Option<(&str, Option<Span>)>],
    own: Option<ModuleId>,
    found: Option<Candidate>,
) -> Option<Vec<Qualified>> {
    let tree = db.tree();
    let is_module = tree.has_child(&ModulePath::empty(), first);
    // In a single file, `::` keeps its meaning of decision
    // 0020-classes-and-type-values, except after `core`, a top-level module
    // in both modes (decision 0033-core-library-and-prelude, §2).
    if tree.is_single_file() && !is_module {
        return None;
    }
    let mut resolved = Vec::new();
    let poison = |resolved: &mut Vec<Qualified>, from: usize, error: Diagnostic| {
        for index in from..rest.len() {
            resolved.push(if index == from {
                Qualified::Error(error.clone())
            } else {
                Qualified::Poisoned
            });
        }
    };
    match (found, is_module) {
        (Some(found), true) => {
            poison(&mut resolved, 0, ambiguous(db, first, first_span, found));
            return Some(resolved);
        }
        (None, false) if RELATIVE.contains(&first) => {
            poison(
                &mut resolved,
                0,
                relative_path("relative paths are not supported yet", first_span),
            );
            return Some(resolved);
        }
        (Some(_) | None, false) => return None,
        (None, true) => {}
    }
    let own_path = own.and_then(|module| db.ast().module_path(module).cloned());
    let mut at = ModulePath::new([first]);
    let outermost = rest.len().saturating_sub(1);
    for (index, segment) in rest.iter().enumerate() {
        let Some((text, span)) = *segment else {
            // A path without a name after `::` is an error-recovery
            // artifact, which the parser has reported.
            resolved.extend(std::iter::repeat_n(Qualified::Poisoned, rest.len() - index));
            return Some(resolved);
        };
        let step = if Some(&at) == own_path.as_ref() && !tree.has_child(&at, text) {
            // One's own module: every declaration, injected and private
            // ones included (owner R9.11).
            own.and_then(|module| db.declaration_now(module, text))
                .map_or(Step::Missing, Step::Decl)
        } else {
            segment_step(tree, db.ast(), &at, text)
        };
        match step {
            Step::Module(path_to) => {
                resolved.push(Qualified::Module(path_to.clone()));
                at = path_to;
            }
            Step::Decl(decl) => {
                let checked = Some(&at) == own_path.as_ref() || is_exported(db.ast(), decl);
                let Some(definition) = definition(db.ast(), decl).filter(|_| checked) else {
                    poison(
                        &mut resolved,
                        index,
                        not_exported(db, &at, decl, text, span),
                    );
                    return Some(resolved);
                };
                resolved.push(Qualified::Decl(definition));
                return Some(resolved);
            }
            Step::Missing if index == outermost => {
                // A precedence group is a declaration of its module (decision
                // 0032, §6), named by a path like the others: `core::Additive`
                // (decision 0033-core-library-and-prelude, §9).
                let group = tree.module(&at).and_then(|module| {
                    db.ast()
                        .precedence_decls(module)
                        .find(|(_, group)| group.name().text() == text)
                        .map(|(id, group)| (id, group.is_exported()))
                });
                match group {
                    Some((id, exported)) if exported || Some(&at) == own_path.as_ref() => {
                        resolved.push(Qualified::Decl(Definition::Group(id)));
                    }
                    Some((id, _)) => {
                        poison(&mut resolved, index, private_group(db, &at, id, text, span));
                    }
                    None => poison(&mut resolved, index, missing_decl(db, &at, text, span)),
                }
                return Some(resolved);
            }
            Step::Missing => {
                // A segment after which the path goes on may be a module or
                // a class; a name that starts with an uppercase letter can
                // only be a declaration (modules are lowercase, decision
                // 0025-modules-imports-and-the-scheduler, §4).
                let declaration = index == outermost || text.starts_with(char::is_uppercase);
                let error = if declaration {
                    missing_decl(db, &at, text, span)
                } else {
                    no_module(&at.child(text), span)
                };
                poison(&mut resolved, index, error);
                return Some(resolved);
            }
        }
    }
    Some(resolved)
}

/// The diagnostic `E0068` for the first segment `name` at `span`, which
/// names both the file's `found` and a top-level module (decision
/// 0025-modules-imports-and-the-scheduler, §7).
pub(crate) fn ambiguous(
    db: &Database,
    name: &str,
    span: Option<Span>,
    found: Candidate,
) -> Diagnostic {
    let mut diagnostic = with_primary(
        Diagnostic::error(format!("the name `{name}` is ambiguous")).with_code(AMBIGUOUS),
        span,
        "ambiguous",
    );
    let (note, help, at) = match found {
        Candidate::Decl(decl) => {
            let kind = decl_kind(decl);
            (
                format!("it can be the {kind} `{name}` of this file"),
                format!("rename the {kind} `{name}`"),
                db.program_now()
                    .decl_name(decl)
                    .and_then(|name| name.provenance().span()),
            )
        }
        Candidate::Import(import) => {
            let segments: Vec<&str> = db
                .ast()
                .import(import)
                .map(|import| {
                    import
                        .segments()
                        .iter()
                        .map(backseat_ast::Ident::text)
                        .collect()
                })
                .unwrap_or_default();
            (
                format!(
                    "it can be `{}`, which this file imports",
                    segments.join("::")
                ),
                format!("remove the import of `{name}`"),
                db.ast()
                    .import(import)
                    .and_then(|import| import.segments().last())
                    .and_then(|name| name.provenance().span()),
            )
        }
        Candidate::Builtin(kind) => (
            format!("it can be the built-in {kind} `{name}`"),
            format!("import the declarations you need from module `{name}`"),
            None,
        ),
        Candidate::Local(node, kind) => (
            format!("it can be the {kind} `{name}`"),
            format!("rename the {kind} `{name}`"),
            node_span(db, node),
        ),
    };
    diagnostic = diagnostic.with_note(note);
    if let Some(at) = at {
        diagnostic = diagnostic.with_secondary_label(at, "a name of this file");
    }
    let path = ModulePath::new([name]);
    let file = module_file_name(&path, db.tree().file(&path).is_some());
    diagnostic
        .with_note(format!("it can be the module `{name}` (`{file}`)"))
        .with_help(help)
}

/// Whether the expression `expr` is a name: a name expression, or a
/// module-qualified path that names a declaration, which denotes it as a
/// plain name of it would (decision 0025-modules-imports-and-the-scheduler,
/// §7; owner Q10). A check that decides on a name expression asks this
/// instead, so that the qualified form behaves like the imported one.
pub(crate) fn is_name(db: &Database, expr: ExprId) -> bool {
    match db.program_now().expr(expr) {
        Some(Expr::Name(_)) => true,
        Some(Expr::Path { .. }) => db.body_scopes().qualified_definition(expr).is_some(),
        Some(_) | None => false,
    }
}

/// The diagnostic `E0023` for the path `path`, which ends at a module
/// (decision 0025-modules-imports-and-the-scheduler, §7).
pub(crate) fn module_as_value(db: &Database, path: ExprId) -> Diagnostic {
    with_primary(
        Diagnostic::error("modules are not values or types").with_code(NOT_SUPPORTED),
        node_span(db, path.into()),
        "a module",
    )
}

/// The written text of the path `path` up to its name after `::`, the
/// segments joined by `::`, for messages about the declaration it names:
/// `census::count`.
pub(crate) fn path_text(db: &Database, path: ExprId) -> Option<String> {
    let ast = db.program_now();
    let mut segments = Vec::new();
    let mut current = path;
    loop {
        let Some(Expr::Path { left, name }) = ast.expr(current) else {
            return None;
        };
        segments.push(name.as_ref()?.text().to_owned());
        match ast.type_expr(*left)? {
            TypeExpr::Name(name) => {
                segments.push(name.clone());
                break;
            }
            TypeExpr::Expr(inner) => current = *inner,
            TypeExpr::Error => return None,
        }
    }
    segments.reverse();
    Some(segments.join("::"))
}
