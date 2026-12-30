//! Attributes in the constructed program (decision 0036-attributes): the
//! handlers that class attributes name, and the interim diagnostics of the
//! intrinsic attributes.
//!
//! # Handlers
//!
//! An attribute before a declared class, written or injected, whose path is
//! not `intrinsic::…` and that has no arguments, names a function that runs
//! as a "class complete" handler of the class: an **attribute run**
//! ([`crate::hooks`]; §10). At the class's event, before the module's hook
//! table, each such attribute is resolved in written order ([`resolve`],
//! §9): in the module of the class as it stands then, by ordinary lookup
//! like the argument of `on_class_complete`, also through a bound name of
//! injected code (decision 0035-hygiene-bound-names, §6). A failed lookup is
//! `E0005`, `E0066`, `E0067` or `E0068` on the path; a static function is
//! `E0023` (a path that is not called); an intrinsic, an extern function, a
//! class or another type is `E0074`. A path with an error of its own, or a
//! name of an unresolved import, adds nothing. The handler's signature is
//! checked after construction ([`crate::hooks::signature_diagnostics`]).
//!
//! # Interim diagnostics
//!
//! Until `core` exists (task 4), an `intrinsic::` attribute in any position
//! that the parser accepts is `E0023` (not supported yet), ``intrinsic
//! attributes are not supported yet`` (decision 0036, §18; decision 0033,
//! §3), labeled on the attribute, from its first `[` to its last `]`, once
//! per attribute. An attribute with arguments has only the `E0023` of its
//! arguments, which the parser reports, and the other attributes of a
//! function, an extern declaration, a field or a static function have the
//! `E0023` of their position, which the parser reports as well.

use backseat_ast::{Ast, AttributeId, ClassId, FunctionId, MemberId, NodeId};
use backseat_base::{ModulePath, Span};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::not_supported_yet;

use crate::database::{Database, Definition};
use crate::hygiene::Target;
use crate::initialization::{HANDLER_SIGNATURE, NOT_A_HANDLER};
use crate::module::AllModules as _;
use crate::qualified::{self, Qualified};
use crate::resolve::{UNRESOLVED_NAME, with_primary};
use crate::scope::{module_candidate, program_functions};

/// The message of the interim `E0023` of an intrinsic attribute.
const INTRINSIC: &str = "intrinsic attributes are not supported yet";

/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";

/// What the path of an attribute resolved to at its class's event.
pub(crate) struct Resolution {
    /// What each segment of the path named; `None` for a segment that
    /// named nothing or was not looked up.
    pub(crate) targets: Vec<Option<Target>>,
    /// The handler, or the problems of the path; none for a path whose
    /// error is reported elsewhere.
    pub(crate) handler: Result<FunctionId, Vec<Diagnostic>>,
}

/// The attributes of the class `class` that name handlers, in written
/// order (§10): none for an anonymous class; neither an `intrinsic::`
/// attribute, which runs no handler (§14), nor one with arguments, which is
/// not resolved (§5).
pub(crate) fn handler_attributes(ast: &Ast, class: ClassId) -> Vec<AttributeId> {
    let Some(node) = ast.class(class).filter(|node| !node.is_anonymous()) else {
        return Vec::new();
    };
    node.attributes()
        .iter()
        .copied()
        .filter(|&id| {
            ast.attribute(id).is_some_and(|attribute| {
                !attribute.is_intrinsic() && attribute.arguments().is_none()
            })
        })
        .collect()
}

