//! The types that anonymous class expressions create (decision
//! 0022-factories-and-identity, §2, §3), the creation log that keeps their
//! identities across re-analysis (§7), and their printed names (§9).
//!
//! # Creation
//!
//! The BIR of a class expression performs the three steps of §3 with the
//! terminator [`TerminatorKind::Class`](backseat_ir::TerminatorKind::Class),
//! which the host serves here ([`Creations::step`]):
//!
//! 1. `begin` allocates a handle in the state *being created* and assigns
//!    the creation's occurrence; `Self` denotes the handle from now on;
//! 2. `member i`, in member order, appends the member with the evaluated
//!    types: a field's type, or a static function's parameter types and
//!    return type, where a class is `E0058`;
//! 3. `end` runs the self-containment check (`E0061`) and completes the
//!    type, which is then logged.
//!
//! Reflection on a type being created sees the members appended so far. A
//! creation that fails or is canceled logs nothing; the host abandons its
//! open creations after the run ([`Creations::abandon`]), and the handle of
//! a failed fresh creation is never returned.
//!
//! # The creation log
//!
//! A creation belongs to the innermost unit that evaluates it, its
//! [`Owner`], and is the owner's `k`-th creation of the run (its
//! occurrence). A re-analysis that reaches the same occurrence of the same
//! owner with the same class expression re-creates the logged type: `Self`
//! denotes it again, and it is reused if the members' types are the same
//! handles; otherwise a new type replaces the entry. The log belongs to the
//! input revision and is not part of the journal.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

use backseat_ast::{
    AttributeId, ClassId, ComptimeBlockId, ExprId, FieldId, FunctionId, MemberId, NodeId,
};
use backseat_base::{Span, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{Refusal, TypeHandle};
use backseat_ir::{ClassLiteral, ClassStep};

use crate::database::{Database, FunctionSignature};
use crate::evaluation::EvaluationSite;
use crate::intrinsics::{IntrinsicFailure, Rejection};
use crate::memo::MemoId;
use crate::module::AllModules;
use crate::resolve::{node_span, with_primary};
use crate::ty::Type;

/// Code of the diagnostic for a class that contains itself.
pub(crate) const CONTAINS_ITSELF: &str = "E0061";
/// Code of the diagnostic for a class type as a parameter or return type.
const CLASS_VALUE: &str = "E0058";

/// The unit that owns a creation (decision 0022-factories-and-identity,
/// §7): an evaluation site, the run of a compile-time block, a hook run
/// (decision 0026-initialization-hooks-and-edit-ownership, §10), a site in
/// the body of a static function of a created type, for that type, or a
/// memo entry (§8).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Owner {
    /// An evaluation site outside compile-time-only functions.
    Site(EvaluationSite),
    /// The run of a compile-time block.
    Block(ComptimeBlockId),
    /// A hook run, keyed by its registration, the call of
    /// `on_class_complete`, and the class it runs for.
    Hook(ExprId, ClassId),
    /// An attribute run, keyed by its attribute and the class it runs for
    /// (decision 0036-attributes, §12).
    Attribute(AttributeId, ClassId),
    /// A site in the body of a static function of the created type, keyed
    /// by the type and the site (§6).
    Instance(TypeHandle, EvaluationSite),
    /// The miss of a memo entry, keyed by the factory and the arguments
    /// (§8): its creations don't advance the caller's occurrence.
    Memo(MemoId),
    /// The transformer run of an operator use (decision 0034, §5).
    Expansion(ExprId),
}

/// The state of a created type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// Its members are being evaluated.
    BeingCreated,
    /// It has all its members.
    Complete,
    /// Its creation failed or was abandoned; no evaluation returns it.
    Failed,
}

/// The members of a created type, in member order.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Members {
    /// The fields with their types.
    pub(crate) fields: Vec<(FieldId, Type)>,
    /// The static functions with their signatures.
    pub(crate) functions: Vec<(FunctionId, FunctionSignature)>,
    /// The evaluated types of each member, the input of reuse.
    types: Vec<Vec<TypeHandle>>,
}

/// A type that a class expression created.
#[derive(Clone, Debug)]
pub(crate) struct Created {
    /// The class expression.
    pub(crate) class: ClassId,
    /// The state.
    pub(crate) state: State,
    /// The members of the complete type.
    pub(crate) members: Members,
    /// The members appended so far while the type is (re-)created.
    draft: Option<Members>,
}

impl Created {
    /// The members that reflection sees: those appended so far while the
    /// type is created, otherwise all.
    pub(crate) fn visible(&self) -> &Members {
        self.draft.as_ref().unwrap_or(&self.members)
    }

    /// Whether reflection sees the type while it is (re-)created.
    pub(crate) const fn is_being_created(&self) -> bool {
        self.draft.is_some()
    }
}

/// The field at `index` of the created type `handle` with its type, as
/// reflection sees it (decision 0022-factories-and-identity, §3), or the
/// rejection `E0056` if the index is out of range; `None` if `handle` is no
/// created type.
pub(crate) fn field_at(
    db: &Database,
    handle: TypeHandle,
    index: i32,
) -> Option<Result<(FieldId, Type), IntrinsicFailure>> {
    let created = db.creations().get(handle)?;
    let fields = &created.visible().fields;
    if let Some(found) = usize::try_from(index)
        .ok()
        .and_then(|index| fields.get(index))
    {
        return Some(Ok(found.clone()));
    }
    let type_name =
        crate::database::type_name(db, &Type::Anonymous(handle)).unwrap_or_else(|| "?".to_owned());
    Some(Err((
        Refusal::Rejected,
        Some(Rejection::FieldIndex {
            index,
            type_name,
            count: fields.len(),
            is_class: true,
            incomplete: created.is_being_created(),
            pending: None,
        }),
    )))
}

