//! The report of the kept diagnostics after the last block (decision
//! 0016-token-sequences-and-inject, §8; decision 0021-reflection, §14; owner
//! preferences 2 and 4 on #336).
//!
//! A block that fails or is not performed, and the fixing of a field's
//! type, keep every error diagnostic of the code they requested (functions,
//! header sites, evaluations nested in them). After the last block, the
//! analysis of the constructed program reports each kept diagnostic unless
//! it reports the same diagnostic (code and primary label) itself, with the
//! label "needed when this compile-time block runs" on the block's
//! `comptime` or "needed when this type is fixed" on the field's type
//! position. A diagnostic that is both kept and one of the own diagnostics
//! of a block's outcome or a field's fixing (same code and primary label)
//! is reported once, as the kept one with its label.
//!
//! Each reported diagnostic of a block's outcome or a field's fixing, kept
//! or its own, is rendered against the constructed program:
//!
//! - an `E0005` or `E0006` whose name now denotes a declaration injected by
//!   a later block, or an `E0059` whose name now denotes a static function
//!   injected by a later block of its class, gets the note "injected only by
//!   a later compile-time block; blocks run in source order", the label
//!   "injected by this later compile-time block" and the help that moves
//!   the block before what needed the name: "move that block before this
//!   one" for a block, ``move that block before `P` `` for the type of a
//!   field of `P` or a block of `P` that a block among the declarations
//!   injected for, ``move that block before the field `x` `` for a field of
//!   the class whose block injected it, and ``move `Q` before `P` `` if the
//!   injecting block is a member of another class `Q`;
//! - an `E0059` whose name now denotes a written static function of the
//!   class gets the note ``a class is built in source order: `later` is
//!   written after `comptime@2:5`, which had not finished``, the label
//!   "written after the block" on the function's name and the help "move it
//!   before the block";
//! - the ordinary notes and helps of the constructed program are added: an
//!   `E0059` whose name now denotes a field gets the note `` `y` is a field
//!   of `P`, not a static function ``, and an `E0005` whose name now denotes
//!   a member of the enclosing class gets its help or note.

use std::collections::HashSet;

use backseat_ast::Origin as RunOrigin;
use backseat_ast::{
    ClassId, ComptimeBlockId, Expr, ExprId, FieldId, FunctionId, MemberId, NodeId, TypeExprId,
};
use backseat_base::Span;
use backseat_diagnostics::{Diagnostic, DiagnosticCode, PrimaryLabel};

use crate::construct::{BlockOutcome, block_keyword_span, block_name};
use crate::database::{Database, type_name};
use crate::module::AllModules;
use crate::path::left_type;
use crate::resolve::{UNRESOLVED_NAME, member_hint, node_span};
use crate::scheduler::Unit;
use crate::scope::field_types;
use crate::ty::Type;
use crate::walk::{ExprWalk, WalkEvent};

/// Code of the diagnostic for a type name that is not declared.
const UNKNOWN_TYPE: &str = "E0006";
/// Code of the diagnostic for a path that names no static function.
const NO_STATIC_FUNCTION: &str = "E0059";

/// Where a diagnostic of a block's outcome or a field's fixing comes from.
#[derive(Clone)]
struct Origin {
    /// The number of blocks that had finished before the block ran or the
    /// type was fixed.
    point: usize,
    /// For a kept diagnostic, the span and text of the label on what needed
    /// it: the block's `comptime`, the field's type position or the hook's
    /// registration argument.
    needed: Option<(Span, String)>,
    /// What ran: the block, or the field whose type was fixed.
    needer: Needer,
}

/// What a diagnostic of a block's outcome or a field's fixing comes from.
#[derive(Clone, Copy)]
enum Needer {
    /// The run of the block.
    Block(ComptimeBlockId),
    /// The fixing of the type of the field of the class.
    Field(ClassId, FieldId),
    /// A hook run for the class (decision
    /// 0026-initialization-hooks-and-edit-ownership, §9).
    Hook(ClassId),
}

