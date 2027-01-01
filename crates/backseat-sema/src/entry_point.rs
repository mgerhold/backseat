//! Entry-point validation (decision 0006-entry-point-and-linking, §2).

use backseat_ast::{DeclId, Function};
use backseat_base::{Span, TextRange};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::resolve::{node_span, with_primary};
use crate::scope::{class_of, program_functions};
use crate::ty::Type;

/// Code of the diagnostic for a file without a `main` function.
pub(crate) const NO_MAIN: &str = "E0001";
/// Code of the diagnostic for a `main` function with parameters.
const MAIN_PARAMETERS: &str = "E0002";
/// Code of the diagnostic for a `main` function that does not return `I32`.
const MAIN_RETURN_TYPE: &str = "E0003";

/// Code of the diagnostic for an exported entry point.
const EXPORTED_MAIN: &str = "E0071";

/// Validates the entry point of the database's input: the file of a single
/// source file, or `src/main.bs` of a project (decision
/// 0025-modules-imports-and-the-scheduler, §5), must declare a function
/// `main` with the signature `function main() ~> I32`.
///
/// A `main` with parameters is `E0002` (decision 0006-entry-point-and-linking,
/// §2, reachable since decision 0017-first-output-slice, §2), also if a
/// parameter is erroneous; a `TokenSequence` parameter adds nothing else
/// (owner preference on #252). A parameter list without `)` gets no `E0002`:
/// the parser reports only the missing `)` (decision 0005, §10), and its
/// recovery may have turned the rest of the header into an erroneous
/// parameter (#311). An exported `main` is `E0071`, in projects and single
/// files (owner R9.12, R10).
///
/// A static function named `main` is no entry point either (decision
/// 0020-classes-and-type-values, §4): a file whose only `main` functions are
/// static has no entry point (`E0001`), with a note for each of them; so is
/// the module-level `main` of a module other than `main` (decision 0025,
/// §5).
///
/// An extern function named `main` (`E0053`, reported by name resolution) is
/// no entry point, but a file whose `main` is extern reports no `E0001`
/// either (decision 0017-first-output-slice, §6). If the file also defines
/// `function main` after it, that is a duplicate (`E0004`).
pub(crate) fn diagnostics(db: &Database) -> Vec<Diagnostic> {
    match db.entry_definition_now() {
        Some(Definition::Function(main)) => {
            let Some(function) = db.program_now().function(main) else {
                return Vec::new();
            };
            let has_params = db
                .program_now()
                .param_list(function.params())
                .is_some_and(|list| list.is_closed() && !list.params().is_empty());
            let params = has_params.then(|| {
                with_primary(
                    Diagnostic::error("`main` must not have parameters").with_code(MAIN_PARAMETERS),
                    node_span(db, function.params().into()),
                    "expected no parameters",
                )
                .with_help("remove the parameters: `function main() ~> I32 { … }`")
            });
            let exported = function.export_span().map(|span| {
                Diagnostic::error("the entry point cannot be exported")
                    .with_code(EXPORTED_MAIN)
                    .with_primary_label_message(span, "the entry point")
                    .with_help("remove `export`")
            });
            exported
                .into_iter()
                .chain(params)
                .chain(return_type_diagnostic(
                    // A class as the return type is `E0058`, and the
                    // signature has the error type there.
                    &db.function_signature_now(main)
                        .map_or(Type::Error, |signature| signature.return_type().clone()),
                    node_span(db, function.return_type().into()),
                ))
                .collect()
        }
        // The extern declaration is reported as `E0053`.
        Some(Definition::ExternFunction(_)) => Vec::new(),
        // The namespace has neither bindings nor parameters; they belong to
        // bodies.
        Some(
            Definition::BuiltinType(_)
            | Definition::Class(_)
            | Definition::AnonymousSelf(_)
            | Definition::Binding(_)
            | Definition::Param(_)
            | Definition::Intrinsic(_)
            | Definition::Group(_),
        )
        | None => missing(db),
    }
}