/// An entry of the creation log.
#[derive(Clone, Debug)]
struct Entry {
    /// The class expression.
    class: ClassId,
    /// The type.
    handle: TypeHandle,
}

/// A creation that has begun and not ended, of one run.
#[derive(Clone, Debug)]
pub(crate) struct Open {
    /// The type being created.
    handle: TypeHandle,
    /// The log key, if the creation is logged.
    key: Option<(Owner, u32)>,
    /// Whether the creation re-creates the logged type.
    recreation: bool,
}

/// The run-specific state of the creations of one evaluation or block run:
/// its owner, the next occurrence and the open creations.
#[derive(Debug, Default)]
pub(crate) struct Run {
    /// The owner of the creations, or `None` for a run that is not a unit
    /// (an interpretation), whose creations are not logged.
    pub(crate) owner: Option<Owner>,
    /// The occurrence of the next creation.
    next: std::cell::Cell<u32>,
    /// The number of the next memoized call of the run (see
    /// [`crate::memo`]).
    memo_calls: std::cell::Cell<u32>,
    /// The creations that have begun and not ended, innermost last.
    open: RefCell<Vec<Open>>,
}

impl Run {
    /// The state of a run owned by `owner`.
    pub(crate) fn new(owner: Option<Owner>) -> Self {
        Self {
            owner,
            ..Self::default()
        }
    }

    /// The key of the next memoized call of the run in the use log, with
    /// the run's occurrence count at the call, or `None` for a run that is
    /// not a unit.
    pub(crate) fn next_memo_call(&self) -> Option<((Owner, u32), u32)> {
        let owner = self.owner?;
        let call = self.memo_calls.get();
        self.memo_calls.set(call.saturating_add(1));
        Some(((owner, call), self.next.get()))
    }
}

/// The created types and the creation log of an input revision, with the
/// references of the class expressions of BIR.
#[derive(Debug, Default)]
pub(crate) struct Creations {
    /// The created types by handle.
    types: RefCell<HashMap<TypeHandle, Created>>,
    /// The creation log.
    log: RefCell<HashMap<(Owner, u32), Entry>>,
    /// The class expression of each [`ClassLiteral`], by its number.
    literals: RefCell<Vec<ClassId>>,
}

impl Creations {
    /// The reference of the class expression `class` in BIR.
    pub(crate) fn literal(&self, class: ClassId) -> Option<ClassLiteral> {
        let mut literals = self.literals.borrow_mut();
        let index = if let Some(index) = literals.iter().position(|&known| known == class) {
            index
        } else {
            literals.push(class);
            literals.len().checked_sub(1)?
        };
        u32::try_from(index).ok().map(ClassLiteral::new)
    }

    /// The class expression of the reference `literal`.
    fn class(&self, literal: ClassLiteral) -> Option<ClassId> {
        let index = usize::try_from(literal.index()).ok()?;
        self.literals.borrow().get(index).copied()
    }

    /// The created type `handle`, if it is one.
    pub(crate) fn get(&self, handle: TypeHandle) -> Option<Created> {
        self.types.borrow().get(&handle).cloned()
    }

    /// The anonymous class expression that created the type `handle`, if
    /// it is a created type.
    pub(crate) fn class_of(&self, handle: TypeHandle) -> Option<ClassId> {
        self.types
            .borrow()
            .get(&handle)
            .map(|created| created.class)
    }

    /// The signature of the static function `function` of the created type
    /// `handle`, evaluated at its creation (decision
    /// 0022-factories-and-identity, §6); `None` if the type is no complete
    /// created type or has no such function.
    pub(crate) fn signature(
        &self,
        handle: TypeHandle,
        function: FunctionId,
    ) -> Option<FunctionSignature> {
        let types = self.types.borrow();
        let created = types.get(&handle)?;
        created
            .members
            .functions
            .iter()
            .find(|(known, _)| *known == function)
            .map(|(_, signature)| signature.clone())
    }

