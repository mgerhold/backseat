//! Bound names (decision 0035-hygiene-bound-names): the marked paths `#name`
//! and `#a::b` of token-sequence literals and the bound names of injected
//! code.
//!
//! - **Resolution** (§3): a marked path is resolved when the body that holds
//!   its literal is resolved ([`BodyScopes`](crate::scope::BodyScopes)), by
//!   the rules of the same name or path written at the literal's position:
//!   the names in scope there (`Self`, bindings and parameters), the
//!   module's declarations and imports, the prelude and
//!   module-qualified paths (decision 0025-modules-imports-and-the-scheduler,
//!   §7), whose `export` is checked at the literal's site (§5). The names
//!   after the first are looked up among the static functions of a class.
//!   The resolution reads the same keys as the same name written there
//!   (§10).
//! - **What may be bound** (§4): functions, extern functions, static
//!   functions, classes, built-in types and intrinsics. A parameter or a
//!   compile-time binding, also as the left side of a path, a module, and
//!   `Self` of an anonymous class are reported ([`check`]).
//! - **The bound token** (§6): a literal's evaluation makes each marked path
//!   one [bound name](backseat_syntax::SyntaxKind::BoundName) with its
//!   referent ([`Database::marked_referent`]), and injected code that holds
//!   it is resolved to its referent without a lookup
//!   ([`bound_definition`]).

use backseat_ast::{DeclId, ExprId, Ident, MarkedPath, NodeId, Referent};
use backseat_base::{ModulePath, Span};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::imports::{
    RELATIVE, Step, definition, is_exported, missing_decl, no_module, not_exported, private_group,
    relative_path, segment, written_group,
};
use crate::qualified::Candidate;
use crate::resolve::with_primary;
use crate::ty::Type;

/// Code of the diagnostic for a marker on something that cannot be bound.
const CANNOT_BE_BOUND: &str = "E0086";
/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";
/// Code of the diagnostic for a type position whose value is not a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for a path that names no static function.
const NO_STATIC_FUNCTION: &str = "E0059";

/// The note of `E0086` for a module.
const ONLY_DECLARATIONS: &str = "only functions, classes and intrinsics can be bound";

/// What a name of a marked path names, for the IDE services.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    /// A declaration, a parameter, a binding or a built-in name.
    Definition(Definition),
    /// A module.
    Module(ModulePath),
}

/// What a marked path resolves to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Outcome {
    /// What the whole path names: a referent, or a parameter, a binding or
    /// `Self` of an anonymous class, which [`check`] reports. A path on a
    /// parameter or binding is its first name.
    Found(Definition),
    /// A module (`E0086`).
    Module(ModulePath),
    /// The first name is not declared (`E0005`), named here.
    Undeclared(String),
    /// An error of the path itself, reported as it is.
    Error(Diagnostic),
    /// The first name is added by an unresolved import: it has no referent,
    /// and the import's error is reported.
    Unresolved,
}

/// The resolution of a marked path: what each of its names names, and what
/// the path resolves to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Resolution {
    /// What each name names, in order; `None` for a name that names nothing.
    pub(crate) targets: Vec<Option<Target>>,
    /// What the path resolves to.
    pub(crate) outcome: Outcome,
}

/// Resolves the marked path `marked` of the literal `literal`, where
/// `resolve` looks a name up at a node as a name written there and
/// `candidate` looks the first name of a path up among the names of the
/// file (see the [module documentation](self)).
pub(crate) fn resolve(
    db: &Database,
    literal: ExprId,
    marked: &MarkedPath,
    resolve: &dyn Fn(&str, NodeId) -> Option<Definition>,
    candidate: &dyn Fn(&str, NodeId) -> Option<Candidate>,
) -> Resolution {
    let segments = marked.segments();
    let mut targets = vec![None; segments.len()];
    let Some(first) = segments.first() else {
        return Resolution {
            targets,
            outcome: Outcome::Unresolved,
        };
    };
    let at = NodeId::from(literal);
    let name = first.text();
    let tree = db.tree();
    // In a single file, only `core` is a module (decision
    // 0033-core-library-and-prelude, §2).
    if segments.len() > 1 && (!tree.is_single_file() || tree.has_child(&ModulePath::empty(), name))
    {
        let found = candidate(name, at);
        let is_module = tree.has_child(&ModulePath::empty(), name);
        match (found, is_module) {
            (Some(found), true) => {
                let error = crate::qualified::ambiguous(db, name, span(first), found);
                return Resolution {
                    targets,
                    outcome: Outcome::Error(error),
                };
            }
            (None, false) if RELATIVE.contains(&name) => {
                let error = relative_path("relative paths are not supported yet", span(first));
                return Resolution {
                    targets,
                    outcome: Outcome::Error(error),
                };
            }
            (None, true) => {
                let outcome = qualified(db, literal, segments, &mut targets);
                return Resolution { targets, outcome };
            }
            (Some(_) | None, false) => {}
        }
    }
    let outcome = match resolve(name, at) {
        Some(definition) => {
            if let Some(target) = targets.first_mut() {
                *target = Some(Target::Definition(definition.clone()));
            }
            on_definition(db, definition, segments, 1, &mut targets)
        }
        None if db.is_unresolved_import(db.module_of_node(at), name) => Outcome::Unresolved,
        // A top-level module named alone cannot be bound (`E0086`).
        None if segments.len() == 1 && tree.has_child(&ModulePath::empty(), name) => {
            let module = ModulePath::new([name]);
            if let Some(target) = targets.first_mut() {
                *target = Some(Target::Module(module.clone()));
            }
            Outcome::Module(module)
        }
        None => Outcome::Undeclared(name.to_owned()),
    };
    Resolution { targets, outcome }
}