/// Adds the diagnostics of the blocks' `outcomes` and of the fixings of the
/// field types of the constructed program to `diagnostics`, the
/// diagnostics of its analysis: each rendered against the program, the
/// kept ones unless `diagnostics` has them, and the own ones unless a kept
/// one with the same code and primary label is added (see the
/// [module documentation](self)).
pub(crate) fn report(db: &Database, outcomes: &[BlockOutcome], diagnostics: &mut Vec<Diagnostic>) {
    let reported: HashSet<(Option<&str>, Option<Span>)> = diagnostics
        .iter()
        .map(|diagnostic| (code(diagnostic), primary_span(diagnostic)))
        .collect();
    // Each diagnostic with its origin and whether it is kept, in report
    // order.
    let mut found: Vec<(Diagnostic, Origin, bool)> = Vec::new();
    let mut seen: HashSet<(Option<Span>, String)> = HashSet::new();
    let mut add_kept = |diagnostic: &Diagnostic, origin: &Origin, found: &mut Vec<_>| {
        if reported.contains(&(code(diagnostic), primary_span(diagnostic))) {
            return;
        }
        if seen.insert((primary_span(diagnostic), diagnostic.message().to_owned())) {
            found.push((diagnostic.clone(), origin.clone(), true));
        }
    };
    for (point, outcome) in outcomes.iter().enumerate() {
        let origin = Origin {
            point,
            needed: None,
            needer: Needer::Block(outcome.block()),
        };
        for diagnostic in outcome.diagnostics() {
            found.push((diagnostic.clone(), origin.clone(), false));
        }
        let needed = block_keyword_span(db, outcome.block())
            .map(|span| (span, "needed when this compile-time block runs".to_owned()));
        for diagnostic in outcome.kept_diagnostics() {
            add_kept(
                diagnostic,
                &Origin {
                    needed: needed.clone(),
                    ..origin.clone()
                },
                &mut found,
            );
        }
    }
    // The hook runs are reported with the blocks (decision
    // 0026-initialization-hooks-and-edit-ownership, §9).
    for (diagnostic, origin, is_kept) in hook_diagnostics(db) {
        if is_kept {
            add_kept(&diagnostic, &origin, &mut found);
        } else {
            found.push((diagnostic, origin, false));
        }
    }
    let ast = db.program_now();
    for (class, _) in ast.all_classes() {
        for (field, type_expr) in field_types(ast, class) {
            let Some(record) = db.construction().field_record(field) else {
                continue;
            };
            let origin = Origin {
                point: record.point,
                needed: None,
                needer: Needer::Field(class, field),
            };
            for diagnostic in record.diagnostics {
                found.push((diagnostic, origin.clone(), false));
            }
            let needed = node_span(db, type_expr.into())
                .map(|span| (span, "needed when this type is fixed".to_owned()));
            for diagnostic in &record.kept {
                add_kept(
                    diagnostic,
                    &Origin {
                        needed: needed.clone(),
                        ..origin.clone()
                    },
                    &mut found,
                );
            }
        }
    }
    // A kept diagnostic that is also an own one of a block's outcome or a
    // field's fixing (#375) is reported once, as the kept one with its
    // label on what needed it.
    let kept: HashSet<(Option<String>, Span)> = found
        .iter()
        .filter(|(_, _, is_kept)| *is_kept)
        .filter_map(|(diagnostic, _, _)| key(diagnostic))
        .collect();
    diagnostics.extend(
        found
            .into_iter()
            .filter(|(diagnostic, _, is_kept)| {
                *is_kept || key(diagnostic).is_none_or(|key| !kept.contains(&key))
            })
            .map(|(diagnostic, origin, _)| render(db, diagnostic, origin)),
    );
}

