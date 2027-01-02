//! The host's side of splicing (decision 0021-reflection, §5–§8): the
//! evaluation of a token-sequence literal with splices `$(…)`.
//!
//! When the interpreter executes the splice terminator of a literal, the
//! BIR has already evaluated the literal's splices from left to right. The
//! host then
//!
//! 1. resolves the [`SpliceLiteral`] to the literal of the program as it
//!    stands;
//! 2. takes the literal's tokens in order, trivia included, a marked path
//!    `#helper` as one bound token that carries its referent (decision
//!    0035-hygiene-bound-names, §6), and replaces
//!    each of its splices, from `$(` to the matching `)`, by the tokens of
//!    its value (§6): an `I32` of 0 or more is one integer token in
//!    decimal, a token sequence its tokens, a named type one identifier
//!    token with its name. In a project, a declared class of another
//!    module than the one the injection inserts into gives its path
//!    instead, `tags::Tagged` (decision 0025-modules-imports-and-the-scheduler, §7,
//!    owner R8.1). A splice adds no trivia of its own, and the
//!    tokens are never joined with their neighbors: `` `{ x$(1) }` `` gives
//!    the two tokens `x` and `1`;
//! 3. gives each token its origin (§8): a token written in the literal its
//!    span, a token that the splice creates the splice's span, and a token
//!    taken over from a sequence its own origin (a token without a span
//!    gets the splice's span);
//! 4. records the new sequence, with the closer `` }` `` of the literal as
//!    its end, in the table of created sequences of the input revision
//!    (§7) and returns its new handle.
//!
//! A negative `I32` gives the prefix `-` and its digits inside one
//! invisible operand group (decision 0035-hygiene-bound-names, §12;
//! decision 0034, §3), `((-2147483647) - 1)` for the smallest value; the
//! `-` means what it means at the insertion site, so without an active
//! prefix `-` the inserted code is `E0024` (an operator that is not
//! active). An anonymous type is rejected with [`Refusal::Rejected`] and
//! the reason recorded. Values of other types never reach the host, since
//! type checking rejects them (`E0057`, a value that cannot be spliced);
//! they are internal errors here.
//!
//! Creating a sequence edits nothing and is not logged, so every
//! compile-time run may splice.

use backseat_ast::{ClassId, DeclId, Expr};
use backseat_base::Span;
use backseat_interpreter::{Refusal, SpliceLiteral, TokenSequenceHandle};
use backseat_ir::Constant;
use backseat_syntax::{SyntaxKind, TokenOrigin};

use crate::database::{Database, type_name};
use crate::intrinsics::{IntrinsicFailure, Rejection};
use crate::resolve::node_span;
use crate::tokens::{Sequence, SequenceToken, Written, closer_span};
use crate::ty::Type;

/// Serves the evaluation of the literal with splices `literal` with the
/// values `values` of its splices (see the [module documentation](self)).
///
/// # Errors
///
/// Returns the refusal of a request that the host does not serve: a
/// [`Refusal::Rejected`] for an anonymous type, with its reason, or an
/// internal error for a violated invariant (a reference without a literal,
/// a value count that differs from the splice count, a value that type
/// checking rejects, a type without a name, or a full table).
pub(crate) fn splice(
    db: &Database,
    literal: SpliceLiteral,
    values: &[Constant],
) -> Result<TokenSequenceHandle, IntrinsicFailure> {
    let internal = |description: String| (Refusal::Internal(description), None);
    let id = db
        .splice_literal(literal)
        .ok_or_else(|| internal(format!("the splice of {literal} has no literal")))?;
    let Some(Expr::TokenSequence(contents)) = db.program_now().expr(id) else {
        return Err(internal(format!("the splice of {literal} has no literal")));
    };
    let literal_span = node_span(db, id.into())
        .ok_or_else(|| internal(format!("the literal of {literal} has no span")))?;
    if contents.splices().len() != values.len() {
        return Err(internal(format!(
            "the literal of {literal} has {} splices, but {} values were passed",
            contents.splices().len(),
            values.len()
        )));
    }
    let mut splices = contents.splices().iter().zip(values);
    let mut tokens = Vec::new();
    let mut written = Written::new(db, id, contents);
    // The depth of the nested literals that the next token is in; their
    // splices are tokens of this literal.
    let mut nested: usize = 0;
    while let Some(token) = written.next_token() {
        let kind = token.kind();
        if kind == SyntaxKind::TokensOpen {
            nested = nested.saturating_add(1);
        } else if kind == SyntaxKind::TokensClose {
            nested = nested.saturating_sub(1);
        } else if kind == SyntaxKind::SpliceOpen && nested == 0 {
            let Some((splice, value)) = splices.next() else {
                return Err(internal(format!(
                    "the literal of {literal} has more splices than its AST"
                )));
            };
            skip_splice(&mut written);
            let splice = splice.provenance().span().ok_or_else(|| {
                internal(format!("a splice of the literal of {literal} has no span"))
            })?;
            tokens.extend(spliced(db, *value, splice, literal_span)?);
            continue;
        }
        tokens.push(written.sequence_token(token, literal_span));
    }
    let sequence = Sequence {
        tokens: tokens.into(),
        end: Some(closer_span(literal_span)),
    };
    db.created_sequences()
        .add(sequence)
        .ok_or_else(|| internal("all handles of created token sequences are in use".to_owned()))
}

