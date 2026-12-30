//! The core library `core` in every program (decision
//! 0033-core-library-and-prelude, §2–§4, §9): its module, the table of
//! intrinsics that its intrinsic declarations are checked against, the
//! prelude of names, and the diagnostics of intrinsic attributes and
//! functions without a body.
//!
//! # The module
//!
//! The embedded sources of `backseat-library` are mounted as the module
//! `core` of every program, in projects and in single-file mode
//! ([`Project`](crate::Project)): its file is added after the program's
//! own files, and it takes its place in module-path order like a top-level
//! module. `core` has no prelude itself; its own declarations are active in
//! it. Any lexical, syntax or semantic diagnostic of `core`'s sources, and
//! every failed check of an intrinsic declaration, is an internal compiler
//! error (`E0034`, [`as_internal_error`]), never a user diagnostic.
//!
//! # Intrinsic declarations
//!
//! `core` declares the built-in types and the intrinsics with the attribute
//! `[[intrinsic::<name>]]` (decision 0033, §3; decision 0036, §14): an
//! intrinsic type as `class Name;`, an intrinsic function without a body,
//! with a signature (`function read_env(name: TokenSequence) ~> I32;`) or,
//! for `Memoize` and `on_class_complete`, without one. Each is checked
//! against the compiler's [table](TABLE): the name is in the table, kind and
//! declared name match the entry, and the written signature has the
//! entry's parameter types (in order) and return type; parameter names are
//! free. Every entry is declared exactly once. In `core`, an `intrinsic::`
//! attribute together with another attribute, on a declaration that the
//! table does not allow (a field, a static function, an extern
//! declaration, a class with a body), twice on one declaration or with
//! arguments is `E0034` as well.
//!
//! A valid intrinsic declaration denotes the built-in type or the
//! intrinsic ([`Definition::BuiltinType`], [`Definition::Intrinsic`]),
//! wherever its name is found: in `core`, through the prelude, an import or
//! a path (`same_type(I32, core::I32)` is 1). An intrinsic type is no user
//! class (no fields, static functions, event or hooks), and an intrinsic
//! function has no BIR body and no BIR function ID.
//!
//! # The prelude
//!
//! A plain name is looked up among the module's declarations and imports,
//! then in the prelude: everything that `core` exports (decision 0033, §4,
//! §9). Declarations and imports shadow prelude names silently. `core`
//! itself has no prelude.
//!
//! # Diagnostics
//!
//! - `E0080` (an intrinsic declaration outside `core`): an `intrinsic::`
//!   attribute in any other module or a single file, in every position that
//!   the parser accepts, labeled on the attribute's path; the declaration
//!   it is attached to declares nothing further, so a function without a
//!   body gets no `E0081`.
//! - `E0081` (a function without a body): a top-level function that ends in
//!   `;` and is not an intrinsic declaration of `core`, labeled on the `;`.

use std::collections::HashMap;

use backseat_ast::{Ast, AttributeId, DeclId, MemberId, ModuleId, TypeExpr};
use backseat_base::{ModulePath, Span};
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;

use crate::database::{Database, Definition};
use crate::ty::Type;

/// Code of the diagnostic for an internal compiler error.
pub(crate) const INTERNAL_COMPILER_ERROR: &str = "E0034";
/// Code of the diagnostic for an intrinsic attribute outside `core`.
const INTRINSIC_OUTSIDE_CORE: &str = "E0080";
/// Code of the diagnostic for a function without a body.
const FUNCTION_WITHOUT_BODY: &str = "E0081";

/// The note of an internal compiler error.
const BUG_NOTE: &str = "this is a bug in the Backseat compiler";

/// The path of the module of the core library, `core`.
pub(crate) fn core_path() -> ModulePath {
    ModulePath::new([backseat_library::CORE_MODULE])
}

/// An internal compiler error about the core library (`E0034`, decision
/// 0033-core-library-and-prelude, §2) with `message`, labeled at `span` if
/// given.
pub(crate) fn internal_error(message: &str, span: Option<Span>) -> Diagnostic {
    let diagnostic = Diagnostic::error(format!(
        "internal compiler error in the `core` library: {message}"
    ))
    .with_code(INTERNAL_COMPILER_ERROR)
    .with_note(BUG_NOTE);
    match span {
        Some(span) => diagnostic.with_primary_span(span),
        None => diagnostic,
    }
}

