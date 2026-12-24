//! The host's side of `inject` (decision 0016-token-sequences-and-inject,
//! §3–§7; decision 0014-transactions-and-compile-time-blocks, §8).
//!
//! When the interpreter executes a call of `inject`, the host
//!
//! 1. refuses with [`Refusal::Rejected`] (`E0049`) unless it serves the run
//!    of a compile-time block and that run is the only entry of the active
//!    stack: an evaluation, also one nested in a block's run, and
//!    `Database::interpret` cannot inject;
//! 2. resolves the token-sequence handle to its literal and parses the
//!    literal's tokens, as lexed with the file, as a source file
//!    ([`backseat_syntax::parse_tokens`]);
//! 3. checks the result, all of it before it inserts anything, and rejects
//!    the call with every problem of the first failing check: syntax errors
//!    (their own codes), injected compile-time blocks and, until #336,
//!    injected classes (`E0023`), tokens without a declaration (`E0021`),
//!    then names already declared by an attached function, extern function
//!    or class or earlier in the same call (`E0004`);
//! 4. lowers the functions and extern functions (decision
//!    0017-first-output-slice, §3) into the program store with
//!    `Provenance::Injected` (the block, the span of the call, the spans of
//!    the tokens) and inserts them, in their order, after the block and
//!    after the declarations that the block injected before, inside the
//!    block's transaction, and advances the internal revision of the
//!    construction, so that the rest of the run sees the new declarations
//!    (decision 0014-transactions-and-compile-time-blocks, §5).
//!
//! A rejected call fails the block's run, which then rolls back its
//! transaction, so a call inserts all its declarations or none, and a
//! failing block none at all. The diagnostics of a rejection belong to the
//! block's outcome: their primary label is at the tokens inside the literal,
//! followed by the injection labels (see
//! [`rejected_diagnostics`](crate::intrinsics::rejected_diagnostics)).

use std::collections::HashMap;

use backseat_ast::{Ast, AstError, ComptimeBlockId, DeclId, DeclPosition, Expr, lower_injected};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{Refusal, TokenSequenceHandle};
use backseat_syntax::cst::AstNode as _;
use backseat_syntax::{Parse, not_supported_yet, parse_tokens};

use crate::construct::block_keyword_span;
use crate::database::Database;
use crate::intrinsics::{InjectionProblem, IntrinsicFailure, Rejection};
use crate::resolve::{DUPLICATE_DEFINITION, node_span};

/// Code of the diagnostic for an unexpected token, here the end of tokens
/// without a declaration.
const UNEXPECTED_TOKEN: &str = "E0021";
/// The label on the `inject` call of a problem of its tokens.
const TOKENS_INJECTED_HERE: &str = "these tokens are injected here";
/// The label on the `inject` call of a duplicate.
const INJECTED_HERE: &str = "injected here";
/// The length of the closing delimiter `` }` `` of a literal.
const CLOSER_LENGTH: u32 = 2;

/// Serves a call of `inject` with the token sequence `handle` at the span
/// `call`, for the host that serves the run of `block` (`None` for an
/// evaluation or `Database::interpret`); see the
/// [module documentation](self).
///
/// # Errors
///
/// Returns the refusal of a call that the host does not serve: a
/// [`Refusal::Rejected`] with its reason, or an internal error for a
/// violated invariant (a handle without a literal, a call without a span,
/// an edit the program store refuses).
pub(crate) fn inject(
    db: &Database,
    block: Option<ComptimeBlockId>,
    handle: TokenSequenceHandle,
    call: Option<Span>,
) -> Result<(), IntrinsicFailure> {
    let rejected = |rejection| (Refusal::Rejected, Some(rejection));
    let internal = |description: String| (Refusal::Internal(description), None);
    let Some(block) = block.filter(|&block| db.evaluation_state().only_runs(block)) else {
        return Err(rejected(Rejection::OutsideBlock));
    };
    let call = call.ok_or_else(|| internal("the `inject` call has no span".to_owned()))?;
    let literal = db
        .token_sequence_literal(handle)
        .ok_or_else(|| internal(format!("the token sequence {handle} has no literal")))?;
    let Some(Expr::TokenSequence(tokens)) = db.program_now().expr(literal) else {
        return Err(internal(format!(
            "the token sequence {handle} has no literal"
        )));
    };
    let closer = node_span(db, literal.into()).map(closer_span);
    let parse = match tokens.tokens().first() {
        Some(first) => parse_tokens(
            first.span().file(),
            first.span().range().start(),
            tokens
                .tokens()
                .iter()
                .map(|token| (token.kind(), token.text())),
        )
        .map_err(|error| internal(error.to_string()))?,
        None => return Err(rejected(Rejection::Injection(vec![empty(closer)]))),
    };
    let problems = check(&parse, closer);
    if !problems.is_empty() {
        return Err(rejected(Rejection::Injection(problems)));
    }
    let construction = db.construction();
    let anchor = construction
        .last_injected()
        .unwrap_or(DeclId::ComptimeBlock(block));
    let inserted = construction.with_program_store(|ast| -> Result<_, AstError> {
        let duplicates = duplicates(ast, &parse);
        if !duplicates.is_empty() {
            return Ok(Err(duplicates));
        }
        let mut anchor = anchor;
        // Injected classes are refused by `check` until #336.
        let decls = lower_injected(&parse, ast, block, call)?;
        for decl in decls {
            ast.insert_decl(decl, DeclPosition::After(anchor))?;
            anchor = decl;
        }
        Ok(Ok(anchor))
    });
    match inserted {
        None => Err(internal(
            "a compile-time block runs without a program store".to_owned(),
        )),
        Some(Err(error)) => Err(internal(format!(
            "the injection cannot edit the program store: {error}"
        ))),
        Some(Ok(Err(duplicates))) => Err(rejected(Rejection::Injection(duplicates))),
        Some(Ok(Ok(last))) => {
            construction.set_last_injected(last);
            // The namespace changed: nothing derived before the injection is
            // read after it (decision 0014-transactions-and-compile-time-blocks,
            // §5, §8, step 4).
            db.advance_internal_revision();
            Ok(())
        }
    }
}

