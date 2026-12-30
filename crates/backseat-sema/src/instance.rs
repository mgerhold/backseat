//! The static functions of created types (decision
//! 0022-factories-and-identity, §6) and the names that are printed against
//! the final state of an analysis (§9).
//!
//! # Static functions of created types
//!
//! A static function of an anonymous class exists once per type that the
//! class created: its signature is the one evaluated at the type's creation,
//! and its body is checked, evaluated and built for that type, with `Self`
//! denoting it. The database keeps one analysis per created type for the
//! bodies of its static functions, next to the analysis of the program
//! (see `Database::with_instance`); everything else is shared.
//!
//! A static function of a created type gets a BIR function ID from the
//! registry of the input revision ([`CreatedFunctions`]), above the IDs of
//! the program table, so that a running frame's `const fnN` names the same
//! function in every internal revision. The BIR program renumbers the
//! lowered ones after the declared functions (see `bir::program`).
//!
//! # Names printed at the end
//!
//! The name of a created type depends on the types that its class
//! expression created in the whole analysis (`#n`, §9), and the name of an
//! evaluation unit in a copy of injected code on the copies injected later.
//! Diagnostics and unit names therefore carry a marker for such a name
//! ([`Markers`]), which [`render`] replaces with the name as it stands when
//! the diagnostics or the units are reported: after the analysis, like the
//! names of a dump (decision 0020-classes-and-type-values, §11).
//!
//! In a project, the name of a declared class or function is a marker too
//! ([`Printed::Decl`]): a diagnostic names a declaration of the module that
//! holds its primary label by its plain name and a declaration of another
//! module by its path (decision 0025-modules-imports-and-the-scheduler, §10, owner
//! R9.14), and only [`render_diagnostic`] knows that label. Everything
//! else, a dump among them, prints the path ([`render`]).

use std::cell::RefCell;

use backseat_ast::{DeclId, FunctionId, ModuleId};
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::TypeHandle;
use backseat_ir::FuncId;

use crate::database::Database;
use crate::evaluation::EvaluationSite;

/// The first BIR function ID of the static functions of created types. The
/// program table numbers the functions from 0 and the extern functions from
/// `u32::MAX` down, both far from here.
const CREATED_BASE: u32 = 1 << 31;

/// The static functions of created types that have a BIR function ID, in
/// the order they got it, for the input revision.
#[derive(Default, Debug)]
pub(crate) struct CreatedFunctions {
    /// The function and type of each ID, by its offset from
    /// [`CREATED_BASE`].
    functions: RefCell<Vec<(FunctionId, TypeHandle)>>,
}

impl CreatedFunctions {
    /// The BIR function ID of the static function `function` of the
    /// created type `handle`, given on first use; `None` if the IDs are
    /// used up.
    pub(crate) fn id(&self, function: FunctionId, handle: TypeHandle) -> Option<FuncId> {
        let mut functions = self.functions.borrow_mut();
        let index = if let Some(index) = functions
            .iter()
            .position(|&known| known == (function, handle))
        {
            index
        } else {
            functions.push((function, handle));
            functions.len().checked_sub(1)?
        };
        let offset = u32::try_from(index).ok()?;
        CREATED_BASE.checked_add(offset).map(FuncId::new)
    }

    /// The static function and created type with the BIR function ID `id`,
    /// if it is one.
    pub(crate) fn get(&self, id: FuncId) -> Option<(FunctionId, TypeHandle)> {
        let offset = id.index().checked_sub(CREATED_BASE)?;
        let index = usize::try_from(offset).ok()?;
        self.functions.borrow().get(index).copied()
    }
}

/// The start of a marker.
const OPEN: char = '\u{E000}';
/// The end of a marker.
const CLOSE: char = '\u{E001}';

/// A name that is printed against the final state of an analysis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Printed {
    /// The name of a created type, `class@L:C#n`.
    Type(TypeHandle),
    /// The name of the evaluation unit of a site, in the body of a static
    /// function of a created type if that is given:
    /// `class@L:C#n::comptime@L:C#n`.
    Unit(EvaluationSite, Option<TypeHandle>),
    /// The name of a declaration of a module of a project: its plain name
    /// in a diagnostic about its own module, its path otherwise
    /// (`shapes::Point`).
    Decl(DeclId),
    /// The name of a built-in type of `core` (decision
    /// 0033-core-library-and-prelude, §9): its plain name where the prelude
    /// reaches it in the module of the diagnostic's primary label, and
    /// without a diagnostic module; `core::I32` where that module declares
    /// or imports the name.
    Builtin(&'static str),
}

/// The names that markers stand for, for the input revision.
#[derive(Default, Debug)]
pub(crate) struct Markers {
    /// The name of each marker, by its number.
    printed: RefCell<Vec<Printed>>,
}

impl Markers {
    /// The marker of `printed`, which [`render`] replaces with the name.
    pub(crate) fn marker(&self, printed: Printed) -> String {
        let mut list = self.printed.borrow_mut();
        let index = list
            .iter()
            .position(|&known| known == printed)
            .unwrap_or_else(|| {
                list.push(printed);
                list.len().saturating_sub(1)
            });
        format!("{OPEN}{index}{CLOSE}")
    }