/// The diagnostic `diagnostic` of `core`'s sources as an internal compiler
/// error (`E0034`): its message after the prefix, its primary label kept.
pub(crate) fn as_internal_error(diagnostic: Diagnostic) -> Diagnostic {
    if diagnostic
        .code()
        .is_some_and(|code| code.as_str() == INTERNAL_COMPILER_ERROR)
    {
        return diagnostic;
    }
    let code = diagnostic
        .code()
        .map_or_else(String::new, |code| format!(" ({})", code.as_str()));
    internal_error(
        &format!("{}{code}", diagnostic.message()),
        diagnostic
            .primary_label()
            .map(backseat_diagnostics::PrimaryLabel::span),
    )
}

/// What an entry of the intrinsic table declares.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// A built-in type, declared `class Name;`.
    Type(Type),
    /// An intrinsic function declared with a signature: its parameter
    /// types, in order, and its return type.
    Function(Intrinsic, &'static [Type], Type),
    /// An intrinsic function declared without a signature, whose signature
    /// depends on the call (`Memoize`, `on_class_complete`).
    Unsigned(Intrinsic),
}

/// An entry of the intrinsic table: the name of the intrinsic and what it
/// declares.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Entry {
    /// The name, which is also the declared name.
    name: &'static str,
    /// What the declaration declares.
    kind: Kind,
}

impl Entry {
    /// The name of the intrinsic.
    pub(crate) const fn name(&self) -> &'static str {
        self.name
    }

    /// What a valid declaration of the entry denotes.
    fn definition(&self) -> Definition {
        match &self.kind {
            Kind::Type(ty) => Definition::BuiltinType(ty.clone()),
            Kind::Function(intrinsic, ..) | Kind::Unsigned(intrinsic) => {
                Definition::Intrinsic(*intrinsic)
            }
        }
    }
}

/// The parameters of the arithmetic intrinsics.
const TWO_I32: &[Type] = &[Type::I32, Type::I32];
/// The parameters of the reflection intrinsics with an index.
const TYPE_AND_INDEX: &[Type] = &[Type::Type, Type::I32];

/// The table of intrinsics (decision 0033-core-library-and-prelude, §3):
/// the four built-in types, the eight intrinsics of decisions 0015, 0016,
/// 0021, 0022 and 0026 and the four arithmetic intrinsics (§5), each
/// declared exactly once in `core`.
pub(crate) static TABLE: [Entry; 16] = [
    Entry {
        name: "I32",
        kind: Kind::Type(Type::I32),
    },
    Entry {
        name: "Unit",
        kind: Kind::Type(Type::Unit),
    },
    Entry {
        name: "TokenSequence",
        kind: Kind::Type(Type::TokenSequence),
    },
    Entry {
        name: "Type",
        kind: Kind::Type(Type::Type),
    },
    Entry {
        name: "read_env",
        kind: Kind::Function(Intrinsic::ReadEnv, &[Type::TokenSequence], Type::I32),
    },
    Entry {
        name: "inject",
        kind: Kind::Function(Intrinsic::Inject, &[Type::TokenSequence], Type::Unit),
    },
    Entry {
        name: "field_count",
        kind: Kind::Function(Intrinsic::FieldCount, &[Type::Type], Type::I32),
    },
    Entry {
        name: "FieldType",
        kind: Kind::Function(Intrinsic::FieldType, TYPE_AND_INDEX, Type::Type),
    },
    Entry {
        name: "field_name",
        kind: Kind::Function(Intrinsic::FieldName, TYPE_AND_INDEX, Type::TokenSequence),
    },
    Entry {
        name: "same_type",
        kind: Kind::Function(Intrinsic::SameType, &[Type::Type, Type::Type], Type::I32),
    },
    Entry {
        name: "Memoize",
        kind: Kind::Unsigned(Intrinsic::Memoize),
    },
    Entry {
        name: "on_class_complete",
        kind: Kind::Unsigned(Intrinsic::OnClassComplete),
    },
    Entry {
        name: "add_i32",
        kind: Kind::Function(Intrinsic::AddI32, TWO_I32, Type::I32),
    },
    Entry {
        name: "sub_i32",
        kind: Kind::Function(Intrinsic::SubI32, TWO_I32, Type::I32),
    },
    Entry {
        name: "mul_i32",
        kind: Kind::Function(Intrinsic::MulI32, TWO_I32, Type::I32),
    },
    Entry {
        name: "neg_i32",
        kind: Kind::Function(Intrinsic::NegI32, &[Type::I32], Type::I32),
    },
];

