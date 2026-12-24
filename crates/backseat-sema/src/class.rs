//! The checks of declared classes (decision 0020-classes-and-type-values,
//! §1, §3): the class's name in the file's namespace and its members' names
//! in its member namespace.
//!
//! The types of the fields are fixed once, when the construction reaches
//! them, and their diagnostics are those of the fixing (decision
//! 0021-reflection, §9; see [`evaluation::fields`](crate::evaluation::fields)).
//! The static functions of a class are checked like the functions of the
//! file root, each by its own check (see
//! [`resolve::check_declaration`](crate::resolve::check_declaration)), and
//! its class-level blocks are checked and run by the construction.

use backseat_ast::{ClassId, DeclId, MemberId};
use backseat_diagnostics::Diagnostic;

use crate::database::Database;
use crate::resolve::{check_member_name, check_name};
use crate::typeck;

/// Reports the problems of the names of the declared class `class`, in
/// member order: a duplicate class name (`E0004`), then for each field and
/// static function a duplicate member name (`E0004`): the later member in
/// member order is the duplicate (decision 0021-reflection, §12).
pub(crate) fn check(db: &Database, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(node) = ast.class(class).filter(|class| !class.is_anonymous()) else {
        return;
    };
    check_name(db, DeclId::Class(class), node.name(), diagnostics);
    for &member in node.members() {
        if let MemberId::Field(field) = member
            && let Some(name) = ast.field(field).and_then(backseat_ast::Field::name)
        {
            diagnostics.extend(check_member_name(db, class, member, name));
        }
    }
    typeck::check_anonymous_names(db, DeclId::Class(class), diagnostics);
}
