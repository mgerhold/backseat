//! Entry-point validation (decision 0006-entry-point-and-linking, §2).

use backseat_base::{Span, TextRange};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::resolve::{node_span, with_primary};
use crate::ty::Type;

/// Code of the diagnostic for a file without a `main` function.
pub(crate) const NO_MAIN: &str = "E0001";
/// Code of the diagnostic for a `main` function with parameters.
const MAIN_PARAMETERS: &str = "E0002";
/// Code of the diagnostic for a `main` function that does not return `I32`.
const MAIN_RETURN_TYPE: &str = "E0003";

/// Validates the entry point of the database's input: the file must
/// declare a function `main` with the signature `function main() ~> I32`.
///
/// A `main` with parameters is `E0002` (decision 0006-entry-point-and-linking,
/// §2, reachable since decision 0017-first-output-slice, §2), also if a
/// parameter is erroneous; a `TokenSequence` parameter adds nothing else
/// (owner preference on #252). A parameter list without `)` gets no `E0002`:
/// the parser reports only the missing `)` (decision 0005, §10), and its
/// recovery may have turned the rest of the header into an erroneous
/// parameter (#311).
///
/// An extern function named `main` (`E0053`, reported by name resolution) is
/// no entry point, but a file whose `main` is extern reports no `E0001`
/// either (decision 0017-first-output-slice, §6). If the file also defines
/// `function main` after it, that is a duplicate (`E0004`).
pub(crate) fn diagnostics(db: &Database) -> Vec<Diagnostic> {
    match db.lookup_now("main") {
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
            params
                .into_iter()
                .chain(return_type_diagnostic(
                    &db.resolve_type_now(function.return_type()),
                    node_span(db, function.return_type().into()),
                ))
                .collect()
        }
        // The extern declaration is reported as `E0053`.
        Some(Definition::ExternFunction(_)) => Vec::new(),
        // The file's namespace has neither bindings nor parameters; they
        // belong to bodies.
        Some(
            Definition::BuiltinType(_)
            | Definition::Binding(_)
            | Definition::Param(_)
            | Definition::Intrinsic(_),
        )
        | None => {
            // A function whose name is missing because of a syntax error
            // may be the intended `main`.
            if db
                .program_now()
                .functions()
                .any(|(_, function)| function.name().is_none())
            {
                return Vec::new();
            }
            let end_of_file = db
                .program_now()
                .root_provenance()
                .span()
                .map(|span| Span::new(span.file(), TextRange::empty(span.range().end())));
            vec![
                with_primary(
                    Diagnostic::error("no `main` function found").with_code(NO_MAIN),
                    end_of_file,
                    "expected a `main` function in this file",
                )
                .with_help("add `function main() ~> I32 { … }`"),
            ]
        }
    }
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
        | Type::Function(_)
        | Type::ExternFunction(_) => Some(with_primary(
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