/// The entry of the table named `name`.
pub(crate) fn entry(name: &str) -> Option<&'static Entry> {
    TABLE.iter().find(|entry| entry.name == name)
}

/// The entry of the table that a valid declaration denotes as `definition`,
/// a built-in type or an intrinsic.
pub(crate) fn entry_of(definition: &Definition) -> Option<&'static Entry> {
    TABLE.iter().find(|entry| &entry.definition() == definition)
}

/// Whether `module` of `ast` is the module of the core library.
pub(crate) fn is_core(ast: &Ast, module: ModuleId) -> bool {
    ast.module_path(module)
        .is_some_and(|path| *path == core_path())
}

/// The module of the core library in `ast`, if it is mounted.
pub(crate) fn core_module(ast: &Ast) -> Option<ModuleId> {
    ast.module_by_path(&core_path())
}

/// The intrinsic attributes of `attributes` in `ast`, with their IDs.
fn intrinsic_attributes(ast: &Ast, attributes: &[AttributeId]) -> Vec<AttributeId> {
    attributes
        .iter()
        .copied()
        .filter(|&id| {
            ast.attribute(id)
                .is_some_and(backseat_ast::Attribute::is_intrinsic)
        })
        .collect()
}

/// The attributes of the module-level declaration `decl` of `ast`.
fn decl_attributes(ast: &Ast, decl: DeclId) -> &[AttributeId] {
    match decl {
        DeclId::Function(id) => ast
            .function(id)
            .map_or(&[][..], backseat_ast::Function::attributes),
        DeclId::ExternFunction(id) => ast
            .extern_function(id)
            .map_or(&[][..], backseat_ast::ExternFunction::attributes),
        DeclId::Class(id) => ast
            .class(id)
            .map_or(&[][..], backseat_ast::Class::attributes),
        DeclId::ComptimeBlock(_) => &[],
    }
}

/// The type that the type position `type_expr` of `core` names, a type of
/// the table: `core`'s sources name the built-in types by their plain
/// names, which are `core`'s own declarations.
fn table_type(ast: &Ast, type_expr: backseat_ast::TypeExprId) -> Option<Type> {
    let TypeExpr::Name(name) = ast.type_expr(type_expr)? else {
        return None;
    };
    match &entry(name)?.kind {
        Kind::Type(ty) => Some(ty.clone()),
        Kind::Function(..) | Kind::Unsigned(_) => None,
    }
}

/// Checks the intrinsic declaration `decl` of `core` in `ast`, which has
/// intrinsic attributes: its entry, or why it is no valid declaration of
/// one.
fn check_decl(ast: &Ast, decl: DeclId) -> Result<&'static Entry, String> {
    let attributes = decl_attributes(ast, decl);
    let intrinsic = intrinsic_attributes(ast, attributes);
    let [id] = intrinsic.as_slice() else {
        return Err("a declaration has more than one intrinsic attribute".to_owned());
    };
    if attributes.len() > 1 {
        return Err("an intrinsic attribute is combined with another attribute".to_owned());
    }
    let attribute = ast
        .attribute(*id)
        .ok_or_else(|| "an attribute does not exist".to_owned())?;
    if attribute.arguments().is_some() {
        return Err("an intrinsic attribute has arguments".to_owned());
    }
    let path = attribute.path_text();
    let [_, name] = attribute.path() else {
        return Err(format!("`{path}` names no intrinsic"));
    };
    let entry = entry(name.text()).ok_or_else(|| format!("`{path}` names no intrinsic"))?;
    let declared = ast.decl_name(decl).map(backseat_ast::Ident::text);
    if declared != Some(entry.name) {
        return Err(format!(
            "the intrinsic `{}` is declared with the name `{}`",
            entry.name,
            declared.unwrap_or("?")
        ));
    }
    match (&entry.kind, decl) {
        (Kind::Type(_), DeclId::Class(class)) => {
            if !ast
                .class(class)
                .is_some_and(backseat_ast::Class::is_shorthand)
            {
                return Err(format!(
                    "the intrinsic type `{}` is not declared `class {};`",
                    entry.name, entry.name
                ));
            }
        }
        (Kind::Function(_, params, result), DeclId::Function(function)) => {
            let node = ast
                .function(function)
                .ok_or_else(|| "a function does not exist".to_owned())?;
            if node.has_body() || !node.has_signature() {
                return Err(format!(
                    "the intrinsic `{}` is not declared with a signature and without a body",
                    entry.name
                ));
            }
            let written: Vec<Option<Type>> = ast
                .param_list(node.params())
                .map(|list| {
                    list.params()
                        .iter()
                        .map(|&param| table_type(ast, ast.param(param)?.ty()))
                        .collect()
                })
                .unwrap_or_default();
            let expected: Vec<Option<Type>> = params.iter().cloned().map(Some).collect();
            if written != expected || table_type(ast, node.return_type()).as_ref() != Some(result) {
                return Err(format!(
                    "the signature of the intrinsic `{}` does not match the table",
                    entry.name
                ));
            }
        }
        (Kind::Unsigned(_), DeclId::Function(function)) => {
            if ast
                .function(function)
                .is_none_or(|node| node.has_body() || node.has_signature())
            {
                return Err(format!(
                    "the intrinsic `{}` is not declared without a signature and a body",
                    entry.name
                ));
            }
        }
        _ => {
            return Err(format!(
                "the intrinsic `{}` is declared as the wrong kind of declaration",
                entry.name
            ));
        }
    }
    Ok(entry)
}