/// Skips the tokens of a splice up to and including the `)` that matches
/// its `$(`, which `tokens` has just returned (decision 0021-reflection,
/// §4): `(`, `$(` and `)` count, and a token-sequence literal inside the
/// splice counts as one unit.
fn skip_splice(tokens: &mut Written<'_>) {
    let mut open: usize = 1;
    let mut nested: usize = 0;
    while let Some(token) = tokens.next_token() {
        let kind = token.kind();
        if kind == SyntaxKind::TokensOpen {
            nested = nested.saturating_add(1);
        } else if kind == SyntaxKind::TokensClose {
            nested = nested.saturating_sub(1);
        } else if nested > 0 {
            // A token of a nested literal.
        } else if kind == SyntaxKind::LParen || kind == SyntaxKind::SpliceOpen {
            open = open.saturating_add(1);
        } else if kind == SyntaxKind::RParen {
            open = open.saturating_sub(1);
            if open == 0 {
                return;
            }
        }
    }
}

/// The tokens that the value `value` of the splice at `splice` of the
/// literal at `literal_span` gives (decision 0021-reflection,
/// §6).
///
/// # Errors
///
/// Rejects an anonymous type; a value of another type that cannot be
/// spliced, a token sequence or a type that the host does not know, and a
/// type without a name are internal errors.
fn spliced(
    db: &Database,
    value: Constant,
    splice: Span,
    literal_span: Span,
) -> Result<Vec<SequenceToken>, IntrinsicFailure> {
    let internal = |description: String| (Refusal::Internal(description), None);
    let created = |kind, text: String| {
        vec![SequenceToken::new(
            kind,
            text,
            TokenOrigin::created(splice, literal_span),
        )]
    };
    match value {
        Constant::I32(value) if value < 0 => Ok(negative(value, splice, literal_span)),
        Constant::I32(value) => Ok(created(SyntaxKind::IntLiteral, value.to_string())),
        Constant::TokenSequence(handle) => db
            .sequence(handle)
            .map(|sequence| sequence.taken_over(splice, literal_span))
            .ok_or_else(|| internal(format!("the token sequence {handle} is unknown"))),
        Constant::Type(handle) => db
            .type_for_handle(handle)
            .map(|ty| match ty {
                // An anonymous type has no name to splice (decision
                // 0019-milestone-3b-plan, §15).
                Type::Anonymous(_) => Err((
                    Refusal::Rejected,
                    Some(Rejection::AnonymousSplice {
                        type_name: type_name(db, &ty).unwrap_or_else(|| "?".to_owned()),
                        splice,
                    }),
                )),
                Type::Class(class) if !db.tree().is_single_file() => {
                    Ok(class_path(db, class, splice))
                }
                // A built-in type is spliced by its plain name (decision
                // 0033-core-library-and-prelude, §9).
                Type::I32 => Ok(Some(vec!["I32".to_owned()])),
                Type::Unit => Ok(Some(vec!["Unit".to_owned()])),
                Type::TokenSequence => Ok(Some(vec!["TokenSequence".to_owned()])),
                Type::Type => Ok(Some(vec!["Type".to_owned()])),
                ty @ (Type::Class(_)
                | Type::Function(_)
                | Type::ExternFunction(_)
                | Type::CreatedFunction(..)
                | Type::Memoized(_)
                | Type::PerCall
                | Type::Error) => Ok(type_name(db, &ty).map(|name| vec![name])),
            })
            .transpose()?
            .flatten()
            .map(|segments| {
                // A path's segments are separated by `::` tokens.
                let mut tokens = Vec::new();
                for (index, segment) in segments.into_iter().enumerate() {
                    if index > 0 {
                        tokens.extend(created(SyntaxKind::ColonColon, "::".to_owned()));
                    }
                    tokens.extend(created(SyntaxKind::Ident, segment));
                }
                tokens
            })
            .ok_or_else(|| internal(format!("the type {handle} has no name"))),
        Constant::Unit | Constant::Function(_) | Constant::Memoized(_) => {
            Err(internal(format!("the value `{value}` cannot be spliced")))
        }
    }
}

