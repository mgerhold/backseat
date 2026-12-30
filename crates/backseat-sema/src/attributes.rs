//! Attributes in the constructed program (decision 0036): the interim
//! diagnostics of the attributes that the parser accepts but that have no
//! meaning yet, and the intrinsic attributes outside `core`.
//!
//! Until class handlers exist (task 9b), a handler attribute on a declared
//! class, written or injected, is `E0023` (not supported yet), ``attribute
//! handlers are not supported yet`` (decision 0036, §18), labeled on the
//! attribute, from its first `[` to its last `]`, once per attribute. An
//! attribute with arguments has only the `E0023` of its arguments, which
//! the parser reports, and the other attributes of a function, an extern
//! declaration, a field or a static function have the `E0023` of their
//! position, which the parser reports as well.
//!
//! An `intrinsic::` attribute outside `core`, in every position that the
//! parser accepts, is `E0080` (an intrinsic declaration outside `core`),
//! labeled on its path, also with arguments (decision
//! 0033-core-library-and-prelude, §3; decision 0036, §14); those of `core`
//! are checked against the intrinsic table (see `crate::library`).

use backseat_ast::{AttributeId, ClassId, MemberId};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::not_supported_yet;

use crate::database::Database;
use crate::module::AllModules as _;
use crate::scope::program_functions;

/// The message of the interim `E0023` of a handler attribute on a class.
const HANDLER: &str = "attribute handlers are not supported yet";

/// The interim diagnostics of the attributes of the constructed program, in
/// the order of the declarations.
pub(crate) fn interim_diagnostics(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let mut diagnostics = Vec::new();
    for (class, _) in ast.all_classes() {
        class_attributes(db, class, &mut diagnostics);
    }
    for &class in db.body_scopes().anonymous_classes() {
        class_attributes(db, class, &mut diagnostics);
    }
    for function in program_functions(ast) {
        if let Some(function) = ast.function(function) {
            report(db, function.attributes(), false, &mut diagnostics);
        }
    }
    for (_, function) in ast.all_extern_functions() {
        report(db, function.attributes(), false, &mut diagnostics);
    }
    diagnostics
}

/// Reports the attributes of the class `class` (handler attributes on a
/// declared class) and those of its fields; its static functions are among
/// the [program's functions](program_functions) for a declared class, and
/// are reported here for an anonymous class.
fn class_attributes(db: &Database, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(node) = ast.class(class) else {
        return;
    };
    report(db, node.attributes(), true, diagnostics);
    for &member in node.members() {
        let attributes = match member {
            MemberId::Field(field) => ast.field(field).map(backseat_ast::Field::attributes),
            MemberId::Function(function) if node.is_anonymous() => ast
                .function(function)
                .map(backseat_ast::Function::attributes),
            MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
        };
        report(db, attributes.unwrap_or_default(), false, diagnostics);
    }
}

/// Reports the attributes `attributes` of one declaration or member: each
/// intrinsic attribute outside `core` (`E0080`), and each other attribute
/// without arguments if `handlers`, the attributes of a declared class.
fn report(
    db: &Database,
    attributes: &[AttributeId],
    handlers: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    for &id in attributes {
        let Some(attribute) = ast.attribute(id) else {
            continue;
        };
        if attribute.is_intrinsic() {
            // `E0080` outside `core`; `core`'s are checked against the
            // intrinsic table (decision 0033-core-library-and-prelude, §3).
            diagnostics.extend(crate::library::outside_core(db, id));
            continue;
        }
        if attribute.arguments().is_some() || !handlers {
            continue;
        }
        let message = HANDLER;
        let span = ast.provenance(id).and_then(|provenance| {
            provenance
                .span()
                .or_else(|| provenance.injection().map(|(_, call)| call))
        });
        if let Some(span) = span {
            diagnostics.push(not_supported_yet(message, span));
        }
    }
}