/// The built-in type or intrinsic that the module-level declaration `decl`
/// of the module `module` of `ast` denotes, if it is a valid intrinsic
/// declaration of `core`.
pub(crate) fn intrinsic_definition(
    ast: &Ast,
    module: ModuleId,
    decl: DeclId,
) -> Option<Definition> {
    if !is_core(ast, module) || intrinsic_attributes(ast, decl_attributes(ast, decl)).is_empty() {
        return None;
    }
    check_decl(ast, decl).ok().map(Entry::definition)
}

/// The declaration of `core` in `ast` that declares the built-in type or
/// intrinsic `definition`, for its location and documentation.
pub(crate) fn declaration_of(ast: &Ast, definition: &Definition) -> Option<DeclId> {
    let core = core_module(ast)?;
    ast.decls(core)
        .find(|&decl| intrinsic_definition(ast, core, decl).as_ref() == Some(definition))
}

/// The span of the name of the declaration of the intrinsic function
/// `intrinsic` in `core`, for the label ``intrinsic declared here``.
pub(crate) fn intrinsic_name_span(db: &Database, intrinsic: Intrinsic) -> Option<Span> {
    match declaration_of(db.program_now(), &Definition::Intrinsic(intrinsic))? {
        DeclId::Function(function) => {
            crate::resolve::callable_name_span(db, crate::ty::Callable::Function(function))
        }
        DeclId::ExternFunction(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_) => None,
    }
}

/// The span of the path of the attribute `attribute` of `ast`, from its
/// first segment to its last; else the attribute's.
fn path_span(ast: &Ast, attribute: AttributeId) -> Option<Span> {
    let node = ast.attribute(attribute)?;
    let first = node.path().first()?.provenance().span();
    let last = node.path().last()?.provenance().span();
    match (first, last) {
        (Some(first), Some(last)) if first.file() == last.file() => {
            Some(Span::new(first.file(), first.range().cover(last.range())))
        }
        _ => ast.provenance(attribute).and_then(|provenance| {
            provenance
                .span()
                .or_else(|| provenance.injection().map(|(_, call)| call))
        }),
    }
}