/// The diagnostics of the outcomes of the hook runs with their origins, in
/// run order, each with whether it is kept: the own ones, then the kept
/// ones with the label ``needed when this hook runs for `Point` `` on the
/// registration's argument.
fn hook_diagnostics(db: &Database) -> Vec<(Diagnostic, Origin, bool)> {
    let mut found = Vec::new();
    for outcome in db.construction().hook_record.outcomes() {
        let origin = Origin {
            point: outcome.point(),
            needed: None,
            needer: Needer::Hook(outcome.class()),
        };
        for diagnostic in outcome.diagnostics() {
            found.push((diagnostic.clone(), origin.clone(), false));
        }
        let class = crate::hooks::class_name(db, outcome.class());
        // On the registration's argument, or on an attribute's path
        // (decision 0036-attributes, §11).
        let needed = match (outcome.call(), outcome.attribute()) {
            (Some(call), _) => crate::hooks::argument_span(db, call)
                .map(|span| (span, format!("needed when this hook runs for `{class}`"))),
            (None, Some(attribute)) => crate::attributes::path_span(db, attribute).map(|span| {
                (
                    span,
                    format!("needed when this attribute runs for `{class}`"),
                )
            }),
            (None, None) => None,
        };
        let kept = Origin { needed, ..origin };
        for diagnostic in outcome.kept_diagnostics() {
            found.push((diagnostic.clone(), kept.clone(), true));
        }
    }
    found
}

/// The code and the span of the primary label of `diagnostic`, if it has a
/// primary label.
fn key(diagnostic: &Diagnostic) -> Option<(Option<String>, Span)> {
    Some((
        code(diagnostic).map(str::to_owned),
        primary_span(diagnostic)?,
    ))
}

/// The code of `diagnostic`, if it has one.
fn code(diagnostic: &Diagnostic) -> Option<&str> {
    diagnostic.code().map(DiagnosticCode::as_str)
}

/// The span of the primary label of `diagnostic`, if it has one.
fn primary_span(diagnostic: &Diagnostic) -> Option<Span> {
    diagnostic.primary_label().map(PrimaryLabel::span)
}

/// `diagnostic` rendered against the constructed program (see the
/// [module documentation](self)).
fn render(db: &Database, mut diagnostic: Diagnostic, origin: Origin) -> Diagnostic {
    let Some(span) = primary_span(&diagnostic) else {
        return diagnostic;
    };
    let name = db.source_text_of(span).unwrap_or_default().to_owned();
    match code(&diagnostic) {
        Some(UNRESOLVED_NAME | UNKNOWN_TYPE) => {
            let injector = db
                .module_of_file(span.file())
                .and_then(|module| db.declaration_now(module, &name))
                .and_then(|decl| injector(db, NodeId::from(decl)))
                .filter(|&block| is_later(db, block, origin.point));
            if let Some(injector) = injector {
                diagnostic = injected_later(db, diagnostic, injector, origin.needer);
            } else if code(&diagnostic) == Some(UNRESOLVED_NAME)
                && let Some(expr) = expr_at(db, span)
            {
                diagnostic = member_hint(db, diagnostic, expr, &name);
            }
        }
        Some(NO_STATIC_FUNCTION) => {
            diagnostic = static_function(db, diagnostic, span, &name, &origin);
        }
        _ => {}
    }
    match origin.needed {
        Some((span, text)) => diagnostic.with_secondary_label(span, text),
        None => diagnostic,
    }
}