    /// The number of created types, failed ones included.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.types.borrow().len()
    }

    /// The logged handles with their class expressions and owners, each
    /// entry once.
    pub(crate) fn entries(&self) -> Vec<((Owner, u32), ClassId, TypeHandle)> {
        self.log
            .borrow()
            .iter()
            .map(|(&key, entry)| (key, entry.class, entry.handle))
            .collect()
    }

    /// Serves the step `step` of the class expression `literal` with the
    /// type values `values` for the run `run` (see the
    /// [module documentation](self)).
    ///
    /// # Errors
    ///
    /// Returns the refusal of a failed step: `E0058` for a class in a
    /// header, `E0061` for a class that contains itself, or an internal
    /// error for a violated invariant.
    pub(crate) fn step(
        &self,
        db: &Database,
        run: &Run,
        (literal, step): (ClassLiteral, ClassStep),
        values: &[TypeHandle],
    ) -> Result<TypeHandle, IntrinsicFailure> {
        let internal = |description: &str| (Refusal::Internal(description.to_owned()), None);
        let class = self
            .class(literal)
            .ok_or_else(|| internal("unknown class expression"))?;
        match step {
            ClassStep::Begin => self.begin(db, run, class),
            ClassStep::Member(index) => {
                let (&this, types) = values
                    .split_first()
                    .ok_or_else(|| internal("a member step without a type"))?;
                self.member(db, (this, class), index, types)?;
                Ok(this)
            }
            ClassStep::End => {
                let &[this] = values else {
                    return Err(internal("an end step without the type"));
                };
                self.end(db, run, this)
            }
        }
    }

    /// Step 1: allocates the type of `class`, or re-creates the logged one.
    fn begin(
        &self,
        db: &Database,
        run: &Run,
        class: ClassId,
    ) -> Result<TypeHandle, IntrinsicFailure> {
        let key = run.owner.map(|owner| {
            let occurrence = run.next.get();
            run.next.set(occurrence.saturating_add(1));
            (owner, occurrence)
        });
        let logged = key
            .and_then(|key| self.log.borrow().get(&key).cloned())
            .filter(|entry| entry.class == class);
        let (handle, recreation) = if let Some(entry) = logged {
            if let Some(created) = self.types.borrow_mut().get_mut(&entry.handle) {
                created.draft = Some(Members::default());
            }
            (entry.handle, true)
        } else {
            {
                let handle = db
                    .allocate_type(&|handle| Type::Anonymous(handle))
                    .ok_or_else(table_full)?;
                self.types.borrow_mut().insert(
                    handle,
                    Created {
                        class,
                        state: State::BeingCreated,
                        members: Members::default(),
                        draft: Some(Members::default()),
                    },
                );
                (handle, false)
            }
        };
        run.open.borrow_mut().push(Open {
            handle,
            key,
            recreation,
        });
        Ok(handle)
    }

    /// Step 2: appends the member `index` of `class` with the types
    /// `types` to the type `this`.
    fn member(
        &self,
        db: &Database,
        (this, class): (TypeHandle, ClassId),
        index: u32,
        types: &[TypeHandle],
    ) -> Result<(), IntrinsicFailure> {
        let internal = |description: &str| (Refusal::Internal(description.to_owned()), None);
        let ast = db.program_now();
        let member = usize::try_from(index)
            .ok()
            .and_then(|index| ast.class(class)?.members().get(index).copied())
            .ok_or_else(|| internal("unknown member"))?;
        let resolved: Vec<Type> = types
            .iter()
            .map(|&handle| db.type_for_handle(handle).unwrap_or(Type::Error))
            .collect();
        let mut table = self.types.borrow_mut();
        let created = table
            .get_mut(&this)
            .ok_or_else(|| internal("unknown type being created"))?;
        let draft = created
            .draft
            .as_mut()
            .ok_or_else(|| internal("the type is not being created"))?;
        match member {
            MemberId::Field(field) => {
                let ty = resolved
                    .first()
                    .cloned()
                    .ok_or_else(|| internal("a field without a type"))?;
                draft.fields.push((field, ty));
            }
            MemberId::Function(function) => {
                let header =
                    crate::scope::header_types(ast, crate::ty::Callable::Function(function));
                for (position, ty) in header.iter().zip(&resolved) {
                    if ty.is_class() {
                        drop(table);
                        return Err(class_in_header(db, *position, ty));
                    }
                }
                let (return_type, params) = resolved
                    .split_last()
                    .ok_or_else(|| internal("a static function without a return type"))?;
                draft.functions.push((
                    function,
                    FunctionSignature::new(params.to_vec(), return_type.clone()),
                ));
            }
            MemberId::ComptimeBlock(_) => return Err(internal("a block member was created")),
        }
        draft.types.push(types.to_vec());
        Ok(())
    }

    /// Step 3: checks and completes the type `this`, and logs it.
    fn end(
        &self,
        db: &Database,
        run: &Run,
        this: TypeHandle,
    ) -> Result<TypeHandle, IntrinsicFailure> {
        let internal = |description: &str| (Refusal::Internal(description.to_owned()), None);
        let open = run
            .open
            .borrow_mut()
            .pop()
            .filter(|open| open.handle == this)
            .ok_or_else(|| internal("the creation that ends was not begun"))?;
        let created = self
            .get(this)
            .ok_or_else(|| internal("unknown type being created"))?;
        let draft = created
            .draft
            .clone()
            .ok_or_else(|| internal("the type is not being created"))?;
        if let Some(diagnostic) = self_containment(db, this, &draft) {
            self.fail(&open);
            return Err((
                Refusal::Rejected,
                Some(Rejection::Creation(Box::new(diagnostic))),
            ));
        }
        let mut table = self.types.borrow_mut();
        let handle = if open.recreation && created.members.types == draft.types {
            this
        } else if open.recreation {
            // The logged type keeps its members; a new type replaces it.
            drop(table);
            let handle = db
                .allocate_type(&|handle| Type::Anonymous(handle))
                .ok_or_else(table_full)?;
            table = self.types.borrow_mut();
            table.insert(
                handle,
                Created {
                    class: created.class,
                    state: State::Complete,
                    members: draft,
                    draft: None,
                },
            );
            handle
        } else {
            if let Some(created) = table.get_mut(&this) {
                created.members = draft;
            }
            this
        };
        if let Some(created) = table.get_mut(&this) {
            created.draft = None;
            if created.state == State::BeingCreated {
                created.state = State::Complete;
            }
        }
        drop(table);
        if let Some(key) = open.key {
            self.log.borrow_mut().insert(
                key,
                Entry {
                    class: created.class,
                    handle,
                },
            );
        }
        Ok(handle)
    }

    /// Ends the open creation `open` without a type.
    fn fail(&self, open: &Open) {
        if let Some(created) = self.types.borrow_mut().get_mut(&open.handle) {
            created.draft = None;
            if !open.recreation {
                created.state = State::Failed;
            }
        }
    }

    /// Abandons the creations of the run `run` that have not ended: the run
    /// failed or was canceled, so they log nothing.
    pub(crate) fn abandon(&self, run: &Run) {
        let open = std::mem::take(&mut *run.open.borrow_mut());
        for open in open.iter().rev() {
            self.fail(open);
        }
    }

    /// The printed name of the created type `handle` (decision
    /// 0022-factories-and-identity, §9): `class@L:C` at its class
    /// expression's `class` keyword, with `#n` if the logged types of class
    /// expressions at that source position are several, qualified in a
    /// project by the module of the file that holds the position,
    /// `b::class@2:5#1` (decision 0025-modules-imports-and-the-scheduler,
    /// §10). The counter is per module and position.
    pub(crate) fn name(&self, db: &Database, handle: TypeHandle) -> Option<String> {
        let created = self.get(handle)?;
        let position = class_position(db, created.class)?;
        let base = format!("class@{}", line_col(db, position));
        let ordered = self.ordered_at(db, position);
        let name = match ordered.iter().position(|&known| known == handle) {
            Some(index) if ordered.len() > 1 => format!("{base}#{}", index.saturating_add(1)),
            Some(_) | None => base,
        };
        Some(db.qualified_in_file(Some(position.0.file()), name))
    }

    /// The symbol name of the created type `handle`: its printed name,
    /// always with `#n` (decision 0022-factories-and-identity, §9).
    pub(crate) fn numbered_name(&self, db: &Database, handle: TypeHandle) -> Option<String> {
        let created = self.get(handle)?;
        let position = class_position(db, created.class)?;
        let base = format!("class@{}", line_col(db, position));
        let index = self
            .ordered_at(db, position)
            .iter()
            .position(|&known| known == handle)
            .unwrap_or(0);
        Some(db.qualified_in_file(
            Some(position.0.file()),
            format!("{base}#{}", index.saturating_add(1)),
        ))
    }

    /// The logged types of the class expressions at the source position
    /// `position`, of attached code, in the fixed order of decision
    /// 0022-factories-and-identity, §9.
    fn ordered_at(&self, db: &Database, position: (Span, TextSize)) -> Vec<TypeHandle> {
        let mut entries: Vec<(Vec<u64>, TypeHandle)> = self
            .entries()
            .into_iter()
            .filter(|&(_, class, _)| {
                crate::memo::is_attached(db, class.into())
                    && class_position(db, class) == Some(position)
            })
            .map(|(key, _, handle)| (self.order(db, key), handle))
            .collect();
        entries.sort();
        entries.into_iter().map(|(_, handle)| handle).collect()
    }

    /// The key of the fixed order of the log entry `key` (decision
    /// 0022-factories-and-identity, §9): the owning unit
    /// ([`unit_key`](Self::unit_key)), then the occurrence. Occurrence `k`
    /// is `2k + 1`, so that the creations of a memo entry, ordered at the
    /// first call of its key with the occurrence count `c` there as `2c`,
    /// come after the unit's earlier creations and before its later ones
    /// (rule 3).
    fn order(&self, db: &Database, (owner, occurrence): (Owner, u32)) -> Vec<u64> {
        let mut key = self.unit_key(db, owner, &mut Vec::new());
        key.push(u64::from(occurrence).saturating_mul(2).saturating_add(1));
        key
    }

    /// The key of the fixed order of the unit `owner`, without an
    /// occurrence: the unit in source order, copies of injected code by
    /// their injection. A site in the body of a static function of a
    /// created type is ordered by its type's order, then by the site (§9),
    /// so its key extends the key of the type's own entry; a memo entry is
    /// ordered at the first call of its key, or last if no call in
    /// attached code used it. The entries in `visiting` are being ordered
    /// already (see [`crate::memo::Memos::first_use`]).
    pub(crate) fn unit_key(
        &self,
        db: &Database,
        owner: Owner,
        visiting: &mut Vec<MemoId>,
    ) -> Vec<u64> {
        let site_key = |site: EvaluationSite| {
            let node = crate::memo::site_node(site);
            (node_span(db, node), node_index(node))
        };
        // Module-path order first, then the position (decision
        // 0025-modules-imports-and-the-scheduler, §10).
        let position = |start: Option<Span>| {
            start.map_or([u64::MAX, u64::MAX], |span| {
                [
                    db.file_rank(span.file())
                        .and_then(|rank| u64::try_from(rank).ok())
                        .unwrap_or(u64::MAX),
                    u64::from(u32::from(span.range().start())),
                ]
            })
        };
        match owner {
            Owner::Site(site) => {
                let (start, index) = site_key(site);
                let [rank, offset] = position(start);
                vec![rank, offset, index]
            }
            Owner::Block(block) => {
                let [rank, offset] = position(crate::construct::block_keyword_span(db, block));
                vec![rank, offset, u64::from(block.index())]
            }
            // At the class's closing `}`, or for a class that a module-level
            // block injected at that block's closing `}`, after the block's
            // own unit, then by injection order; then the attribute units in
            // written order, then the hook units by registration order
            // (decision 0026-initialization-hooks-and-edit-ownership, §10;
            // decision 0036-attributes, §12).
            Owner::Hook(registration, class) => {
                let (point, injected) = crate::hooks::order_point(db, class);
                let [rank, offset] = position(point);
                vec![
                    rank,
                    offset,
                    u64::from(u32::MAX),
                    injected,
                    1,
                    crate::hooks::registration_order(db, registration, class),
                ]
            }
            Owner::Attribute(attribute, class) => {
                let (point, injected) = crate::hooks::order_point(db, class);
                let [rank, offset] = position(point);
                let written = db
                    .program_now()
                    .class(class)
                    .and_then(|node| {
                        node.attributes()
                            .iter()
                            .position(|&known| known == attribute)
                    })
                    .and_then(|index| u64::try_from(index).ok())
                    .unwrap_or(u64::MAX);
                vec![rank, offset, u64::from(u32::MAX), injected, 0, written]
            }
            Owner::Instance(handle, site) => {
                let mut key = self.type_order(db, handle);
                let (start, index) = site_key(site);
                key.extend(position(start));
                key.push(index);
                key
            }
            Owner::Memo(id) => crate::memo::owner_key(db, owner, visiting)
                .unwrap_or_else(|| vec![u64::MAX, u64::from(id.index())]),
            // A transformer run at its use's operator token (decision 0034,
            // §5).
            Owner::Expansion(use_) => {
                let symbol = match db.program_now().expr(use_) {
                    Some(backseat_ast::Expr::Operator { symbol, .. }) => symbol.provenance().span(),
                    _ => None,
                };
                let [rank, offset] = position(symbol);
                vec![rank, offset, u64::from(use_.index())]
            }
        }
    }

    /// The key of the fixed order of the created type `handle`: that of
    /// its log entry, or the largest key if it has none (a type that was
    /// replaced).
    fn type_order(&self, db: &Database, handle: TypeHandle) -> Vec<u64> {
        let key = self
            .log
            .borrow()
            .iter()
            .find(|(_, entry)| entry.handle == handle)
            .map(|(&key, _)| key);
        // A log entry's owner is a type created before it, so the recursion
        // ends.
        key.map_or_else(|| vec![u64::MAX], |key| self.order(db, key))
    }

    /// The created types in the fixed order of decision
    /// 0022-factories-and-identity, §9, by their entries' keys: the order of
    /// the analyses of their static functions' bodies and of their lowered
    /// static functions (§6).
    pub(crate) fn sort_by_order(&self, db: &Database, handles: &mut [TypeHandle]) {
        handles.sort_by_cached_key(|&handle| {
            let position = self
                .class_of(handle)
                .and_then(|class| class_position(db, class))
                .map(|(span, offset)| (db.file_rank(span.file()), offset));
            (position, self.type_order(db, handle))
        });
    }
}