/// The checks of `core`'s intrinsic declarations in the input of `db`
/// (decision 0033-core-library-and-prelude, §3; decision 0036, §14): an
/// internal compiler error (`E0034`) for each declaration that fails, for
/// each intrinsic attribute on a member, for each entry of the table
/// declared again and for each entry not declared.
pub(crate) fn core_diagnostics(db: &Database) -> Vec<Diagnostic> {
    let ast = db.ast();
    let Some(core) = core_module(ast) else {
        return Vec::new();
    };
    let mut diagnostics = Vec::new();
    let mut declared: HashMap<&'static str, DeclId> = HashMap::new();
    let span_of = |decl: DeclId| {
        ast.decl_name(decl)
            .and_then(|name| name.provenance().span())
            .or_else(|| {
                ast.provenance(decl)
                    .and_then(backseat_ast::Provenance::span)
            })
    };
    for decl in ast.decls(core) {
        let attributes = decl_attributes(ast, decl);
        if let DeclId::Class(class) = decl
            && let Some(node) = ast.class(class)
        {
            for &member in node.members() {
                let attributes = match member {
                    MemberId::Field(field) => ast
                        .field(field)
                        .map_or(&[][..], backseat_ast::Field::attributes),
                    MemberId::Function(function) => ast
                        .function(function)
                        .map_or(&[][..], backseat_ast::Function::attributes),
                    MemberId::ComptimeBlock(_) => &[],
                };
                for attribute in intrinsic_attributes(ast, attributes) {
                    diagnostics.push(internal_error(
                        "an intrinsic attribute stands before a member of a class",
                        path_span(ast, attribute),
                    ));
                }
            }
        }
        if intrinsic_attributes(ast, attributes).is_empty() {
            continue;
        }
        match check_decl(ast, decl) {
            Ok(entry) => {
                if declared.insert(entry.name, decl).is_some() {
                    diagnostics.push(internal_error(
                        &format!("the intrinsic `{}` is declared more than once", entry.name),
                        span_of(decl),
                    ));
                }
            }
            Err(message) => diagnostics.push(internal_error(&message, span_of(decl))),
        }
    }
    for entry in &TABLE {
        if !declared.contains_key(entry.name) {
            diagnostics.push(internal_error(
                &format!("the intrinsic `{}` is not declared", entry.name),
                None,
            ));
        }
    }
    diagnostics
}

/// The `E0080` (an intrinsic declaration outside `core`) of the intrinsic
/// attribute `attribute` of `ast`, or `None` if it belongs to `core`, whose
/// checks are [`core_diagnostics`].
pub(crate) fn outside_core(db: &Database, attribute: AttributeId) -> Option<Diagnostic> {
    let ast = db.program_now();
    if db
        .module_of_node(attribute)
        .is_some_and(|module| is_core(ast, module))
    {
        return None;
    }
    let diagnostic =
        Diagnostic::error("intrinsic declarations are only allowed in the `core` library")
            .with_code(INTRINSIC_OUTSIDE_CORE)
            .with_note(
                "attributes in `intrinsic::` mark the compiler's built-in types and functions",
            );
    Some(match path_span(ast, attribute) {
        Some(span) => diagnostic.with_primary_label_message(span, "outside `core`"),
        None => diagnostic,
    })
}