/// Resolves the module-qualified marked path with the names `segments`,
/// whose first name is a top-level module, of the literal `literal`, as
/// [`crate::qualified`] resolves a written path, and records what each name
/// names in `targets`.
fn qualified(
    db: &Database,
    literal: ExprId,
    segments: &[Ident],
    targets: &mut [Option<Target>],
) -> Outcome {
    let tree = db.tree();
    let own = db.module_of_node(literal);
    let own_path = own.and_then(|module| db.ast().module_path(module).cloned());
    let Some(first) = segments.first() else {
        return Outcome::Unresolved;
    };
    let mut at = ModulePath::new([first.text()]);
    if let Some(target) = targets.first_mut() {
        *target = Some(Target::Module(at.clone()));
    }
    for (index, name) in segments.iter().enumerate().skip(1) {
        let text = name.text();
        let step = if Some(&at) == own_path.as_ref() && !tree.has_child(&at, text) {
            // One's own module: every declaration, injected and private
            // ones included (decision 0025, owner R9.11).
            own.and_then(|module| db.declaration_now(module, text))
                .map_or(Step::Missing, Step::Decl)
        } else {
            segment(tree, db.ast(), &at, text)
        };
        match step {
            Step::Module(path) => {
                if let Some(target) = targets.get_mut(index) {
                    *target = Some(Target::Module(path.clone()));
                }
                at = path;
            }
            Step::Decl(decl) => {
                let checked = Some(&at) == own_path.as_ref() || is_exported(db.ast(), decl);
                let Some(definition) = definition(db.ast(), decl).filter(|_| checked) else {
                    return Outcome::Error(not_exported(db, &at, decl, text, span(name)));
                };
                if let Some(target) = targets.get_mut(index) {
                    *target = Some(Target::Definition(definition.clone()));
                }
                return on_definition(db, definition, segments, index + 1, targets);
            }
            Step::Missing => {
                // A precedence group is named by a path like a class
                // (decision 0032, §6), and a marker on it is `E0086`
                // (decision 0035, §4), as for the same path outside a
                // literal.
                if let Some((group, exported)) = tree
                    .module(&at)
                    .and_then(|module| written_group(db.ast(), module, text))
                {
                    if !exported && Some(&at) != own_path.as_ref() {
                        return Outcome::Error(private_group(db, &at, group, text, span(name)));
                    }
                    let definition = Definition::Group(group);
                    if let Some(target) = targets.get_mut(index) {
                        *target = Some(Target::Definition(definition.clone()));
                    }
                    return on_definition(db, definition, segments, index + 1, targets);
                }
                let declaration =
                    index + 1 == segments.len() || text.starts_with(char::is_uppercase);
                return Outcome::Error(if declaration {
                    missing_decl(db, &at, text, span(name))
                } else {
                    no_module(&at.child(text), span(name))
                });
            }
        }
    }
    Outcome::Module(at)
}