/// The refusal for a type table without free handles.
fn table_full() -> IntrinsicFailure {
    (Refusal::Internal("the type table is full".to_owned()), None)
}

/// The arena index of `node`, which orders copies of injected code by
/// their injection.
fn node_index(node: NodeId) -> u64 {
    u64::from(match node {
        NodeId::Expr(id) => id.index(),
        NodeId::Stmt(id) => id.index(),
        NodeId::TypeExpr(id) => id.index(),
        NodeId::Module(_)
        | NodeId::Import(_)
        | NodeId::Init(_)
        | NodeId::Function(_)
        | NodeId::ExternFunction(_)
        | NodeId::ComptimeBlock(_)
        | NodeId::Class(_)
        | NodeId::Field(_)
        | NodeId::Attribute(_)
        | NodeId::ParamList(_)
        | NodeId::Param(_)
        | NodeId::Block(_)
        | NodeId::Binding(_) => 0,
    })
}

/// The source position of the `class` keyword of the class expression
/// `class`: its span's file and start.
pub(crate) fn class_position(db: &Database, class: ClassId) -> Option<(Span, TextSize)> {
    let span = node_span(db, class.into())?;
    Some((
        Span::new(
            span.file(),
            backseat_base::TextRange::empty(TextSize::new(0)),
        ),
        span.range().start(),
    ))
}