    /// The name that the marker number `index` stands for.
    fn get(&self, index: usize) -> Option<Printed> {
        self.printed.borrow().get(index).copied()
    }
}

/// `text` with each marker replaced by the name it stands for, as it
/// stands now, with the path of every declaration.
pub(crate) fn render(db: &Database, text: &str) -> String {
    render_in(db, text, None)
}

/// `text` with each marker replaced by the name it stands for, as it
/// stands now, in a diagnostic about the module `context`, whose own
/// declarations are named by their plain names.
fn render_in(db: &Database, text: &str, context: Option<ModuleId>) -> String {
    let mut rendered = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(OPEN) {
        rendered.push_str(before);
        let Some((index, after)) = after.split_once(CLOSE) else {
            rendered.push(OPEN);
            rest = after;
            continue;
        };
        let printed = index
            .parse::<usize>()
            .ok()
            .and_then(|index| db.markers().get(index));
        match printed {
            Some(printed) => rendered.push_str(&name(db, printed, context)),
            None => rendered.push('?'),
        }
        rest = after;
    }
    rendered.push_str(rest);
    rendered
}

/// `diagnostic` with each marker of its texts replaced (see [`render`]),
/// declarations of the module of its primary label by their plain names.
pub(crate) fn render_diagnostic(db: &Database, diagnostic: Diagnostic) -> Diagnostic {
    let context = diagnostic
        .primary_label()
        .and_then(|label| db.module_of_file(label.span().file()));
    diagnostic.map_text(|text| render_in(db, text, context))
}

/// The name that `printed` stands for, as it stands now, in a diagnostic
/// about the module `context`.
fn name(db: &Database, printed: Printed, context: Option<ModuleId>) -> String {
    match printed {
        Printed::Decl(decl) => decl_name(db, decl, context).unwrap_or_else(|| "?".to_owned()),
        Printed::Builtin(name) => builtin_name(db, name, context),
        Printed::Type(handle) => db
            .creations()
            .name(db, handle)
            .unwrap_or_else(|| "?".to_owned()),
        // For a created type like the symbols of its static functions,
        // always with `#n` (decision 0022-factories-and-identity, §10); the
        // type's name carries the qualification of a project.
        Printed::Unit(site, instance) => instance.map_or_else(
            || crate::evaluation::printed_unit_name(db, site),
            |handle| {
                format!(
                    "{}::{}",
                    db.creations()
                        .numbered_name(db, handle)
                        .unwrap_or_else(|| "?".to_owned()),
                    crate::evaluation::local_unit_name(db, site)
                )
            },
        ),
    }
}

/// The name of the built-in type `name` of `core` in a diagnostic about the
/// module `context` (see [`Printed::Builtin`]).
fn builtin_name(db: &Database, name: &str, context: Option<ModuleId>) -> String {
    if context.is_some_and(|module| !db.prints_plain(module, name)) {
        format!("{}::{name}", backseat_library::CORE_MODULE)
    } else {
        name.to_owned()
    }
}

/// The name of the declaration `decl` in a diagnostic about the module
/// `context`: its plain name if it belongs to that module or the program
/// is a single file, its path otherwise.
fn decl_name(db: &Database, decl: DeclId, context: Option<ModuleId>) -> Option<String> {
    let ast = db.program_now();
    let name = ast.decl_name(decl)?.text();
    let module = ast.module_of(decl);
    let path = module
        .filter(|&module| Some(module) != context)
        .and_then(|module| ast.module_path(module))
        .filter(|path| !path.segments().is_empty());
    Some(path.map_or_else(
        || name.to_owned(),
        |path| format!("{}::{name}", path.segments().join("::")),
    ))
}

#[cfg(test)]
mod tests {
    use crate::module::AllModules;
    use backseat_ast::lower;
    use backseat_base::SourceMap;

    use super::*;

    #[test]
    fn created_functions_get_ids_above_the_program_table() {
        let mut sources = SourceMap::new();
        let text = "function f() ~> I32 { 0 }\nfunction g() ~> I32 { 0 }\n";
        let file = sources.add("test.bs", text).unwrap();
        let ast = lower(&backseat_syntax::parse(file, text).unwrap()).unwrap();
        let ids: Vec<FunctionId> = ast.all_functions().map(|(id, _)| id).collect();
        let handle = TypeHandle::new(7);
        let functions = CreatedFunctions::default();
        let id = functions.id(ids[0], handle).unwrap();
        assert_eq!(id, FuncId::new(CREATED_BASE));
        assert_eq!(
            functions.id(ids[1], handle),
            Some(FuncId::new(CREATED_BASE + 1))
        );
        assert_eq!(functions.id(ids[0], handle), Some(id));
        assert_eq!(functions.get(id), Some((ids[0], handle)));
        assert_eq!(functions.get(FuncId::new(3)), None);
        assert_eq!(functions.get(FuncId::new(CREATED_BASE + 2)), None);
    }
}