/// Resolves the path of the attribute `attribute` of the class `class` in
/// the module of the class as it stands (see the
/// [module documentation](self)).
pub(crate) fn resolve(db: &Database, attribute: AttributeId, class: ClassId) -> Resolution {
    let ast = db.program_now();
    let module = ast.module_of(class);
    let span = path_span(db, attribute);
    let text = path_text(db, attribute);
    let segments = ast
        .attribute(attribute)
        .map_or(&[][..], backseat_ast::Attribute::path);
    let unresolved = |targets| Resolution {
        targets,
        handler: Err(Vec::new()),
    };
    // A bound name of injected code names its referent, which was resolved
    // where the literal is written (decision 0035-hygiene-bound-names, §6).
    if let Some(definition) = crate::hygiene::bound_definition(db, attribute.into()) {
        return Resolution {
            targets: vec![Some(Target::Definition(definition.clone()))],
            handler: handler_of(db, &definition, &text, span),
        };
    }
    let Some((first, rest)) = segments.split_first() else {
        return unresolved(Vec::new());
    };
    // A bound name without a referent was reported where it is written.
    if first.text().starts_with('#') {
        return unresolved(vec![None; segments.len()]);
    }
    let first_span = first.provenance().span();
    if rest.is_empty() {
        let name = first.text();
        return match module.and_then(|module| db.lookup_in_now(module, name)) {
            Some(definition) => Resolution {
                targets: vec![Some(Target::Definition(definition.clone()))],
                handler: handler_of(db, &definition, &text, span),
            },
            // A name of an unresolved import causes no further diagnostic.
            None if db.is_unresolved_import(module, name) => unresolved(vec![None]),
            None => Resolution {
                targets: vec![None],
                handler: Err(vec![undeclared(db, module, name, first_span)]),
            },
        };
    }
    let names: Vec<Option<(&str, Option<Span>)>> = rest
        .iter()
        .map(|segment| Some((segment.text(), segment.provenance().span())))
        .collect();
    let found = module_candidate(db, module, first.text());
    let Some(chain) =
        qualified::resolve_segments(db, (first.text(), first_span), &names, module, found)
    else {
        // Not module-qualified: a path on a name of the file, which names a
        // static function, or a first segment that names nothing.
        let definition = module.and_then(|module| db.lookup_in_now(module, first.text()));
        let mut targets = vec![definition.clone().map(Target::Definition)];
        targets.resize(segments.len(), None);
        return Resolution {
            targets,
            handler: Err(match definition {
                Some(_) => vec![not_called(span)],
                None if db.is_unresolved_import(module, first.text()) => Vec::new(),
                None => vec![undeclared(db, module, first.text(), first_span)],
            }),
        };
    };
    let mut targets = vec![Some(Target::Module(ModulePath::new([first.text()])))];
    targets.extend(chain.iter().map(|qualified| match qualified {
        Qualified::Module(path) => Some(Target::Module(path.clone())),
        Qualified::Decl(definition) => Some(Target::Definition(definition.clone())),
        Qualified::Error(_) | Qualified::Poisoned => None,
    }));
    targets.resize(segments.len(), None);
    let errors: Vec<Diagnostic> = chain
        .iter()
        .filter_map(|qualified| match qualified {
            Qualified::Error(diagnostic) => Some(diagnostic.clone()),
            Qualified::Module(_) | Qualified::Decl(_) | Qualified::Poisoned => None,
        })
        .collect();
    let handler = match chain.last() {
        // The module part ends before the last segment: a path on the
        // declaration it names, a static function.
        Some(Qualified::Decl(_)) if chain.len() < rest.len() => Err(vec![not_called(span)]),
        Some(Qualified::Decl(definition)) => handler_of(db, definition, &text, span),
        Some(Qualified::Module(_)) => Err(vec![with_primary(
            Diagnostic::error("modules are not values or types").with_code(NOT_SUPPORTED),
            span,
            "a module",
        )]),
        Some(Qualified::Error(_) | Qualified::Poisoned) | None => Err(errors),
    };
    Resolution { targets, handler }
}

/// The function that `definition`, named by the attribute whose path is
/// `text` at `span`, is, if it can be a handler (§9).
///
/// # Errors
///
/// Returns `E0023` for a static function and `E0074` for anything that is
/// no function.
fn handler_of(
    db: &Database,
    definition: &Definition,
    text: &str,
    span: Option<Span>,
) -> Result<FunctionId, Vec<Diagnostic>> {
    let message = match *definition {
        Definition::Function(function) => {
            let ast = db.program_now();
            return if matches!(ast.parent(function), Some(NodeId::Class(_))) {
                Err(vec![not_called(span)])
            } else {
                Ok(function)
            };
        }
        Definition::Intrinsic(intrinsic) => {
            format!("the intrinsic `{intrinsic}` cannot be an attribute handler")
        }
        Definition::ExternFunction(function) => format!(
            "the extern function `{}` cannot be an attribute handler",
            db.decl_marker(function.into())
                .unwrap_or_else(|| "?".to_owned())
        ),
        Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::AnonymousSelf(_)
        | Definition::Binding(_)
        | Definition::Param(_)
        | Definition::Group(_) => format!("the attribute `{text}` must name a function"),
    };
    Err(vec![with_primary(
        Diagnostic::error(message).with_code(NOT_A_HANDLER),
        span,
        HANDLER_SIGNATURE,
    )])
}