/// The `E0081` (a function without a body) of every function of the
/// program of `db` that ends in `;` and has no intrinsic attribute
/// (decision 0033-core-library-and-prelude, §3): an intrinsic attribute
/// outside `core` is `E0080` instead, and an invalid intrinsic declaration
/// of `core` an internal compiler error.
pub(crate) fn without_body(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let mut diagnostics = Vec::new();
    for function in crate::scope::program_functions(ast) {
        let Some(node) = ast.function(function) else {
            continue;
        };
        let Some(semicolon) = node.semicolon() else {
            continue;
        };
        if !intrinsic_attributes(ast, node.attributes()).is_empty() {
            continue;
        }
        let name = node.name().map_or("?", backseat_ast::Ident::text);
        let span = semicolon
            .span()
            .or_else(|| semicolon.injection().map(|(_, call)| call));
        let diagnostic = Diagnostic::error(format!("function `{name}` has no body"))
            .with_code(FUNCTION_WITHOUT_BODY)
            .with_note("only the intrinsic declarations of `core` have no body")
            .with_help("add a body: `{ … }`");
        diagnostics.push(match span {
            Some(span) => diagnostic.with_primary_label_message(span, "expected a body"),
            None => diagnostic,
        });
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    /// The internal compiler errors (`E0034`) of a program that mounts
    /// `core` as the core library, one line per error: its message and the
    /// text of its primary label.
    fn core_errors(core: String) -> Vec<String> {
        let text = "function main() ~> I32 {\n    0\n}\n";
        let parse = backseat_syntax::parse(backseat_base::FileId::FIRST, text).unwrap();
        let ast = backseat_ast::lower(&parse).unwrap();
        let project = Project::single_file(text, ast, parse.diagnostics().clone())
            .with_core_text(core.leak());
        let db = Database::from_project(project);
        let core_text = db
            .project()
            .core_module()
            .map(|module| module.text().to_owned());
        db.diagnostics()
            .unwrap()
            .iter()
            .filter(|diagnostic| {
                diagnostic
                    .code()
                    .is_some_and(|code| code.as_str() == INTERNAL_COMPILER_ERROR)
            })
            .map(|diagnostic| {
                let label = diagnostic.primary_label().map_or(String::new(), |label| {
                    let range = label.span().range();
                    let text = core_text.as_deref().unwrap();
                    let labeled = text
                        .get(usize::from(range.start())..usize::from(range.end()))
                        .unwrap();
                    format!(" at `{labeled}`")
                });
                format!("{}{label}", diagnostic.message())
            })
            .collect()
    }

    /// The embedded text of `core` with `from` replaced by `to`, which must
    /// occur in it.
    fn core_with(from: &str, to: &str) -> String {
        let text = backseat_library::core_text();
        assert!(text.contains(from), "{from}");
        text.replace(from, to)
    }

    /// The prefix of the message of every internal compiler error of `core`.
    const PREFIX: &str = "internal compiler error in the `core` library: ";

    #[test]
    fn the_embedded_core_library_passes_its_checks() {
        assert_eq!(
            core_errors(backseat_library::core_text().to_owned()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn lexical_and_syntax_errors_of_core_are_internal_compiler_errors() {
        let errors = core_errors(format!("{}\nfunction {{\n", backseat_library::core_text()));
        assert_ne!(errors.len(), 0);
        for error in &errors {
            assert!(error.starts_with(PREFIX), "{error}");
            assert!(error.contains("(E00"), "the original code is kept: {error}");
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one table of cases, one per failing check"
    )]
    fn each_failing_intrinsic_declaration_is_an_internal_compiler_error() {
        let cases = [
            // A wrong name: the entry is then missing as well.
            (
                core_with("[[intrinsic::I32]]", "[[intrinsic::I64]]"),
                vec![
                    "`intrinsic::I64` names no intrinsic at `I32`",
                    "the intrinsic `I32` is not declared",
                ],
            ),
            (
                core_with("[[intrinsic::Unit]]", "[[intrinsic::Unit::x]]"),
                vec![
                    "`intrinsic::Unit::x` names no intrinsic at `Unit`",
                    "the intrinsic `Unit` is not declared",
                ],
            ),
            // The declared name differs from the intrinsic's.
            (
                core_with("[[intrinsic::Type]]", "[[intrinsic::TokenSequence]]"),
                vec![
                    "the intrinsic `TokenSequence` is declared with the name `Type` at `Type`",
                    "the intrinsic `Type` is not declared",
                ],
            ),
            // Kind mismatches: a type as a function, a function as a type, a function
            // with a signature without one and the other way around, a type with a body.
            (
                core_with(
                    "export function read_env(name: TokenSequence) ~> I32;",
                    "export class read_env;",
                ),
                vec![
                    "class `read_env` must start with an uppercase letter (E0055) at `read_env`",
                    "the intrinsic `read_env` is declared as the wrong kind of declaration \
                     at `read_env`",
                    "the intrinsic `read_env` is not declared",
                ],
            ),
            (
                core_with("export class Unit;", "export function Unit;"),
                vec![
                    "the intrinsic `Unit` is declared as the wrong kind of declaration at `Unit`",
                    "the intrinsic `Unit` is not declared",
                ],
            ),
            (
                core_with(
                    "export function inject(tokens: TokenSequence) ~> Unit;",
                    "export function inject;",
                ),
                vec![
                    "the intrinsic `inject` is not declared with a signature and without a \
                     body at `inject`",
                    "the intrinsic `inject` is not declared",
                ],
            ),
            (
                core_with(
                    "export function Memoize;",
                    "export function Memoize() ~> Type;",
                ),
                vec![
                    "the intrinsic `Memoize` is not declared without a signature and a body \
                     at `Memoize`",
                    "the intrinsic `Memoize` is not declared",
                ],
            ),
            (
                core_with(
                    "export class TokenSequence;",
                    "export class TokenSequence {}",
                ),
                vec![
                    "the intrinsic type `TokenSequence` is not declared `class TokenSequence;` \
                     at `TokenSequence`",
                    "the intrinsic `TokenSequence` is not declared",
                ],
            ),
            // Signature mismatches: a parameter type, the return type, the arity.
            (
                core_with(
                    "field_count(T: Type) ~> I32;",
                    "field_count(T: I32) ~> I32;",
                ),
                vec![
                    "the signature of the intrinsic `field_count` does not match the table \
                     at `field_count`",
                    "parameter `T` must start with a lowercase letter (E0055) at `T`",
                    "the intrinsic `field_count` is not declared",
                ],
            ),
            (
                core_with(
                    "same_type(T: Type, U: Type) ~> I32;",
                    "same_type(T: Type, U: Type) ~> Type;",
                ),
                vec![
                    "function `same_type` must start with an uppercase letter (E0055) at `same_type`",
                    "the signature of the intrinsic `same_type` does not match the table \
                     at `same_type`",
                    "the intrinsic `same_type` is not declared",
                ],
            ),
            (
                core_with(
                    "neg_i32(operand: I32) ~> I32;",
                    "neg_i32(operand: I32, extra: I32) ~> I32;",
                ),
                vec![
                    "the signature of the intrinsic `neg_i32` does not match the table \
                     at `neg_i32`",
                    "the intrinsic `neg_i32` is not declared",
                ],
            ),
            // A missing and a duplicate declaration.
            (
                core_with(
                    "[[intrinsic::field_name]]\nexport function field_name(T: Type, index: I32) \
                     ~> TokenSequence;\n",
                    "",
                ),
                vec!["the intrinsic `field_name` is not declared"],
            ),
            (
                core_with(
                    "[[intrinsic::sub_i32]]\n",
                    "[[intrinsic::sub_i32]]\nfunction sub_i32(lhs: I32, rhs: I32) ~> I32;\n\n\
                     [[intrinsic::sub_i32]]\n",
                ),
                vec!["the intrinsic `sub_i32` is declared more than once at `sub_i32`"],
            ),
            // An intrinsic attribute with a handler attribute, with arguments, twice and on a
            // field.
            (
                core_with("[[intrinsic::I32]]", "[[derive::tag]]\n[[intrinsic::I32]]"),
                vec![
                    "attribute handlers are not supported yet (E0023) at `[[derive::tag]]`",
                    "an intrinsic attribute is combined with another attribute at `I32`",
                    "the intrinsic `I32` is not declared",
                ],
            ),
            (
                core_with("[[intrinsic::I32]]", "[[intrinsic::I32(1)]]"),
                vec![
                    "attribute arguments are not supported yet (E0023) at `(1)`",
                    "an intrinsic attribute has arguments at `I32`",
                    "the intrinsic `I32` is not declared",
                ],
            ),
            (
                core_with(
                    "[[intrinsic::I32]]",
                    "[[intrinsic::I32]]\n[[intrinsic::I32]]",
                ),
                vec![
                    "a declaration has more than one intrinsic attribute at `I32`",
                    "the intrinsic `I32` is not declared",
                ],
            ),
            (
                format!(
                    "{}\nclass Holder {{\n    [[intrinsic::I32]]\n    value: I32;\n}}\n",
                    backseat_library::core_text()
                ),
                vec![
                    "an intrinsic attribute stands before a member of a class at `intrinsic::I32`",
                ],
            ),
        ];
        let mut failures = Vec::new();
        for (core, expected) in cases {
            let expected: Vec<String> = expected
                .into_iter()
                .map(|message| format!("{PREFIX}{message}"))
                .collect();
            let errors = core_errors(core);
            if errors != expected {
                failures.push(format!("expected {expected:#?}\ngot {errors:#?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_table_holds_each_intrinsic_once_and_the_four_types() {
        let intrinsics: Vec<Intrinsic> = TABLE
            .iter()
            .filter_map(|entry| match entry.kind {
                Kind::Function(intrinsic, ..) | Kind::Unsigned(intrinsic) => Some(intrinsic),
                Kind::Type(_) => None,
            })
            .collect();
        assert_eq!(intrinsics, Intrinsic::ALL);
        for entry in &TABLE {
            if let Kind::Function(intrinsic, ..) | Kind::Unsigned(intrinsic) = entry.kind {
                assert_eq!(intrinsic.name(), entry.name);
            }
        }
        let types: Vec<&str> = TABLE
            .iter()
            .filter(|entry| matches!(entry.kind, Kind::Type(_)))
            .map(Entry::name)
            .collect();
        assert_eq!(types, ["I32", "Unit", "TokenSequence", "Type"]);
        assert_eq!(
            entry("I32").map(Entry::definition),
            Some(Definition::BuiltinType(Type::I32))
        );
        assert_eq!(
            entry_of(&Definition::Intrinsic(Intrinsic::Memoize)).map(Entry::name),
            Some("Memoize")
        );
        assert_eq!(entry("i32"), None);
    }
}