/// Resolves the names of `segments` from the index `next` on, after the
/// names before them named `definition`: each is a static function of the
/// class before it (decision 0020-classes-and-type-values, §8). Records
/// what each name names in `targets`.
fn on_definition(
    db: &Database,
    definition: Definition,
    segments: &[Ident],
    next: usize,
    targets: &mut [Option<Target>],
) -> Outcome {
    let mut current = definition;
    for (index, name) in segments.iter().enumerate().skip(next) {
        let before = segments.get(index - 1).map_or("?", Ident::text);
        let previous = segments
            .get(index - 1)
            .and_then(|previous| previous.provenance().span());
        match current {
            Definition::Class(class) => match db.member_now(class, name.text()) {
                Some(backseat_ast::MemberId::Function(function)) => {
                    current = Definition::Function(function);
                    if let Some(target) = targets.get_mut(index) {
                        *target = Some(Target::Definition(current.clone()));
                    }
                }
                member => {
                    let type_name = crate::database::type_name(db, &Type::Class(class))
                        .unwrap_or_else(|| before.to_owned());
                    let mut diagnostic = with_primary(
                        Diagnostic::error(format!(
                            "no static function `{}` in class `{type_name}`",
                            name.text()
                        ))
                        .with_code(NO_STATIC_FUNCTION),
                        span(name),
                        &format!("not a static function of `{type_name}`"),
                    );
                    if let Some(backseat_ast::MemberId::Field(_)) = member {
                        diagnostic = diagnostic.with_note(format!(
                            "`{}` is a field of `{type_name}`, not a static function",
                            name.text()
                        ));
                    }
                    return Outcome::Error(diagnostic);
                }
            },
            Definition::BuiltinType(ty) => {
                let type_name =
                    crate::database::type_name(db, &ty).unwrap_or_else(|| "?".to_owned());
                return Outcome::Error(
                    with_primary(
                        Diagnostic::error(format!("type `{type_name}` has no static functions"))
                            .with_code(NO_STATIC_FUNCTION),
                        span(name),
                        &format!("not a static function of `{type_name}`"),
                    )
                    .with_note("only classes have static functions"),
                );
            }
            // A path on a parameter or binding is a dependent path, and its
            // first name is reported (decision 0035, §4).
            Definition::Param(_)
            | Definition::Binding(_)
            | Definition::AnonymousSelf(_)
            | Definition::Group(_) => {
                return Outcome::Found(current);
            }
            Definition::Function(_) | Definition::ExternFunction(_) | Definition::Intrinsic(_) => {
                let (found, label) = match &current {
                    Definition::Intrinsic(intrinsic) => (
                        format!("intrinsic `{intrinsic}`"),
                        "expected a type, found an intrinsic",
                    ),
                    Definition::Function(_)
                    | Definition::ExternFunction(_)
                    | Definition::BuiltinType(_)
                    | Definition::Class(_)
                    | Definition::Binding(_)
                    | Definition::Param(_)
                    | Definition::AnonymousSelf(_)
                    | Definition::Group(_) => (
                        format!("function `{before}`"),
                        "expected a type, found a function",
                    ),
                };
                return Outcome::Error(with_primary(
                    Diagnostic::error(format!("expected a type, found {found}"))
                        .with_code(NOT_A_TYPE),
                    previous,
                    label,
                ));
            }
        }
    }
    Outcome::Found(current)
}

/// The source span of the name `name`.
const fn span(name: &Ident) -> Option<Span> {
    name.provenance().span()
}

/// Reports the problems of the marked paths of the literal `literal` (see
/// the [module documentation](self)): a name that is not declared
/// (`E0005`), the errors of the path, and a marker on something that cannot
/// be bound (`E0086`, or `E0023` for `Self` of an anonymous class).
pub(crate) fn check(db: &Database, literal: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    let Some(backseat_ast::Expr::TokenSequence(tokens)) = db.program_now().expr(literal) else {
        return;
    };
    for (index, marked) in tokens.marked_paths().iter().enumerate() {
        let Some(resolution) = db.body_scopes().marked(literal, index) else {
            continue;
        };
        let at = marked.provenance().span();
        let diagnostic = match &resolution.outcome {
            Outcome::Found(definition) => cannot_bind(db, definition, marked, at),
            Outcome::Module(path) => Some(
                with_primary(
                    Diagnostic::error(format!("the module `{path}` cannot be bound"))
                        .with_code(CANNOT_BE_BOUND),
                    at,
                    "a module",
                )
                .with_note(ONLY_DECLARATIONS),
            ),
            Outcome::Undeclared(name) => {
                Some(crate::resolve::unresolved_name(db, literal, name, at))
            }
            Outcome::Error(diagnostic) => Some(diagnostic.clone()),
            Outcome::Unresolved => None,
        };
        diagnostics.extend(diagnostic);
    }
}