/// The one-based `L:C` of `position`.
fn line_col(db: &Database, (span, offset): (Span, TextSize)) -> String {
    db.line_index(span.file())
        .and_then(|index| index.line_col(offset).ok())
        .map_or_else(|| "?:?".to_owned(), |line_col| line_col.to_string())
}

/// The diagnostic `E0058` for the class type `ty` that the header type
/// position `position` of a static function of an anonymous class evaluated
/// to at creation (decision 0022-factories-and-identity, §3), with the help
/// for a parameter type or for the return type.
fn class_in_header(
    db: &Database,
    position: backseat_ast::TypeExprId,
    ty: &Type,
) -> IntrinsicFailure {
    let name = crate::database::type_name(db, ty).unwrap_or_else(|| "?".to_owned());
    let diagnostic = with_primary(
        Diagnostic::error("class values are not supported yet").with_code(CLASS_VALUE),
        node_span(db, position.into()),
        "a class type",
    )
    .with_note(format!(
        "`{name}` is a class, and classes have no values yet"
    ))
    .with_help(crate::resolve::class_value_help(matches!(
        db.program_now().parent(position),
        Some(NodeId::Param(_))
    )));
    (
        Refusal::Rejected,
        Some(Rejection::Creation(Box::new(diagnostic))),
    )
}

