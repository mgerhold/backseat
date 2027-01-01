//! The host's side of `inject` (decision 0016-token-sequences-and-inject,
//! §3–§7; decision 0014-transactions-and-compile-time-blocks, §8).
//!
//! When the interpreter executes a call of `inject`, the host
//!
//! 1. refuses with [`Refusal::Rejected`] (`E0049`) unless it serves the run
//!    of a compile-time block and that run is the only entry of the active
//!    stack: an evaluation, also one nested in a block's run, and
//!    `Database::interpret` cannot inject;
//! 2. resolves the token-sequence handle to its tokens, those of a literal
//!    as lexed with the file or those of a sequence that a splice created,
//!    each with its origin (decision 0021-reflection, §7, §8), and parses
//!    them as a source file without lexing them again
//!    ([`backseat_syntax::parse_with_origins`]), so that every span of the
//!    result points at the origin of its tokens;
//! 3. checks the result, all of it before it inserts anything, and rejects
//!    the call with every problem of the first failing check: syntax errors
//!    (their own codes), injected compile-time blocks, also inside an
//!    injected class (`E0023`), tokens without a declaration or member
//!    (`E0021`), then names already declared by an attached declaration or
//!    earlier in the same call, or, for the members that a block of a class
//!    injects, by a member of the class in its current state (`E0004`);
//! 4. lowers the declarations (decision 0017-first-output-slice, §3), or
//!    the members of the block's class, into the program store with
//!    `Provenance::Injected` (the block, the span of the call, the spans of
//!    the tokens and the splice of each node's first token), records the
//!    spans of their tokens that lie outside their own spans, taken over
//!    from other literals, so that diagnostics there get the injection
//!    labels too, and inserts them, in their order, after the block and
//!    after the declarations or members that the block injected before
//!    ([`Ast::insert_member`](backseat_ast::Ast::insert_member) for
//!    members), inside the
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

use backseat_ast::{
    Ast, AstError, ClassId, ComptimeBlockId, DeclId, DeclPosition, FieldId, MemberId, ModuleId,
    NodeId, Origin, Referent, lower_injected, lower_members,
};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{Refusal, TokenSequenceHandle};
use backseat_syntax::cst::{self, AstNode as _};
use backseat_syntax::{Fragment, Parse, not_supported_yet, parse_with_origins};

use crate::construct::{Injection, block_keyword_span, run_module};
use crate::database::Database;
use crate::intrinsics::{InjectionProblem, IntrinsicFailure, Rejection};
use crate::module::AllModules;
use crate::resolve::DUPLICATE_DEFINITION;
use crate::scheduler::ModuleState;
use crate::scope::{block_class, field_types};