/// `diagnostics`, the diagnostics of the analysis of the constructed
/// program, with labels on the origin of each diagnostic about injected
/// code (decision 0014-transactions-and-compile-time-blocks, §7, decision
/// 0016-token-sequences-and-inject, §10): a diagnostic whose primary label
/// lies within an injected function gets the labels "injected here" on the
/// `inject` call and "injected by this compile-time block" on the
/// originating block.
pub(crate) fn with_injection_labels(
    db: &Database,
    diagnostics: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    let injected = injected_functions(db.program_now(), None);
    label_injected(db, &injected, diagnostics)
}

/// An injected function or extern function: its span (the tokens inside
/// the literal), the block that injected it and the span of the `inject`
/// call.
pub(crate) type Injected = (Span, ComptimeBlockId, Span);

/// The functions and extern functions attached to the file root of `ast`
/// that were injected, by the block `by` if it is given, in their order in
/// the root.
pub(crate) fn injected_functions(ast: &Ast, by: Option<ComptimeBlockId>) -> Vec<Injected> {
    ast.decls()
        .filter(|decl| !matches!(decl, DeclId::ComptimeBlock(_)))
        .filter_map(|decl| {
            let provenance = ast.provenance(decl)?;
            let (block, call) = provenance.injection()?;
            if by.is_some_and(|by| by != block) {
                return None;
            }
            Some((provenance.span()?, block, call))
        })
        .collect()
}

/// `diagnostics` with the injection labels of [`with_injection_labels`] on
/// each diagnostic whose primary label lies within one of the functions
/// `injected`.
pub(crate) fn label_injected(
    db: &Database,
    injected: &[Injected],
    diagnostics: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    if injected.is_empty() {
        return diagnostics;
    }
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let Some(label) = diagnostic
                .primary_label()
                .map(backseat_diagnostics::PrimaryLabel::span)
            else {
                return diagnostic;
            };
            let Some(&(_, block, call)) = injected_at(injected, label) else {
                return diagnostic;
            };
            let diagnostic = diagnostic.with_secondary_label(call, INJECTED_HERE);
            match block_keyword_span(db, block) {
                Some(keyword) => {
                    diagnostic.with_secondary_label(keyword, "injected by this compile-time block")
                }
                None => diagnostic,
            }
        })
        .collect()
}

/// The injected function among `injected` whose span contains `label`.
pub(crate) fn injected_at(injected: &[Injected], label: Span) -> Option<&Injected> {
    injected.iter().find(|(span, ..)| {
        span.file() == label.file() && span.range().contains_range(label.range())
    })
}

/// The problems of the parsed tokens `parse` other than duplicates, of the
/// first failing check: the syntax diagnostics, or the injected
/// compile-time blocks, or the missing declaration (labeled on the closer
/// of the literal, `closer`).
fn check(parse: &Parse, closer: Option<Span>) -> Vec<InjectionProblem> {
    if !parse.diagnostics().is_empty() {
        return parse
            .diagnostics()
            .iter()
            .map(|diagnostic| InjectionProblem {
                diagnostic: diagnostic.clone(),
                call_label: TOKENS_INJECTED_HERE,
            })
            .collect();
    }
    let source_file = parse.source_file();
    let blocks: Vec<InjectionProblem> = source_file
        .comptime_blocks()
        .map(|block| {
            let keyword = block
                .comptime_kw()
                .map_or_else(|| block.syntax().text_range(), |token| token.text_range());
            InjectionProblem {
                diagnostic: not_supported_yet(
                    "injecting compile-time blocks is not supported yet",
                    file_span(parse, keyword),
                )
                .with_help("call the block's code from the injecting block instead"),
                call_label: TOKENS_INJECTED_HERE,
            }
        })
        .collect();
    if !blocks.is_empty() {
        return blocks;
    }
    // Until #336 (owner preference 5 on #333).
    let classes: Vec<InjectionProblem> = source_file
        .classes()
        .map(|class| {
            let keyword = class
                .class_kw()
                .map_or_else(|| class.syntax().text_range(), |token| token.text_range());
            InjectionProblem {
                diagnostic: not_supported_yet(
                    "injecting classes is not supported yet",
                    file_span(parse, keyword),
                ),
                call_label: TOKENS_INJECTED_HERE,
            }
        })
        .collect();
    if !classes.is_empty() {
        return classes;
    }
    if source_file.functions().next().is_none() && source_file.extern_decls().next().is_none() {
        return vec![empty(closer)];
    }
    Vec::new()
}