/// The diagnostic `E0023` for an attribute path at `span` that names a
/// static function: a path that is not called (decision
/// 0020-classes-and-type-values, §8).
fn not_called(span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error("paths that are not called are not supported yet")
            .with_code(NOT_SUPPORTED),
        span,
        "not called",
    )
}

/// The diagnostic `E0005` for the name `name` at `span` of an attribute's
/// path, which is not declared in the module `module`, with the help that
/// imports it.
fn undeclared(
    db: &Database,
    module: Option<backseat_ast::ModuleId>,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!("cannot find `{name}` in this file")).with_code(UNRESOLVED_NAME),
        span,
        "not declared",
    );
    crate::imports::with_import_help(db, diagnostic, module, name, "a value")
}

/// The span of the path of the attribute `attribute`, from its first
/// segment to its last, the label of the problems of its handler.
pub(crate) fn path_span(db: &Database, attribute: AttributeId) -> Option<Span> {
    let path = db.program_now().attribute(attribute)?.path();
    let first = path.first()?.provenance().span()?;
    let last = path.last()?.provenance().span()?;
    if first.file() != last.file() {
        return Some(first);
    }
    Some(Span::new(first.file(), first.range().cover(last.range())))
}

/// The span of the attribute `attribute`, from its first `[` to its last
/// `]`; for an attribute of injected tokens without source text, the
/// `inject` call.
pub(crate) fn attribute_span(db: &Database, attribute: AttributeId) -> Option<Span> {
    db.program_now()
        .provenance(attribute)
        .and_then(|provenance| {
            provenance
                .span()
                .or_else(|| provenance.injection().map(|(_, call)| call))
        })
}

/// The path of the attribute `attribute` as written, its segments joined by
/// `::`: `derive::add_fields`, `#add_fields` for a bound name.
pub(crate) fn path_text(db: &Database, attribute: AttributeId) -> String {
    db.program_now()
        .attribute(attribute)
        .map_or_else(|| "?".to_owned(), backseat_ast::Attribute::path_text)
}

/// The name of the attribute unit of `attribute` for `class`:
/// `Point::attribute@1:3`, `shapes::Point::attribute@1:3` in a project
/// (§11), at the position of the path in the file that holds it.
pub(crate) fn unit_name(db: &Database, attribute: AttributeId, class: ClassId) -> String {
    let ast = db.program_now();
    let lines = ast
        .attribute_path_start(attribute)
        .and_then(|span| db.line_index(span.file()));
    ast.attribute_unit_name(attribute, class, lines)
}

/// The interim diagnostics of the attributes of the constructed program, in
/// the order of the declarations.
pub(crate) fn interim_diagnostics(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let mut diagnostics = Vec::new();
    for (class, _) in ast.all_classes() {
        class_attributes(ast, class, &mut diagnostics);
    }
    for &class in db.body_scopes().anonymous_classes() {
        class_attributes(ast, class, &mut diagnostics);
    }
    for function in program_functions(ast) {
        if let Some(function) = ast.function(function) {
            report(ast, function.attributes(), &mut diagnostics);
        }
    }
    for (_, function) in ast.all_extern_functions() {
        report(ast, function.attributes(), &mut diagnostics);
    }
    diagnostics
}

/// Reports the intrinsic attributes of the class `class` and those of its
/// fields; its static functions are among the
/// [program's functions](program_functions) for a declared class, and are
/// reported here for an anonymous class.
fn class_attributes(ast: &Ast, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let Some(node) = ast.class(class) else {
        return;
    };
    report(ast, node.attributes(), diagnostics);
    for &member in node.members() {
        let attributes = match member {
            MemberId::Field(field) => ast.field(field).map(backseat_ast::Field::attributes),
            MemberId::Function(function) if node.is_anonymous() => ast
                .function(function)
                .map(backseat_ast::Function::attributes),
            MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
        };
        report(ast, attributes.unwrap_or_default(), diagnostics);
    }
}

/// Reports each intrinsic attribute among `attributes`, the attributes of
/// one declaration or member, that has no arguments.
fn report(ast: &Ast, attributes: &[AttributeId], diagnostics: &mut Vec<Diagnostic>) {
    for &id in attributes {
        let Some(attribute) = ast.attribute(id) else {
            continue;
        };
        if attribute.arguments().is_some() || !attribute.is_intrinsic() {
            continue;
        }
        let span = ast.provenance(id).and_then(|provenance| {
            provenance
                .span()
                .or_else(|| provenance.injection().map(|(_, call)| call))
        });
        if let Some(span) = span {
            diagnostics.push(not_supported_yet(INTRINSIC, span));
        }
    }
}