/// The tokens of the negative `I32` `value` spliced at `splice` of the
/// literal at `literal_span` (decision 0035-hygiene-bound-names, §12): the
/// prefix `-` followed by the digits inside one invisible group, so that
/// `$(n) * 2` with `n = -3` means `(-3) * 2`; the smallest value, which has
/// no positive counterpart, is `((-2147483647) - 1)` with invisible groups.
/// The `-` tokens are unmarked and mean what `-` means at the insertion
/// site.
fn negative(value: i32, splice: Span, literal_span: Span) -> Vec<SequenceToken> {
    let token = |kind, text: &str| {
        SequenceToken::new(kind, text, TokenOrigin::created(splice, literal_span))
    };
    let open = || token(SyntaxKind::GroupOpen, "");
    let close = || token(SyntaxKind::GroupClose, "");
    let minus = || token(SyntaxKind::Punct, "-");
    let digits = |magnitude: u32| token(SyntaxKind::IntLiteral, &magnitude.to_string());
    let magnitude = value.unsigned_abs();
    if value == i32::MIN {
        vec![
            open(),
            open(),
            minus(),
            digits(magnitude - 1),
            close(),
            minus(),
            digits(1),
            close(),
        ]
    } else {
        vec![open(), minus(), digits(magnitude), close()]
    }
}

/// The segments of the name that a splice at `splice` gives the declared
/// class `class` in a project (decision 0025-modules-imports-and-the-scheduler, §7,
/// owner R8.1): its plain name if it belongs to the module that the
/// injection inserts into, the module of the running compile-time block or
/// hook (or, outside a run, of the splice), and its path otherwise, so that
/// the injected code names the same class wherever it lands.
fn class_path(db: &Database, class: ClassId, splice: Span) -> Option<Vec<String>> {
    let ast = db.program_now();
    let name = ast.decl_name(DeclId::Class(class))?.text().to_owned();
    let target = db
        .evaluation_state()
        .running()
        .and_then(|run| crate::construct::run_module(ast, run))
        .or_else(|| db.module_of_file(splice.file()));
    let module = ast.module_of(class)?;
    if target == Some(module) {
        return Some(vec![name]);
    }
    let path = ast.module_path(module)?;
    Some(
        path.segments()
            .iter()
            .map(ToString::to_string)
            .chain([name])
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use backseat_base::SourceMap;
    use backseat_ir::{FuncId, TypeHandle};

    use super::*;

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(
            text,
            backseat_ast::lower(&parse).unwrap(),
            parse.diagnostics().clone(),
        )
    }

    /// The description of the internal refusal of `result`.
    fn internal(result: Result<TokenSequenceHandle, IntrinsicFailure>) -> String {
        match result {
            Err((Refusal::Internal(description), None)) => description,
            other => panic!("expected an internal refusal, found {other:?}"),
        }
    }

    #[test]
    fn values_that_type_checking_rules_out_are_internal_errors() {
        // The BIR builder passes one value per splice, of a type that type
        // checking accepted; anything else is a compiler bug.
        let db = database("function make() ~> TokenSequence {\n    `{ $(1) }`\n}\n");
        let literal = SpliceLiteral::new(0);
        assert!(db.splice_literal(literal).is_some());
        assert_eq!(
            internal(splice(&db, literal, &[])),
            "the literal of literal0 has 1 splices, but 0 values were passed"
        );
        assert_eq!(
            internal(splice(&db, literal, &[Constant::Unit])),
            "the value `const unit` cannot be spliced"
        );
        assert!(
            internal(splice(&db, literal, &[Constant::Function(FuncId::new(0))]))
                .contains("cannot be spliced")
        );
        assert_eq!(
            internal(splice(
                &db,
                literal,
                &[Constant::TokenSequence(TokenSequenceHandle::new(7))]
            )),
            "the token sequence tokens7 is unknown"
        );
        assert_eq!(
            internal(splice(&db, literal, &[Constant::Type(TypeHandle::new(99))])),
            "the type type99 has no name"
        );
        assert_eq!(
            internal(splice(&db, SpliceLiteral::new(99), &[])),
            "the splice of literal99 has no literal"
        );
    }
}