/// The problem of tokens without a declaration, labeled on the closer of
/// the literal, `closer`.
fn empty(closer: Option<Span>) -> InjectionProblem {
    let diagnostic = Diagnostic::error("expected `function`, found the end of the token sequence")
        .with_code(UNEXPECTED_TOKEN);
    let diagnostic = match closer {
        Some(closer) => diagnostic.with_primary_label_message(closer, "expected `function`"),
        None => diagnostic,
    };
    InjectionProblem {
        diagnostic: diagnostic.with_help("inject one or more function declarations"),
        call_label: TOKENS_INJECTED_HERE,
    }
}

/// The duplicates among the functions and extern functions of `parse`
/// (decision 0016-token-sequences-and-inject, §6; decision
/// 0017-first-output-slice, §6): each one whose name a function, extern
/// function or class attached to the file root of `ast` declares, or an
/// earlier one of the same call. Names of the built-in scope are no
/// duplicates. A function that collides with a class is reported with the
/// neutral message of owner preference 3 on #333.
fn duplicates(ast: &Ast, parse: &Parse) -> Vec<InjectionProblem> {
    // The span of the first declaration of each name, and whether it is a
    // class.
    let mut declared: HashMap<String, (Option<Span>, bool)> = HashMap::new();
    for decl in ast.decls() {
        if let Some(name) = ast.decl_name(decl) {
            declared
                .entry(name.text().to_owned())
                .or_insert_with(|| (name.provenance().span(), matches!(decl, DeclId::Class(_))));
        }
    }
    let source_file = parse.source_file();
    let mut names: Vec<_> = source_file
        .functions()
        .filter_map(|function| function.name())
        .chain(
            source_file
                .extern_decls()
                .filter_map(|function| function.name()),
        )
        .collect();
    names.sort_by_key(|name| name.text_range().start());
    let mut problems = Vec::new();
    for name in names {
        let span = file_span(parse, name.text_range());
        match declared.get(name.text()) {
            Some(&(first, is_class)) => {
                let message = if is_class {
                    format!("the name `{}` is defined more than once", name.text())
                } else {
                    format!("function `{}` is defined more than once", name.text())
                };
                let mut diagnostic = Diagnostic::error(message)
                    .with_code(DUPLICATE_DEFINITION)
                    .with_primary_label_message(span, "injected again here");
                if let Some(first) = first {
                    diagnostic = diagnostic.with_secondary_label(first, "first defined here");
                }
                if is_class {
                    diagnostic = diagnostic.with_help("rename one of them");
                }
                problems.push(InjectionProblem {
                    diagnostic,
                    call_label: INJECTED_HERE,
                });
            }
            None => {
                declared.insert(name.text().to_owned(), (Some(span), false));
            }
        }
    }
    problems
}

/// The span in the file of `range`, a range of the CST `parse`.
fn file_span(parse: &Parse, range: TextRange) -> Span {
    let range = range.checked_add(parse.offset()).unwrap_or(range);
    Span::new(parse.file(), range)
}

/// The span of the closer `` }` `` of a literal whose span is `literal`.
fn closer_span(literal: Span) -> Span {
    let range = literal.range();
    let start = range
        .end()
        .checked_sub(TextSize::new(CLOSER_LENGTH))
        .filter(|&start| start >= range.start())
        .unwrap_or_else(|| range.start());
    Span::new(literal.file(), TextRange::new(start, range.end()))
}

#[cfg(test)]
mod tests {
    use backseat_base::SourceMap;

    use super::*;

    #[test]
    fn the_closer_is_the_end_of_the_literal() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "`{ x }`").unwrap();
        let span = |start, end| {
            Span::new(
                file,
                TextRange::new(TextSize::new(start), TextSize::new(end)),
            )
        };
        assert_eq!(closer_span(span(0, 7)), span(5, 7));
        // A span shorter than a closer is kept.
        assert_eq!(closer_span(span(3, 4)), span(3, 4));
    }
}