/// Code of the diagnostic for an unexpected token, here the end of tokens
/// without a declaration.
const UNEXPECTED_TOKEN: &str = "E0021";
/// The label on the `inject` call of a problem of its tokens.
const TOKENS_INJECTED_HERE: &str = "these tokens are injected here";
/// The label on the `inject` call of a duplicate.
pub(crate) const INJECTED_HERE: &str = "injected here";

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
    run: Option<Origin>,
    handle: TokenSequenceHandle,
    call: Option<Span>,
) -> Result<Vec<FieldId>, IntrinsicFailure> {
    let rejected = |rejection| (Refusal::Rejected, Some(rejection));
    let internal = |description: String| (Refusal::Internal(description), None);
    let Some(run) = run.filter(|&run| db.evaluation_state().only_runs(run)) else {
        return Err(rejected(Rejection::OutsideBlock));
    };
    // The target of the edit: the module of the block or, for a hook run,
    // of `T` (decision 0026-initialization-hooks-and-edit-ownership, §12).
    let class = match run {
        Origin::Block(block) => block_class(db.program_now(), block),
        Origin::Hook { class, .. } | Origin::Attribute { class, .. } => Some(class),
    };
    let target = class.map_or_else(
        || run_module(db.program_now(), run),
        |class| db.program_now().module_of(class),
    );
    check_ownership(db, run, target).map_err(internal)?;
    let call = call.ok_or_else(|| internal("the `inject` call has no span".to_owned()))?;
    let sequence = db
        .sequence(handle)
        .ok_or_else(|| internal(format!("the token sequence {handle} is unknown")))?;
    let closer = sequence.end;
    if sequence.tokens.is_empty() {
        return Err(rejected(Rejection::Injection(vec![empty(
            closer,
            class.is_some(),
        )])));
    }
    let file = sequence
        .tokens
        .iter()
        .find_map(|token| token.origin().span())
        .or(closer)
        .map_or_else(|| call.file(), Span::file);
    let parse = parse_with_origins(
        file,
        sequence
            .tokens
            .iter()
            .map(|token| (token.kind(), token.text(), token.origin())),
        closer,
        if class.is_some() {
            Fragment::Members
        } else {
            Fragment::Declarations
        },
        // The injected fragment sees the operator set of its insertion site
        // (decision 0034, §6).
        &crate::expansion::environment(db, target),
    )
    .map_err(|error| internal(error.to_string()))?;
    let problems: Vec<InjectionProblem> = check(&parse, closer, call, class.is_some())
        .into_iter()
        .map(|problem| InjectionProblem {
            diagnostic: crate::expansion::with_import_suggestions(db, problem.diagnostic, target),
            ..problem
        })
        .collect();
    if !problems.is_empty() {
        return Err(rejected(Rejection::Injection(problems)));
    }
    // The referents of the bound names, in order (decision
    // 0035-hygiene-bound-names, §6): a literal whose marked path has no
    // referent has an error and is never evaluated.
    let referents = sequence
        .tokens
        .iter()
        .filter(|token| token.kind() == backseat_syntax::SyntaxKind::BoundName)
        .map(|token| {
            token.referent().cloned().ok_or_else(|| {
                internal(format!("the bound name `{}` has no referent", token.text()))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let inserted = match (run, class) {
        (Origin::Block(block), None) => inject_decls(db, block, (&parse, &referents), call),
        (run, Some(class)) => inject_members(db, (run, class), (&parse, &referents), call),
        (Origin::Hook { .. } | Origin::Attribute { .. }, None) => {
            return Err(internal("a hook run has no class".to_owned()));
        }
    };
    match inserted {
        None => Err(internal(
            "a compile-time block runs without a program store".to_owned(),
        )),
        Some(Err(error)) => Err(internal(format!(
            "the injection cannot edit the program store: {error}"
        ))),
        Some(Ok(Err(duplicates))) => Err(rejected(Rejection::Injection(duplicates))),
        Some(Ok(Ok(fields))) => {
            // The namespace changed: nothing derived before the injection is
            // read after it (decision 0014-transactions-and-compile-time-blocks,
            // §5, §8, step 4).
            db.advance_internal_revision();
            Ok(fields)
        }
    }
}

/// The result of an edit of the program store by an injection: `None`
/// without a store, an error of the store, the duplicates that reject the
/// call, or the fields inserted, whose types are fixed next.
type Inserted = Option<Result<Result<Vec<FieldId>, Vec<InjectionProblem>>, AstError>>;

/// Inserts the declarations of `parse`, injected by `block` with the call
/// `call`, into the file root after the block and the declarations that it
/// injected before, unless one is a duplicate.
fn inject_decls(
    db: &Database,
    block: ComptimeBlockId,
    (parse, referents): (&Parse, &[Referent]),
    call: Span,
) -> Inserted {
    let construction = db.construction();
    let anchor = match construction.last_injected() {
        Some(Injection::Decl(decl)) => decl,
        Some(Injection::Member(_)) | None => DeclId::ComptimeBlock(block),
    };
    let inserted = construction.with_program_store(|ast| -> Result<_, AstError> {
        let module = ast.module_of(block);
        let duplicates = duplicates(ast, module, parse, call);
        if !duplicates.is_empty() {
            return Ok(Err(duplicates));
        }
        let mut anchor = anchor;
        let decls = lower_injected(parse, ast, Origin::Block(block), call, referents)?;
        for &decl in &decls {
            ast.insert_decl(decl, DeclPosition::After(anchor))?;
            anchor = decl;
        }
        let fields: Vec<FieldId> = decls
            .iter()
            .flat_map(|&decl| match decl {
                DeclId::Class(class) => field_types(ast, class)
                    .into_iter()
                    .map(|(field, _)| field)
                    .collect(),
                DeclId::Function(_) | DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => {
                    Vec::new()
                }
            })
            .collect();
        Ok(Ok((anchor, decls, fields)))
    })?;
    Some(inserted.map(|inserted| {
        inserted.map(|(last, decls, fields)| {
            // The functions, extern functions and classes are lowered in
            // their order in the CST.
            let nodes = parse.source_file().syntax().children().filter(|node| {
                cst::Function::can_cast(node.kind())
                    || cst::ExternDecl::can_cast(node.kind())
                    || cst::Class::can_cast(node.kind())
            });
            for (&decl, node) in decls.iter().zip(nodes) {
                construction.set_foreign_spans(decl.into(), foreign_spans(parse, &node));
            }
            construction.set_last_injected(Injection::Decl(last));
            fields
        })
    }))
}

/// Inserts the members of `parse`, injected by the run `run` into `class`
/// with the call `call` (decision 0021-reflection, §11): for a class-level
/// block, into its class after the block and the members that it injected
/// before; for a hook run, at the end of `T` (decision
/// 0026-initialization-hooks-and-edit-ownership, §8); unless one is a
/// duplicate of a member introduced so far (§12).
fn inject_members(
    db: &Database,
    (run, class): (Origin, ClassId),
    (parse, referents): (&Parse, &[Referent]),
    call: Span,
) -> Inserted {
    let construction = db.construction();
    let introduced = |name: &str| {
        let ast = db.program_now();
        db.member_now(class, name).and_then(|member| {
            let ident = match member {
                MemberId::Field(field) => ast.field(field)?.name(),
                MemberId::Function(function) => ast.function(function)?.name(),
                MemberId::ComptimeBlock(_) => None,
            }?;
            Some(First {
                span: ident.provenance().span(),
                call: ident.provenance().injection().map(|(_, call)| call),
                field: matches!(member, MemberId::Field(_)),
            })
        })
    };
    let duplicates = member_duplicates(parse.members().as_ref(), parse, call, &introduced);
    if !duplicates.is_empty() {
        return Some(Ok(Err(duplicates)));
    }
    let anchor = match (run, construction.last_injected()) {
        (Origin::Block(_), Some(Injection::Member(member))) => Some(member),
        (Origin::Block(block), Some(Injection::Decl(_)) | None) => {
            Some(MemberId::ComptimeBlock(block))
        }
        // At the end of `T`, after the injections of earlier hooks.
        (Origin::Hook { .. } | Origin::Attribute { .. }, _) => db
            .program_now()
            .class(class)
            .and_then(|node| node.members().last().copied()),
    };
    let inserted = construction.with_program_store(|ast| -> Result<_, AstError> {
        let mut anchor = anchor;
        let members = lower_members(parse, ast, run, call, referents)?;
        for &member in &members {
            ast.insert_member(class, member, anchor)?;
            anchor = Some(member);
        }
        Ok((anchor, members))
    })?;
    Some(inserted.map(|(last, members)| {
        let nodes = parse
            .members()
            .into_iter()
            .flat_map(|body| body.members())
            .filter(|member| !matches!(member, cst::Member::ComptimeBlock(_)));
        for (&member, node) in members.iter().zip(nodes) {
            construction.set_foreign_spans(member.into(), foreign_spans(parse, node.syntax()));
        }
        if let Some(last) = last {
            construction.set_last_injected(Injection::Member(last));
        }
        Ok(members
            .into_iter()
            .filter_map(|member| match member {
                MemberId::Field(field) => Some(field),
                MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
            })
            .collect())
    }))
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
    let injected = injected_functions(db, None);
    label_injected(db, &injected, diagnostics)
}

/// An injected declaration or class member: the spans of its tokens (its
/// own span, then the runs of its tokens taken over from other literals,
/// decision 0021-reflection, §8), the run of the block or hook that
/// injected it and the span of the `inject` call.
pub(crate) type Injected = (Vec<Span>, Origin, Span);

/// The declarations attached to the file root of the program as it stands
/// and the members of its classes that were injected, by the run `by` if
/// it is given, in their order.
pub(crate) fn injected_functions(db: &Database, by: Option<Origin>) -> Vec<Injected> {
    let ast = db.program_now();
    let nodes = ast
        .all_decls()
        .filter(|decl| !matches!(decl, DeclId::ComptimeBlock(_)))
        .flat_map(|decl| {
            let members = match decl {
                DeclId::Class(class) => ast
                    .class(class)
                    .map_or_else(Vec::new, |class| class.members().to_vec()),
                DeclId::Function(_) | DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => {
                    Vec::new()
                }
            };
            std::iter::once(NodeId::from(decl)).chain(members.into_iter().map(NodeId::from))
        });
    nodes
        .filter_map(|node| {
            let provenance = ast.provenance(node)?;
            let (block, call) = provenance.injection()?;
            if by.is_some_and(|by| by != block) {
                return None;
            }
            let spans = provenance
                .span()
                .into_iter()
                .chain(db.construction().foreign_spans(node))
                .collect::<Vec<_>>();
            (!spans.is_empty()).then_some((spans, block, call))
        })
        .collect()
}

/// The spans of the tokens of the declaration `node` of `parse` that lie
/// outside the declaration's own span, merged into runs: tokens taken over
/// from other literals (decision 0021-reflection, §8). Consecutive tokens
/// of a run lie in the same file and in order.
fn foreign_spans(parse: &Parse, node: &backseat_syntax::SyntaxNode) -> Vec<Span> {
    let own = parse.span(node.text_range());
    let mut runs: Vec<Span> = Vec::new();
    let tokens = node
        .descendants_with_tokens()
        .filter_map(backseat_syntax::SyntaxElement::into_token);
    for token in tokens {
        let Some(span) = parse.span(token.text_range()) else {
            continue;
        };
        if own.is_some_and(|own| contains(own, span)) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if continues(*run, span) => {
                *run = Span::new(run.file(), run.range().cover(span.range()));
            }
            _ => runs.push(span),
        }
    }
    runs
}

/// Whether `next` continues the run `run`: it lies in the same file, after
/// it.
fn continues(run: Span, next: Span) -> bool {
    let after = run.range().end() <= next.range().start();
    run.file() == next.file() && after
}

/// Whether `outer` contains `inner`.
fn contains(outer: Span, inner: Span) -> bool {
    outer.file() == inner.file() && outer.range().contains_range(inner.range())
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
    // The same tokens injected several times, for example by one hook into
    // several classes, give one diagnostic per copy at the same span: the
    // n-th diagnostic at a span gets the n-th copy, in program order.
    let mut seen: HashMap<Span, usize> = HashMap::new();
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let Some(label) = diagnostic
                .primary_label()
                .map(backseat_diagnostics::PrimaryLabel::span)
            else {
                return diagnostic;
            };
            let copies: Vec<&Injected> = injected
                .iter()
                .filter(|(spans, ..)| spans.iter().any(|&span| contains(span, label)))
                .collect();
            let count = seen.entry(label).or_default();
            let copy = copies.get(*count).or_else(|| copies.first()).copied();
            *count += 1;
            let Some(&(_, run, call)) = copy else {
                return diagnostic;
            };
            let diagnostic = diagnostic.with_secondary_label(call, INJECTED_HERE);
            let diagnostic = match run {
                Origin::Block(block) => match block_keyword_span(db, block) {
                    Some(keyword) => diagnostic
                        .with_secondary_label(keyword, "injected by this compile-time block"),
                    None => diagnostic,
                },
                // The registration's argument (decision
                // 0026-initialization-hooks-and-edit-ownership, §10).
                Origin::Hook {
                    registration,
                    class,
                } => match crate::hooks::argument_span(db, registration) {
                    Some(argument) => diagnostic.with_secondary_label(
                        argument,
                        format!(
                            "injected by this hook into `{}`",
                            crate::hooks::class_name(db, class)
                        ),
                    ),
                    None => diagnostic,
                },
                // The attribute's path (decision 0036-attributes, §12).
                Origin::Attribute { attribute, class } => {
                    match crate::attributes::path_span(db, attribute) {
                        Some(path) => diagnostic.with_secondary_label(
                            path,
                            format!(
                                "injected by this attribute into `{}`",
                                crate::hooks::class_name(db, class)
                            ),
                        ),
                        None => diagnostic,
                    }
                }
            };
            crate::hooks::with_tokens_note(db, diagnostic, label, run)
        })
        .collect()
}

/// Checks the invariant of edit ownership before an edit of the module
/// `target` by the run `run` (decision
/// 0026-initialization-hooks-and-edit-ownership, §12): the target is the
/// run's own module, the block's or, for a hook run, the module of `T`,
/// which registered the hook, and that module is not Finalized.
///
/// # Errors
///
/// Returns the description of the internal compiler error of a violation,
/// which no source form reaches.
pub(crate) fn check_ownership(
    db: &Database,
    run: Origin,
    target: Option<ModuleId>,
) -> Result<(), String> {
    let own = run_module(db.program_now(), run);
    let name = crate::construct::run_name(db, run);
    let Some(target) = target.filter(|&target| Some(target) == own) else {
        return Err(format!(
            "edit ownership: {name} edits a module other than its own"
        ));
    };
    if db.construction().scheduler().state(target) == ModuleState::Finalized {
        return Err(format!(
            "edit ownership: {name} edits its module after it is Finalized"
        ));
    }
    Ok(())
}

/// The injected function among `injected` one of whose spans contains
/// `label`.
pub(crate) fn injected_at(injected: &[Injected], label: Span) -> Option<&Injected> {
    injected
        .iter()
        .find(|(spans, ..)| spans.iter().any(|&span| contains(span, label)))
}

/// The problems of the parsed tokens `parse` other than duplicates, of the
/// first failing check: the syntax diagnostics, or the injected
/// compile-time blocks, also those in the body of an injected class
/// (decision 0021-reflection, §11, §13), or the missing declaration or
/// member, `in_class` for tokens injected into a class (labeled on the
/// closer of the literal, `closer`). A label without a span is put on the
/// `inject` call `call`.
fn check(parse: &Parse, closer: Option<Span>, call: Span, in_class: bool) -> Vec<InjectionProblem> {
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
    let blocks: Vec<InjectionProblem> = parse
        .syntax()
        .descendants()
        .filter_map(cst::ComptimeBlock::cast)
        .map(|block| {
            let keyword = block
                .comptime_kw()
                .map_or_else(|| block.syntax().text_range(), |token| token.text_range());
            InjectionProblem {
                diagnostic: not_supported_yet(
                    "injecting compile-time blocks is not supported yet",
                    parse.span(keyword).unwrap_or(call),
                )
                .with_help("call the block's code from the injecting block instead"),
                call_label: TOKENS_INJECTED_HERE,
            }
        })
        .collect();
    if !blocks.is_empty() {
        return blocks;
    }
    let is_empty = if in_class {
        parse
            .members()
            .is_none_or(|body| body.members().next().is_none())
    } else {
        parse.source_file().syntax().children().all(|node| {
            !cst::Function::can_cast(node.kind())
                && !cst::ExternDecl::can_cast(node.kind())
                && !cst::Class::can_cast(node.kind())
        })
    };
    if is_empty {
        return vec![empty(closer, in_class)];
    }
    Vec::new()
}

/// The problem of tokens without a declaration, or without a member if
/// `in_class` (decision 0021-reflection, §11, §17), labeled on the closer of
/// the literal, `closer`.
fn empty(closer: Option<Span>, in_class: bool) -> InjectionProblem {
    let (expected, help) = if in_class {
        ("a member", "inject one or more fields or static functions")
    } else {
        ("a declaration", "inject one or more declarations")
    };
    let diagnostic = Diagnostic::error(format!(
        "expected {expected}, found the end of the token sequence"
    ))
    .with_code(UNEXPECTED_TOKEN);
    let diagnostic = match closer {
        Some(closer) => {
            diagnostic.with_primary_label_message(closer, format!("expected {expected}"))
        }
        None => diagnostic,
    };
    InjectionProblem {
        diagnostic: diagnostic.with_help(help),
        call_label: TOKENS_INJECTED_HERE,
    }
}

/// The name that an injected name repeats: the span of its name, the span
/// of its `inject` call if it was injected, and whether it is a field.
#[derive(Clone, Copy)]
struct First {
    /// The span of the name.
    span: Option<Span>,
    /// The span of the `inject` call that injected it, or `None` if it is
    /// written.
    call: Option<Span>,
    /// Whether it names a field (rather than a function or a class).
    field: bool,
}

/// The duplicate `E0004` for the injected name `name` at `span`, which
/// `first` already has, with the message `message` and the labels of the
/// one rule for duplicates (owner preference 5 on #336): "injected again
/// here" on the name; "first injected here" or "first declared here" for
/// a field and "first defined here" for a function or a class on the first
/// one, with "injected here" on its `inject` call if that is another call
/// than `call`.
fn duplicate_problem(message: String, span: Span, first: First, call: Span) -> InjectionProblem {
    let mut diagnostic = Diagnostic::error(message)
        .with_code(DUPLICATE_DEFINITION)
        .with_primary_label_message(span, "injected again here");
    let first_label = match (first.call, first.field) {
        (Some(_), _) => "first injected here",
        (None, true) => "first declared here",
        (None, false) => "first defined here",
    };
    if let Some(span) = first.span {
        diagnostic = diagnostic.with_secondary_label(span, first_label);
    }
    if let Some(first_call) = first.call.filter(|&first_call| first_call != call) {
        diagnostic = diagnostic.with_secondary_label(first_call, INJECTED_HERE);
    }
    InjectionProblem {
        diagnostic,
        call_label: INJECTED_HERE,
    }
}

/// The duplicates among the functions, extern functions and classes of
/// `parse` (decision 0016-token-sequences-and-inject, §6; decision
/// 0017-first-output-slice, §6; decision 0021-reflection, §13): each one
/// whose name a function, extern function or class attached to the root of
/// the module `module` of `ast`, the module of the injecting block, declares, or an earlier one of the same call; and the
/// duplicate members of each injected class. Names of the prelude
/// are no duplicates. A function that collides with a class is reported
/// with the neutral message of owner preference 3 on #333. A name without
/// a span is labeled on the `inject` call `call`.
fn duplicates(
    ast: &Ast,
    module: Option<ModuleId>,
    parse: &Parse,
    call: Span,
) -> Vec<InjectionProblem> {
    // The first declaration of each name, and whether it is a class.
    let mut declared: HashMap<String, (First, bool)> = HashMap::new();
    for decl in module.into_iter().flat_map(|module| ast.decls(module)) {
        if let Some(name) = ast.decl_name(decl) {
            declared.entry(name.text().to_owned()).or_insert_with(|| {
                (
                    First {
                        span: name.provenance().span(),
                        call: name.provenance().injection().map(|(_, call)| call),
                        field: false,
                    },
                    matches!(decl, DeclId::Class(_)),
                )
            });
        }
    }
    let source_file = parse.source_file();
    let mut names: Vec<_> = source_file
        .functions()
        .filter_map(|function| Some((function.name()?, false)))
        .chain(
            source_file
                .extern_decls()
                .filter_map(|function| Some((function.name()?, false))),
        )
        .chain(
            source_file
                .classes()
                .filter_map(|class| Some((class.name()?, true))),
        )
        .collect();
    names.sort_by_key(|(name, _)| name.text_range().start());
    let mut problems = Vec::new();
    for (name, is_class) in names {
        let span = parse.span(name.text_range()).unwrap_or(call);
        let text = name.text();
        if let Some(&(first, first_is_class)) = declared.get(text) {
            let message = match (first_is_class, is_class) {
                (false, false) => format!("function `{text}` is defined more than once"),
                (true, true) => format!("class `{text}` is defined more than once"),
                _ => format!("the name `{text}` is defined more than once"),
            };
            let mut problem = duplicate_problem(message, span, first, call);
            if first_is_class != is_class {
                problem.diagnostic = problem.diagnostic.with_help("rename one of them");
            }
            problems.push(problem);
        } else {
            let first = First {
                span: Some(span),
                call: Some(call),
                field: false,
            };
            declared.insert(text.to_owned(), (first, is_class));
        }
    }
    for class in source_file.classes() {
        problems.extend(member_duplicates(
            class.body().as_ref(),
            parse,
            call,
            &|_| None,
        ));
    }
    problems
}

/// The duplicates among the members `body` of `parse` (decision
/// 0021-reflection, §12, §13): each member whose name `introduced` gives a
/// member introduced so far, or an earlier member of the same call has.
/// Two fields are a duplicate field, two static functions a duplicate
/// static function, and a field and a static function are reported with
/// the neutral message of owner preference 3 on #333.
fn member_duplicates(
    body: Option<&cst::ClassBody>,
    parse: &Parse,
    call: Span,
    introduced: &dyn Fn(&str) -> Option<First>,
) -> Vec<InjectionProblem> {
    let mut earlier: HashMap<String, First> = HashMap::new();
    let mut problems = Vec::new();
    for member in body.into_iter().flat_map(cst::ClassBody::members) {
        let (name, field) = match &member {
            cst::Member::Field(field) => (field.name(), true),
            cst::Member::Function(function) => (function.name(), false),
            cst::Member::ComptimeBlock(_) => continue,
        };
        let Some(name) = name else {
            continue;
        };
        let text = name.text();
        let span = parse.span(name.text_range()).unwrap_or(call);
        let first = earlier.get(text).copied().or_else(|| introduced(text));
        let Some(first) = first else {
            earlier.insert(
                text.to_owned(),
                First {
                    span: Some(span),
                    call: Some(call),
                    field,
                },
            );
            continue;
        };
        let message = match (first.field, field) {
            (true, true) => format!("field `{text}` is declared more than once"),
            (false, false) => format!("static function `{text}` is defined more than once"),
            _ => format!("the name `{text}` is defined more than once"),
        };
        let mut problem = duplicate_problem(message, span, first, call);
        if first.field != field {
            problem.diagnostic = problem.diagnostic.with_help("rename one of them");
        }
        problems.push(problem);
    }
    problems
}