/// The diagnostic for the marked path `marked` at `at` that names
/// `definition`, if it cannot be bound: `E0086` for a parameter, a
/// compile-time binding or a precedence group, `E0023` for `Self` of an
/// anonymous class.
fn cannot_bind(
    db: &Database,
    definition: &Definition,
    marked: &MarkedPath,
    at: Option<Span>,
) -> Option<Diagnostic> {
    let name = marked.segments().first().map_or("?", Ident::text);
    let (kind, node): (&str, NodeId) = match definition {
        Definition::Param(param) => ("parameter", (*param).into()),
        Definition::Binding(binding) => ("compile-time binding", (*binding).into()),
        Definition::AnonymousSelf(_) => {
            return Some(with_primary(
                Diagnostic::error("binding `Self` of an anonymous class is not supported yet")
                    .with_code(NOT_SUPPORTED),
                at,
                "not supported yet",
            ));
        }
        // A group is named like a module, by its path as written, with the
        // note of §4 and no help (decision 0035 §16).
        Definition::Group(_) => {
            let group = marked
                .segments()
                .iter()
                .map(Ident::text)
                .collect::<Vec<_>>()
                .join("::");
            return Some(
                with_primary(
                    Diagnostic::error(format!("the precedence group `{group}` cannot be bound"))
                        .with_code(CANNOT_BE_BOUND),
                    at,
                    "a precedence group",
                )
                .with_note(ONLY_DECLARATIONS),
            );
        }
        Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::Intrinsic(_) => return None,
    };
    let mut diagnostic = with_primary(
        Diagnostic::error(format!("the {kind} `{name}` cannot be bound"))
            .with_code(CANNOT_BE_BOUND),
        at,
        "cannot be bound",
    );
    // The parameter's name, or the binding, whose span is its name.
    let declared = match definition {
        Definition::Param(param) => db
            .program_now()
            .param(*param)
            .and_then(backseat_ast::Param::name)
            .and_then(|name| name.provenance().span()),
        Definition::Binding(_)
        | Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::Intrinsic(_)
        | Definition::Group(_)
        | Definition::AnonymousSelf(_) => crate::resolve::node_span(db, node),
    };
    if let Some(declared) = declared {
        diagnostic = diagnostic.with_secondary_label(declared, "declared here");
    }
    Some(
        diagnostic
            .with_note(format!(
                "a {kind} has no meaning where the code is inserted"
            ))
            .with_help(format!("insert its value with `$({name})`")),
    )
}

/// The referent of a marked path that resolved to `outcome`, if it can be
/// bound (§4).
pub(crate) fn referent(outcome: &Outcome) -> Option<Referent> {
    let Outcome::Found(definition) = outcome else {
        return None;
    };
    match definition {
        Definition::Function(function) => Some(Referent::Function(*function)),
        Definition::ExternFunction(function) => Some(Referent::ExternFunction(*function)),
        Definition::Class(class) => Some(Referent::Class(*class)),
        // A built-in type or intrinsic is bound by the name of its
        // declaration in `core` (decision 0033-core-library-and-prelude, §3).
        definition @ (Definition::BuiltinType(_) | Definition::Intrinsic(_)) => Some(
            Referent::Builtin(crate::library::entry_of(definition)?.name().to_owned()),
        ),
        Definition::Param(_)
        | Definition::Binding(_)
        | Definition::AnonymousSelf(_)
        | Definition::Group(_) => None,
    }
}

/// What the bound name `node` of injected code denotes: its referent,
/// without a lookup at the insertion site (§6), or `None` if `node` is no
/// bound name.
pub(crate) fn bound_definition(db: &Database, node: NodeId) -> Option<Definition> {
    Some(match db.program_now().referent(node)? {
        Referent::Function(function) => Definition::Function(*function),
        Referent::ExternFunction(function) => Definition::ExternFunction(*function),
        Referent::Class(class) => Definition::Class(*class),
        Referent::Builtin(name) => db.core_declaration_now(name)?,
    })
}

/// The name of the referent of the bound name `node` in a semantic message
/// (§7, owner D9): the marker of the declaration, which a diagnostic about
/// another module prints as its path (decision 0025, R9.14), or a built-in
/// name as written. `None` if `node` is no bound name.
pub(crate) fn bound_name(db: &Database, node: NodeId) -> Option<String> {
    match db.program_now().referent(node)? {
        Referent::Function(function) => db.function_name_now(*function),
        Referent::ExternFunction(function) => db.decl_marker(DeclId::ExternFunction(*function)),
        Referent::Class(class) => db.decl_marker(DeclId::Class(*class)),
        Referent::Builtin(name) => Some(name.clone()),
    }
}