/// The classes that a field of type `ty` holds directly: the type itself if
/// it is a class, nothing otherwise.
const fn class_node(ty: &Type) -> Option<Node> {
    match ty {
        Type::Class(class) => Some(Node::Declared(*class)),
        Type::Anonymous(handle) => Some(Node::Anonymous(*handle)),
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => None,
    }
}

/// A node of the containment graph: a class by identity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Node {
    /// A declared class.
    Declared(ClassId),
    /// A created type.
    Anonymous(TypeHandle),
}

/// The fields of the class `node` with their types, in member order.
pub(crate) fn fields_of_node(db: &Database, node: Node) -> Vec<(FieldId, Type)> {
    match node {
        Node::Declared(class) => db
            .fields_now(class)
            .iter()
            .filter_map(|&field| Some((field, db.field_record(field)?.ty)))
            .collect(),
        Node::Anonymous(handle) => db
            .creations()
            .get(handle)
            .map(|created| created.visible().fields.clone())
            .unwrap_or_default(),
    }
}

/// The printed name of the class `node`.
pub(crate) fn node_name(db: &Database, node: Node) -> String {
    let ty = match node {
        Node::Declared(class) => Type::Class(class),
        Node::Anonymous(handle) => Type::Anonymous(handle),
    };
    crate::database::type_name(db, &ty).unwrap_or_else(|| "?".to_owned())
}

/// The shortest chain of fields from `from` back to `to`: each step a field
/// of the class before it whose type is the next class, or `None` if `to`
/// is not reachable. `start` gives the fields of the first class.
pub(crate) fn shortest_chain(
    db: &Database,
    start: &[(FieldId, Type)],
    to: Node,
) -> Option<Vec<(FieldId, Node)>> {
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    for (field, ty) in start {
        if let Some(node) = class_node(ty) {
            queue.push_back(vec![(*field, node)]);
        }
    }
    while let Some(path) = queue.pop_front() {
        let &(_, last) = path.last()?;
        if last == to {
            return Some(path);
        }
        if !seen.insert(last) {
            continue;
        }
        for (field, ty) in fields_of_node(db, last) {
            if let Some(node) = class_node(&ty) {
                let mut next = path.clone();
                next.push((field, node));
                queue.push_back(next);
            }
        }
    }
    None
}

/// The diagnostics `E0061` for the declared classes that contain themselves
/// (decision 0022-factories-and-identity, §5): one per strongly connected
/// component of the containment graph with a cycle, at the class of the
/// component that comes first in source order, on its first field in
/// member order whose type is in the component, with the shortest cycle
/// through that field.
pub(crate) fn declared_cycles(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let classes: Vec<ClassId> = ast
        .all_classes()
        .map(|(class, _)| class)
        .filter(|&class| ast.class(class).is_some_and(|node| !node.is_anonymous()))
        .collect();
    let mut reported: HashSet<ClassId> = HashSet::new();
    let mut diagnostics = Vec::new();
    for &class in &classes {
        if reported.contains(&class) {
            continue;
        }
        let start = Node::Declared(class);
        let fields = fields_of_node(db, start);
        let Some(chain) = fields
            .iter()
            .find_map(|field| shortest_chain(db, std::slice::from_ref(field), start))
        else {
            continue;
        };
        // The component: the classes that `class` reaches and that reach it.
        for &other in &classes {
            let node = Node::Declared(other);
            if other == class
                || (shortest_chain(db, &fields, node).is_some()
                    && shortest_chain(db, &fields_of_node(db, node), start).is_some())
            {
                reported.insert(other);
            }
        }
        let name = node_name(db, start);
        diagnostics.push(containment_diagnostic(
            db,
            (start, &name),
            &chain,
            |field| ast.field(field).map(backseat_ast::Field::ty),
        ));
    }
    diagnostics
}

/// The diagnostic `E0061` for the type `this` with the members `draft` if
/// it contains itself (decision 0022-factories-and-identity, §5), labeled
/// on the first field of the shortest cycle.
fn self_containment(db: &Database, this: TypeHandle, draft: &Members) -> Option<Diagnostic> {
    let to = Node::Anonymous(this);
    // The first field in member order on a cycle, with its shortest chain.
    let chain = draft
        .fields
        .iter()
        .find_map(|field| shortest_chain(db, std::slice::from_ref(field), to))?;
    let name = node_name(db, to);
    Some(containment_diagnostic(db, (to, &name), &chain, |field| {
        db.program_now().field(field).map(backseat_ast::Field::ty)
    }))
}