/// The failure `diagnostic` of a memo entry rendered against the
/// constructed program: a per-call `E0059` of a dependent path that looked
/// in a declared class gets the hints of decision 0021-reflection, §14 for
/// the point and the unit of its lookup (decision
/// 0029-parameter-dependent-paths, §6, §10). Other diagnostics are
/// returned unchanged.
pub(crate) fn render_per_call(db: &Database, diagnostic: Diagnostic) -> Diagnostic {
    if code(&diagnostic) != Some(NO_STATIC_FUNCTION) {
        return diagnostic;
    }
    let Some(looked_in) = db.looked_in_classes().get(&diagnostic) else {
        return diagnostic;
    };
    let Some(span) = primary_span(&diagnostic) else {
        return diagnostic;
    };
    let needer = match looked_in.unit {
        Some(Unit::Run(RunOrigin::Block(block))) => Needer::Block(block),
        Some(Unit::Run(RunOrigin::Hook { class, .. } | RunOrigin::Attribute { class, .. })) => {
            Needer::Hook(class)
        }
        Some(Unit::Field(field)) => match db.program_now().parent(field) {
            Some(NodeId::Class(class)) => Needer::Field(class, field),
            _ => return diagnostic,
        },
        None => return diagnostic,
    };
    let name = db.source_text_of(span).unwrap_or_default().to_owned();
    let origin = Origin {
        point: looked_in.point,
        needed: None,
        needer,
    };
    static_function(db, diagnostic, span, &name, &origin)
}

/// The `E0059` `diagnostic` at `span` for the name `name` after `::`,
/// rendered against the constructed program.
fn static_function(
    db: &Database,
    diagnostic: Diagnostic,
    span: Span,
    name: &str,
    origin: &Origin,
) -> Diagnostic {
    // A per-call `E0059` of a dependent path names the class that its
    // lookup looked in (decision 0029-parameter-dependent-paths, §6).
    let class = path_left_at(db, span)
        .and_then(|left| {
            let Type::Class(class) = left_type(db, left) else {
                return None;
            };
            Some(class)
        })
        .or_else(|| {
            db.looked_in_classes()
                .get(&diagnostic)
                .map(|looked_in| looked_in.class)
        });
    let Some(class) = class else {
        return diagnostic;
    };
    let class_name = type_name(db, &Type::Class(class)).unwrap_or_else(|| "?".to_owned());
    match db.member_now(class, name) {
        Some(MemberId::Function(function)) => {
            if let Some(injector) =
                injector(db, function.into()).filter(|&block| is_later(db, block, origin.point))
            {
                return injected_later(db, diagnostic, injector, origin.needer);
            }
            written_after(db, diagnostic, (class, function), name, origin.point)
        }
        Some(MemberId::Field(_)) => {
            let note = format!("`{name}` is a field of `{class_name}`, not a static function");
            if diagnostic.notes().contains(&note) {
                diagnostic
            } else {
                diagnostic.with_note(note)
            }
        }
        Some(MemberId::ComptimeBlock(_)) | None => diagnostic,
    }
}

/// The `E0059` `diagnostic` for the written static function `function` of
/// `class`, which the class's state did not contain at `point`: the note,
/// the label "written after the block" and the help of decision
/// 0021-reflection, §14.
fn written_after(
    db: &Database,
    diagnostic: Diagnostic,
    (class, function): (ClassId, FunctionId),
    name: &str,
    point: usize,
) -> Diagnostic {
    let pending = crate::scope::class_blocks(db.program_now(), class)
        .into_iter()
        .find(|&block| is_later(db, block, point));
    let Some(pending) = pending else {
        return diagnostic;
    };
    let mut diagnostic = diagnostic.with_note(format!(
        "a class is built in source order: `{name}` is written after `{}`, which had not finished",
        block_name(db, pending)
    ));
    if let Some(span) = db
        .program_now()
        .function(function)
        .and_then(backseat_ast::Function::name)
        .and_then(|name| name.provenance().span())
    {
        diagnostic = diagnostic.with_secondary_label(span, "written after the block");
    }
    diagnostic.with_help("move it before the block")
}

