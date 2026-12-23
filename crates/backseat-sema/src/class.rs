//! The checks of declared classes (decision 0020-classes-and-type-values,
//! §1, §3): the class's name in the file's namespace, its members' names in
//! its member namespace, the types of its fields and its class-level
//! compile-time blocks, which are not supported yet.
//!
//! The static functions of a class are checked like the functions of the
//! file root, each by its own check (see
//! [`resolve::check_declaration`](crate::resolve::check_declaration)).

use backseat_ast::{ClassId, DeclId, MemberId};
use backseat_diagnostics::Diagnostic;

use crate::construct::block_keyword_span;
use crate::database::Database;
use crate::resolve::{check_member_name, check_name, check_type, with_primary};

/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";

/// Reports the problems of the declared class `class`, in member order: a
/// duplicate class name (`E0004`), then for each field a duplicate member
/// name (`E0004`) and the problems of its type (`E0006`, `E0007`, and those
/// of a type position that is not a single name), and each class-level
/// compile-time block (`E0023`, until #336; owner preference 4 on #333),
/// whose body is neither checked nor run.
///
/// A field may have any type, a class included: fields have no values, so
/// `E0058` does not apply to them (§3). The value of a field type that
/// contains a call is evaluated as a site; its failure is reported by the
/// evaluation.
pub(crate) fn check(db: &Database, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(node) = ast.class(class).filter(|class| !class.is_anonymous()) else {
        return;
    };
    check_name(db, DeclId::Class(class), node.name(), diagnostics);
    for &member in node.members() {
        match member {
            MemberId::Field(field) => {
                let Some(field) = ast.field(field) else {
                    continue;
                };
                if let Some(name) = field.name() {
                    diagnostics.extend(check_member_name(db, class, member, name));
                }
                check_type(db, field.ty(), diagnostics);
            }
            MemberId::ComptimeBlock(block) => diagnostics.push(with_primary(
                Diagnostic::error("class-level compile-time blocks are not supported yet")
                    .with_code(NOT_SUPPORTED),
                block_keyword_span(db, block),
                "not supported yet",
            )),
            // Checked by its own check.
            MemberId::Function(_) => {}
        }
    }
}