/// The diagnostic `E0061` for the class `start` named `name`, which
/// contains itself through the fields of `chain` (decision
/// 0022-factories-and-identity, §5): the primary label on the first
/// field's type, "contains `B`", one label per further field, "`B` contains
/// `A` here", the note with the cycle and the help.
pub(crate) fn containment_diagnostic(
    db: &Database,
    (start, name): (Node, &str),
    chain: &[(FieldId, Node)],
    position: impl Fn(FieldId) -> Option<backseat_ast::TypeExprId>,
) -> Diagnostic {
    let field_name = |field: FieldId| {
        db.program_now()
            .field(field)
            .and_then(backseat_ast::Field::name)
            .map_or_else(|| "?".to_owned(), |name| name.text().to_owned())
    };
    let span = |field: FieldId| position(field).and_then(|ty| node_span(db, ty.into()));
    let mut diagnostic =
        Diagnostic::error(format!("class `{name}` contains itself")).with_code(CONTAINS_ITSELF);
    let mut owner = start;
    let mut cycle = Vec::new();
    for (index, &(field, node)) in chain.iter().enumerate() {
        let target = node_name(db, node);
        cycle.push(format!("{}.{}", node_name(db, owner), field_name(field)));
        if index == 0 {
            diagnostic = with_primary(diagnostic, span(field), &format!("contains `{target}`"));
        } else if let Some(span) = span(field) {
            diagnostic = diagnostic.with_secondary_label(
                span,
                format!("`{}` contains `{target}` here", node_name(db, owner)),
            );
        }
        owner = node;
    }
    cycle.push(name.to_owned());
    diagnostic
        .with_note(format!("cycle: {}", cycle.join(" → ")))
        .with_help("a field holds its value directly, so the class would have infinite size; remove the field")
}

#[cfg(test)]
mod tests {
    use backseat_ast::{DeclId, Stmt, lower};
    use backseat_base::SourceMap;

    use super::*;
    use crate::Definition;

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The type bound by the first `comptime let` of the function named `name`.
    fn bound(db: &Database, name: &str) -> TypeHandle {
        let Some(Definition::Function(function)) = db.lookup_now(name) else {
            panic!("`{name}` is not a function");
        };
        let ast = db.program_now();
        let body = ast.block(ast.function(function).unwrap().body()).unwrap();
        let statement = body
            .statements()
            .iter()
            .copied()
            .find(|&statement| matches!(ast.stmt(statement), Some(Stmt::ComptimeLet { .. })))
            .unwrap();
        match db.memoized_value(EvaluationSite::Binding(statement)) {
            Some(backseat_interpreter::Value::Type(handle)) => handle,
            other => panic!("expected a type, found {other:?}"),
        }
    }

    /// The printed names of the logged types, sorted.
    fn names(db: &Database) -> Vec<String> {
        let mut names: Vec<String> = db
            .creations()
            .entries()
            .into_iter()
            .filter_map(|(_, _, handle)| db.creations().name(db, handle))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_analysis_after_an_injection_reuses_the_logged_type() {
        // The identity fixture of decision 0019, §14: `probe` is analyzed during the block's run
        // and again in the constructed program. The run logs the type it creates; the second
        // analysis binds the logged type to `A`, so there is one created type and one `get`.
        let db = database(
            "function Box(T: Type) ~> Type {
    class {
        function get() ~> I32 {
            1
        }
    }
}

function probe() ~> I32 {
    comptime let A = Box(I32);
    A::get()
}

comptime {
    probe();
    inject(`{ function marker() ~> I32 { 0 } }`);
}

function main() ~> I32 {
    probe()
}
",
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let handle = bound(&db, "probe");
        let logged: Vec<TypeHandle> = db
            .creations()
            .entries()
            .into_iter()
            .map(|(_, _, handle)| handle)
            .collect();
        assert_eq!(logged, [handle]);
        assert_eq!(db.type_for_handle(handle), Some(Type::Anonymous(handle)));
        assert_eq!(names(&db), ["class@2:5"]);
        let crate::bir::CheckedBir::Built(program) = db.bir().unwrap() else {
            panic!("the program has no BIR");
        };
        let gets: Vec<&str> = program
            .functions()
            .map(|(_, function)| function.name())
            .filter(|name| name.ends_with("::get"))
            .collect();
        assert_eq!(gets, ["class@2:5#1::get"]);
    }

    #[test]
    fn a_canceled_block_reuses_its_own_creations_when_it_runs_again() {
        // The block creates its type, then is canceled when the host serves `stop`. The log
        // survives the cancellation, and the next run of the block reuses the logged type
        // (decision 0022-factories-and-identity, §7).
        let db = database(
            "function Box(T: Type) ~> Type {
    class { value: T; }
}

function stop() ~> I32 {
    0
}

comptime {
    field_count(Box(I32));
    stop();
}

function main() ~> I32 {
    0
}
",
        );
        let Some(Definition::Function(stop)) = db.lookup_now("stop") else {
            panic!("`stop` is not a function");
        };
        db.cancel_at(crate::evaluation::CancelPoint::Host(stop));
        assert_eq!(db.diagnostics(), Err(crate::Canceled));
        let logged = |db: &Database| -> Vec<TypeHandle> {
            db.creations()
                .entries()
                .into_iter()
                .map(|(_, _, handle)| handle)
                .collect()
        };
        let first = logged(&db);
        assert_eq!(first.len(), 1);

        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(logged(&db), first);
        assert_eq!(db.creations().count(), 1);
        assert_eq!(names(&db), ["class@2:5"]);
    }