/// `diagnostic` for a name that the later block `injector` injected: the
/// label on that block, the note and the help (decision
/// 0016-token-sequences-and-inject, §8) of [`move_help`] for `needer`.
fn injected_later(
    db: &Database,
    mut diagnostic: Diagnostic,
    injector: ComptimeBlockId,
    needer: Needer,
) -> Diagnostic {
    if let Some(span) = block_keyword_span(db, injector) {
        diagnostic =
            diagnostic.with_secondary_label(span, "injected by this later compile-time block");
    }
    diagnostic
        .with_note("injected only by a later compile-time block; blocks run in source order")
        .with_help(move_help(db, injector, needer))
}

/// The help that moves the later block `injector` before what needed its
/// name, `needer`, where moving it applies: within a class, the block moves
/// before the block that needed the name (``move that block before this
/// one``) or before the field whose type needed it (``move that block
/// before the field `x` ``); a block among the declarations moves before
/// the block (``move that block before this one``) or before the class of
/// that block or field (``move that block before `P` ``); a block of
/// another class cannot leave its class, so the class moves (``move `Q`
/// before `P` ``).
fn move_help(db: &Database, injector: ComptimeBlockId, needer: Needer) -> String {
    let ast = db.program_now();
    let class_of_block = |block: ComptimeBlockId| match ast.parent(block) {
        Some(NodeId::Class(class)) => Some(class),
        _ => None,
    };
    let quoted = |class: ClassId| {
        format!(
            "`{}`",
            type_name(db, &Type::Class(class)).unwrap_or_else(|| "?".to_owned())
        )
    };
    let mover = class_of_block(injector);
    let needing_class = match needer {
        Needer::Block(block) => class_of_block(block),
        Needer::Field(class, _) | Needer::Hook(class) => Some(class),
    };
    if mover.is_some() && mover == needing_class {
        return match needer {
            Needer::Block(_) | Needer::Hook(_) => "move that block before this one".to_owned(),
            Needer::Field(_, field) => {
                let name = ast
                    .field(field)
                    .and_then(|field| field.name())
                    .map_or("?", |name| name.text());
                format!("move that block before the field `{name}`")
            }
        };
    }
    let subject = mover.map_or_else(|| "that block".to_owned(), quoted);
    let object = needing_class.map_or_else(|| "this one".to_owned(), quoted);
    format!("move {subject} before {object}")
}

/// The block that injected the node `node` of the constructed program, if
/// a block's run injected it.
fn injector(db: &Database, node: NodeId) -> Option<ComptimeBlockId> {
    db.program_now().provenance(node)?.injecting_block()
}

/// Whether the block `block` had not finished when `point` blocks had: the
/// first `point` outcomes, in the order in which the blocks finished, do
/// not contain it. With construction on demand (decision 0025, §14) that
/// order is not the source order of the blocks.
fn is_later(db: &Database, block: ComptimeBlockId, point: usize) -> bool {
    !db.construction()
        .outcomes()
        .unwrap_or_default()
        .iter()
        .take(point)
        .any(|outcome| outcome.block() == block)
}

/// The expression of the constructed program whose span is `span`, if
/// there is one in a body or a type position.
fn expr_at(db: &Database, span: Span) -> Option<ExprId> {
    let ast = db.program_now();
    db.body_scopes().all_roots().find_map(|root| {
        ExprWalk::new(ast, root).find_map(|event| {
            let WalkEvent::Enter(id) = event else {
                return None;
            };
            (node_span(db, id.into()) == Some(span)).then_some(id)
        })
    })
}

/// The left side of the path of the constructed program whose name after
/// `::` is at `span`.
pub(crate) fn path_left_at(db: &Database, span: Span) -> Option<TypeExprId> {
    let ast = db.program_now();
    db.body_scopes().all_roots().find_map(|root| {
        ExprWalk::new(ast, root).find_map(|event| match event {
            WalkEvent::Enter(id) => match ast.expr(id) {
                Some(Expr::Path {
                    left,
                    name: Some(name),
                }) if name.provenance().span() == Some(span) => Some(*left),
                _ => None,
            },
            WalkEvent::Exit(_) => None,
        })
    })
}