/// The diagnostic `E0001` for an input without entry point, or none if the
/// entry module has a function without a name, which may be the intended
/// `main`.
fn missing(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let entry = db.entry_file_module();
    if entry.is_some_and(|module| {
        ast.functions(module)
            .any(|(_, function)| function.name().is_none())
    }) {
        return Vec::new();
    }
    let mut diagnostic = Diagnostic::error("no `main` function found").with_code(NO_MAIN);
    match entry {
        Some(module) => {
            let end_of_file = ast
                .provenance(module)
                .and_then(backseat_ast::Provenance::span)
                .map(|span| Span::new(span.file(), TextRange::empty(span.range().end())));
            diagnostic = with_primary(
                diagnostic,
                end_of_file,
                "expected a `main` function in this file",
            );
        }
        // A project without `src/main.bs` (decision
        // 0025-modules-imports-and-the-scheduler, §5, owner R9.4).
        None => {
            diagnostic = with_primary(
                diagnostic,
                db.project().declaration(),
                "this project has no entry point",
            )
            .with_note("the entry point is `function main` in `src/main.bs`, which does not exist");
        }
    }
    // A static `main` is not the entry point (decision
    // 0020-classes-and-type-values, §4): one note per static `main`, in
    // source order (owner preference 7 on #333).
    for function in program_functions(ast) {
        if let Some(class) = class_of(ast, function)
            && entry.is_some_and(|module| ast.module_of(function) == Some(module))
            && ast
                .function(function)
                .and_then(Function::name)
                .is_some_and(|name| name.text() == "main")
            && let Some(class) = ast.decl_name(DeclId::Class(class))
        {
            let class = class.text();
            diagnostic = diagnostic.with_note(format!(
                "`{class}::main` is a static function of `{class}`, not the entry point"
            ));
        }
    }
    // Nor is the module-level `main` of another module, in module-path order
    // (decision 0025-modules-imports-and-the-scheduler, §5).
    for module in ast.modules().filter(|&module| Some(module) != entry) {
        let declares_main = ast
            .functions(module)
            .any(|(_, function)| function.name().is_some_and(|name| name.text() == "main"));
        if declares_main && let Some(path) = ast.module_path(module) {
            diagnostic = diagnostic.with_note(format!(
                "function `main` of module `{path}` is not the entry point"
            ));
        }
    }
    let help = if entry.is_some() {
        "add `function main() ~> I32 { … }`"
    } else {
        "add `src/main.bs` with `function main() ~> I32 { … }`"
    };
    vec![diagnostic.with_help(help)]
}

/// The diagnostic for a `main` function with the return type `return_type`
/// at `span`, if it is not `I32`.
///
/// An erroneous return type has already been reported and produces no
/// further diagnostic.
fn return_type_diagnostic(return_type: &Type, span: Option<Span>) -> Option<Diagnostic> {
    match return_type {
        Type::I32 | Type::Error => None,
        Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall => Some(with_primary(
            Diagnostic::error("`main` must return `I32`").with_code(MAIN_RETURN_TYPE),
            span,
            "expected `I32`",
        )),
    }
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;

    use super::*;

    #[test]
    fn only_a_return_type_other_than_i32_is_reported() {
        // No type expression can denote a function type, so the rule is
        // tested on the function directly.
        let text = "function main() ~> I32 { 0 }";
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        let [main] = db.declared_functions().unwrap() else {
            panic!("expected one function");
        };
        let span = Span::new(file, TextRange::new(19.into(), 22.into()));

        assert_eq!(return_type_diagnostic(&Type::I32, Some(span)), None);
        assert_eq!(return_type_diagnostic(&Type::Error, Some(span)), None);
        assert!(return_type_diagnostic(&Type::Unit, Some(span)).is_some());
        let diagnostic = return_type_diagnostic(&Type::Function(*main), Some(span)).unwrap();
        assert_eq!(diagnostic.message(), "`main` must return `I32`");
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0003");
        assert_eq!(diagnostic.primary_label().unwrap().span(), span);
        assert_eq!(sources.resolve(span).unwrap(), "I32");
    }
}