    #[test]
    fn a_class_whose_reflected_class_grew_is_created_again() {
        // During the block's run, `P` has one field, so the member is `Unit`; after the
        // injection, two, so it is `Type`: the inputs differ, and a new type replaces the entry.
        let db = database(
            "class Q { a: I32; b: Unit; c: Type; }

function Make() ~> Type {
    class { m: FieldType(Q, field_count(P)); }
}

function probe() ~> I32 {
    comptime let A = Make();
    0
}

class P {
    x: I32;
    comptime {
        probe();
        inject(`{ y: I32; }`);
    }
}

function main() ~> I32 {
    probe()
}
",
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let handle = bound(&db, "probe");
        assert_eq!(db.creations().count(), 2);
        let created = db.creations().get(handle).unwrap();
        assert_eq!(created.state, State::Complete);
        assert_eq!(created.members.fields.len(), 1);
        assert_eq!(created.members.fields[0].1, Type::Type);
        // The replaced entry is not numbered.
        assert_eq!(names(&db), ["class@4:5"]);
    }

    #[test]
    fn copies_of_an_injected_literal_are_numbered_by_their_injections() {
        // Decision 0022, Examples: `First.inner` and `Second.inner`.
        let db = database(
            "function emit(name: TokenSequence) ~> Unit {
    inject(`{ class $(name) { inner: class { }; } }`);
}

comptime {
    emit(`{ First }`);
    emit(`{ Second }`);
}

function main() ~> I32 {
    0
}
",
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let ast = db.program_now();
        let inner = |class: &str| {
            let Some(Definition::Class(class)) = db.lookup_now(class) else {
                panic!("`{class}` is not a class");
            };
            let field = db.fields_now(class)[0];
            let ty = db.construction().field_record(field).unwrap().ty;
            crate::instance::render(&db, &crate::database::type_name(&db, &ty).unwrap())
        };
        assert!(ast.all_decls().any(|decl| matches!(decl, DeclId::Class(_))));
        assert_eq!(inner("First"), "class@2:38#1");
        assert_eq!(inner("Second"), "class@2:38#2");
        // The units of the two field sites collide too and are numbered the same way.
        let units: Vec<String> = db
            .evaluation_units()
            .unwrap()
            .iter()
            .map(|unit| unit.name().to_owned())
            .filter(|name| name.starts_with("type@"))
            .collect();
        assert_eq!(units, ["type@2:38#1", "type@2:38#2"]);
    }

    #[test]
    fn a_failed_creation_logs_nothing_and_its_type_is_failed() {
        let db = database(
            "function Make() ~> Type {
    class { a: I32; b: FieldType(Self, 1); }
}

function main() ~> I32 {
    comptime field_count(Make())
}
",
        );
        assert_eq!(db.diagnostics().unwrap().len(), 1);
        assert_eq!(db.creations().entries(), []);
        let failed = db
            .creations()
            .types
            .borrow()
            .values()
            .map(|created| created.state)
            .collect::<Vec<_>>();
        assert_ne!(failed, []);
        assert!(failed.iter().all(|&state| state == State::Failed));
    }
    #[test]
    fn a_creation_that_fails_a_check_known_per_call_logs_nothing() {
        // Decision 0029-parameter-dependent-paths, §10: the field type `T::make()` is a check
        // point against `Type`; `Point::make` returns `I32`, so the check fails the creation,
        // which logs nothing.
        let db = database(
            "class Point {
    function make() ~> I32 { 3 }
}

function Wrap(T: Type) ~> Type {
    class { inner: T::make(); }
}

function main() ~> I32 {
    comptime field_count(Wrap(Point))
}
",
        );
        let codes: Vec<_> = db
            .diagnostics()
            .unwrap()
            .iter()
            .filter_map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
            .collect();
        assert_eq!(codes, ["E0007"]);
        assert_eq!(db.creations().entries(), []);
        let states = db
            .creations()
            .types
            .borrow()
            .values()
            .map(|created| created.state)
            .collect::<Vec<_>>();
        assert_ne!(states, []);
        assert!(states.iter().all(|&state| state == State::Failed));
    }

    #[test]
    fn a_lookup_in_a_type_still_being_created_fails_both_creations() {
        // The example "A type still being created" of decision 0029-parameter-dependent-paths:
        // `Wrap(Self)` looks up `Make` in `class@3:5` while it is being created: `E0059` (a
        // static function that does not exist); both creations fail and log nothing.
        let db = database(
            "function Wrap(T: Type) ~> Type { class { x: T::Make(); } }
function Outer() ~> Type {
    class {
        a: Wrap(Self);
        function Make() ~> Type { I32 }
    }
}

function main() ~> I32 {
    comptime field_count(Outer())
}
",
        );
        let [diagnostic] = db.diagnostics().unwrap() else {
            panic!("one diagnostic expected: {:?}", db.diagnostics());
        };
        assert_eq!(
            diagnostic.message(),
            "no static function `Make` in class `class@3:5`"
        );
        assert_eq!(
            diagnostic.notes(),
            [
                "class `class@3:5` is still being created; its static functions can be called \
              once it is complete"
            ]
        );
        assert_eq!(db.creations().entries(), []);
        let states = db
            .creations()
            .types
            .borrow()
            .values()
            .map(|created| created.state)
            .collect::<Vec<_>>();
        assert_eq!(states, [State::Failed, State::Failed]);
    }
}
