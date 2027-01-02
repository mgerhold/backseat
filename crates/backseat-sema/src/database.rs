//! The semantic database: input, revision, memoized derived results and the
//! query interface.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;

use backseat_ast::{
    Ast, BindingId, ClassId, ComptimeBlockId, DeclId, ExprId, ExternFunctionId, FieldId,
    FunctionId, MemberId, ModuleId, NodeId, ParamId, PrecedenceId, TypeExpr, TypeExprId,
};
use backseat_base::{FileId, LineIndex, ModulePath, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Diagnostics, Severity};
use backseat_interpreter::{
    ExecutionPolicy, SpliceLiteral, TokenSequenceHandle, TypeHandle, Value,
};
use backseat_ir::{FuncId, Function, Intrinsic, Program};

use crate::bir::{
    self, BirBuildError, CalledFunctions, CheckedBir, CheckedFunctionBir, ConstructionIds,
    ProgramTable,
};
use crate::class;
use crate::construct::FieldRecord;
use crate::construct::{self, BlockOutcome, Construction};
use crate::created::Creations;
use crate::entry_point;
use crate::environment::{Environment, EnvironmentInput};
#[cfg(test)]
use crate::evaluation::CancelPoint;
use crate::evaluation::{
    self, Canceled, EvaluationFailure, EvaluationSite, EvaluationState, InterpretError, Sites,
};
use crate::imports::Imports;
use crate::initialization::Registration;
use crate::inject;
use crate::instance::{CreatedFunctions, Markers, Printed};
use crate::kept;
use crate::module::{AllModules, ModuleOf};
use crate::naming;
use crate::project::{ModuleTree, Project, ProjectModule};
use crate::resolve::{self, node_span};
use crate::runtime;
use crate::scope::{
    BodyScopes, FileScope, Owner, SELF, anonymous_class_of, anonymous_functions, class_of,
    enclosing_class, program_functions, site_expr,
};
use crate::tokens::{CreatedSequences, Sequence, SequenceToken, TokenSequences};
use crate::tracking::{Computed, Entry, Key, Memo, Tracker};
use crate::ty::{Callable, Type};
use crate::typeck::{self, ExprTypes};

/// A revision of the database's input.
///
/// Every change of the input produces a new, greater revision. Derived
/// results are valid only for the revision they were computed in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Revision(u64);

impl Revision {
    /// The revision of a newly created database.
    const INITIAL: Self = Self(0);

    /// The revision after this one.
    ///
    /// Saturates instead of overflowing; 2⁶⁴ input changes are not
    /// reachable in practice.
    const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// What a name denotes.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Definition {
    /// A function declared in the file.
    Function(FunctionId),
    /// An extern function declared in the file (decision
    /// 0017-first-output-slice, §3, §6). It shares the namespace with the
    /// other functions; a call of it requires an unsafe context.
    ExternFunction(ExternFunctionId),
    /// A built-in type, which an intrinsic declaration of the core library
    /// `core` declares (see the
    /// [crate documentation](crate#the-core-library-and-the-prelude)). Used
    /// as an expression, it is a value of type [`Type::Type`].
    BuiltinType(Type),
    /// A class declared in the file (decision 0020-classes-and-type-values,
    /// §1): the class itself, which a name of it or `Self` inside it
    /// denotes (§5). It shares the namespace with the functions and extern
    /// functions and takes precedence over the prelude. Used as an
    /// expression, it is a value of type [`Type::Type`].
    Class(ClassId),
    /// A compile-time-only binding introduced by a `comptime let` of the
    /// same body (decision 0009-compile-time-expressions, §6).
    Binding(BindingId),
    /// A parameter of the function whose body contains the name (decision
    /// 0017-first-output-slice, §2). It is a runtime value: using it in a
    /// compile-time context is an error.
    Param(ParamId),
    /// A compiler intrinsic, which an intrinsic declaration of the core
    /// library `core` declares (decision 0015-capability-gate, §5). It is no value: its name may only be the
    /// callee of a call.
    Intrinsic(Intrinsic),
    /// `Self` inside the anonymous class expression `ClassId` (decision
    /// 0022-factories-and-identity, §3, §4): the type that the expression's
    /// evaluation is creating, known only then. Used as an expression, it
    /// is a value of type [`Type::Type`].
    AnonymousSelf(ClassId),
    /// A precedence group declared in a module (decision 0032, §6): a
    /// declaration of the module's namespace, which only the operator and
    /// precedence declarations name. It is neither a type nor a value.
    Group(PrecedenceId),
}

impl Definition {
    /// Whether the name denotes a type. Used as an expression, such a name
    /// is a value of type [`Type::Type`] (decision
    /// 0020-classes-and-type-values, §6).
    ///
    /// The types of the prelude and the declared classes are types.
    #[must_use]
    pub const fn is_type(&self) -> bool {
        match self {
            Self::BuiltinType(_) | Self::Class(_) | Self::AnonymousSelf(_) => true,
            Self::Function(_)
            | Self::ExternFunction(_)
            | Self::Binding(_)
            | Self::Param(_)
            | Self::Intrinsic(_)
            | Self::Group(_) => false,
        }
    }

    /// The function that the name denotes, if it denotes a function or an
    /// extern function, like [`Type::callable`].
    pub(crate) const fn callable(&self) -> Option<Callable> {
        match self {
            Self::Function(function) => Some(Callable::Function(*function)),
            Self::ExternFunction(function) => Some(Callable::Extern(*function)),
            Self::BuiltinType(_)
            | Self::Class(_)
            | Self::AnonymousSelf(_)
            | Self::Binding(_)
            | Self::Param(_)
            | Self::Intrinsic(_)
            | Self::Group(_) => None,
        }
    }

    /// The type that the name denotes, if it denotes a type known before
    /// evaluation: a built-in type or a declared class. The `Self` of an
    /// anonymous class is known only while the class is created.
    pub(crate) fn as_type(&self) -> Option<Type> {
        match self {
            Self::BuiltinType(ty) => Some(ty.clone()),
            Self::Class(class) => Some(Type::Class(*class)),
            Self::AnonymousSelf(_)
            | Self::Function(_)
            | Self::ExternFunction(_)
            | Self::Binding(_)
            | Self::Param(_)
            | Self::Intrinsic(_)
            | Self::Group(_) => None,
        }
    }
}

/// The signature of a function declaration or an extern declaration: the
/// types of its parameters and its return type (decision
/// 0017-first-output-slice, §2, §3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FunctionSignature {
    /// The declared parameter types, in order; [`Type::Error`] for an
    /// erroneous one.
    params: Vec<Type>,
    /// The declared return type; [`Type::Error`] if it is erroneous.
    return_type: Type,
}

impl FunctionSignature {
    /// The signature with the parameter types `params` and the return type
    /// `return_type`.
    pub(crate) const fn new(params: Vec<Type>, return_type: Type) -> Self {
        Self {
            params,
            return_type,
        }
    }

    /// The declared parameter types, in order; [`Type::Error`] for a
    /// parameter whose type is missing, unknown or not a type.
    #[must_use]
    pub fn params(&self) -> &[Type] {
        &self.params
    }

    /// The declared return type; [`Type::Error`] if the return type is
    /// missing, unknown or not a type.
    #[must_use]
    pub const fn return_type(&self) -> &Type {
        &self.return_type
    }
}

/// Derived results memoized for the current revision, and the record of the
/// action "construct the program" in it.
///
/// Each result is computed on first use; replacing the input replaces this
/// whole value, which discards all of them, the construction record
/// included (decision 0014-transactions-and-compile-time-blocks, §6).
#[derive(Debug)]
struct Derived {
    /// The record of the action "construct the program": the program store,
    /// the outcomes of the blocks run so far and the state of the action.
    /// It is not a derived result: no query recomputes it.
    construction: Construction,
    /// The table from type handle to type (decision
    /// 0020-classes-and-type-values, §6). It belongs to the input revision:
    /// it only grows, and no event discards it.
    types: TypeTable,
    /// The token sequences that the evaluations of literals with splices
    /// created (decision 0021-reflection, §7). Like the type table, it
    /// belongs to the input revision: it only grows, and no event, commit
    /// or rollback discards it.
    created: CreatedSequences,
    /// The types that anonymous class expressions created and the creation
    /// log (decision 0022-factories-and-identity, §3, §7). Like the type
    /// table, they belong to the input revision and are not part of the
    /// journal.
    creations: Creations,
    /// The BIR function IDs of the static functions of created types
    /// (decision 0022-factories-and-identity, §6).
    created_functions: CreatedFunctions,
    /// The functions that compile-time evaluations called (decision
    /// 0033-core-library-and-prelude, §14), for the section of `dump bir
    /// --comptime`. They are kept as callables, not BIR function IDs: while
    /// the program is constructed, the IDs are arena indices, which differ
    /// from the IDs of the constructed program. Like the creation log, the
    /// set belongs to the input revision: it only grows, and no rollback
    /// removes a call that happened.
    called: RefCell<HashSet<Callable>>,
    /// The memo tables of memoized factories and the use log (decision
    /// 0022-factories-and-identity, §8). Like the creation log, they belong
    /// to the input revision and are not part of the journal.
    memos: crate::memo::Memos,
    /// The check points of the BIR of compile-time-only functions (decision
    /// 0029-parameter-dependent-paths, §8). Like the type table, they belong
    /// to the input revision: the table only grows.
    check_points: crate::dependent::CheckPoints,
    /// The classes that the per-call `E0059`s looked in, for their hints
    /// (decision 0029-parameter-dependent-paths, §6, §9). They belong to the
    /// input revision.
    looked_in: crate::dependent::LookedInClasses,
    /// The names that the markers of diagnostics and unit names stand for
    /// (see [`crate::instance`]).
    markers: Markers,
    /// The created type whose static functions' bodies are checked,
    /// evaluated or built now, if any (see [`Database::with_instance`]).
    instance: Cell<Option<TypeHandle>>,
    /// The imports of the input, resolved once per input revision.
    imports: OnceLock<Imports>,
    /// The line index of the source text of each module, by the module's
    /// index in the input, each built on first use; `None` if a text is too
    /// large to index.
    line_indexes: OnceLock<Vec<OnceLock<Option<LineIndex>>>>,
    /// The dependency tracker of the construction (decision
    /// 0027-dependency-tracking-and-invalidation; see [`crate::tracking`]).
    tracker: Rc<Tracker>,
    /// The tables of the program store per internal revision while the
    /// program is constructed (see [`Database::program_now`]).
    during_construction: Analyses,
    /// The one analysis of the construction: every derived result, each
    /// with its dependency record.
    results: Results,
    /// The namespaces and members of the program store as last built while
    /// the program is constructed, against which the next edit or walk step
    /// is compared to find the keys it changes (see
    /// [`Database::advance_internal_revision`]).
    baseline: RefCell<Option<Rc<FileScope>>>,
    /// The handles of the token-sequence literals of the construction so
    /// far: they only grow, so that a handle in a result that is reused
    /// after an edit still names its literal.
    token_table: RefCell<Option<TokenSequences>>,
    /// The tables of the constructed program.
    constructed: Analysis,
    /// The analysis of the constructed program, computed once from scratch
    /// (decision 0027-dependency-tracking-and-invalidation, §10).
    constructed_results: Results,
    /// The expansions of the operator uses (decision 0034, §8). Like the
    /// created sequences, they belong to the input revision: the
    /// constructed program holds every expansion, and its analysis reads
    /// them as they are.
    expansions: crate::expansion::Expansions,
    /// Where a test cancels the analysis (see [`CancelPoint`]).
    #[cfg(test)]
    cancel_at: Cell<Option<CancelPoint>>,
}

impl Derived {
    /// The derived results of a new input revision, all empty; every event
    /// of its construction discards every derived result if
    /// `conservative`.
    fn new(conservative: bool) -> Self {
        let tracker = Rc::new(Tracker::default());
        tracker.set_active(true);
        tracker.set_conservative(conservative);
        Self {
            construction: Construction::default(),
            types: TypeTable::default(),
            created: CreatedSequences::default(),
            creations: Creations::default(),
            created_functions: CreatedFunctions::default(),
            called: RefCell::default(),
            memos: crate::memo::Memos::default(),
            check_points: crate::dependent::CheckPoints::default(),
            looked_in: crate::dependent::LookedInClasses::default(),
            markers: Markers::default(),
            instance: Cell::new(None),
            imports: OnceLock::new(),
            line_indexes: OnceLock::new(),
            results: Results::new(&tracker),
            constructed_results: Results::new(&tracker),
            tracker,
            during_construction: Analyses::default(),
            baseline: RefCell::new(None),
            token_table: RefCell::new(None),
            constructed: Analysis::default(),
            expansions: crate::expansion::Expansions::default(),
            #[cfg(test)]
            cancel_at: Cell::new(None),
        }
    }
}

/// The tables of the program store per internal revision of one input
/// revision while the program is constructed (decision
/// 0014-transactions-and-compile-time-blocks, §5): a chain whose last
/// element holds those of the store as it stands.
///
/// Every edit of the program store, commit, rollback and end of a block
/// advances the internal revision ([`advance`](Self::advance)): the next
/// element starts empty and takes a new snapshot of the store on first use.
/// It holds no derived result, only the tables that are rebuilt from the
/// store in one pass: the namespaces, the name resolution of the bodies,
/// whose parts record the keys they read, the sites and the program table.
/// The derived results live in the one analysis of the construction
/// ([`Results`]), each with its dependency record, and an advance discards
/// none of them (decision 0027-dependency-tracking-and-invalidation, §7).
/// The elements of earlier internal revisions are never read again, but
/// they stay allocated until the input changes, because queries take
/// `&self` and may still hold references into them.
#[derive(Default, Debug)]
struct Analyses {
    /// The tables of the first internal revision.
    first: Analysis,
    /// The number of advances so far: the position of the current element
    /// in the chain.
    current: Cell<usize>,
}

impl Analyses {
    /// The tables of the current internal revision.
    fn current(&self) -> &Analysis {
        let mut analysis = &self.first;
        for _ in 0..self.current.get() {
            match analysis.next.get() {
                Some(next) => analysis = next,
                None => break,
            }
        }
        analysis
    }

    /// Advances the internal revision: the element after the current one
    /// becomes current, empty.
    fn advance(&self) {
        let current = self.current();
        current.next.get_or_init(|| Box::new(Analysis::default()));
        self.current.set(self.current.get().saturating_add(1));
    }
}

/// The tables of one AST, rebuilt per internal revision while the blocks
/// run, and the whole-file results of the constructed program (see
/// [`Database::program_now`]).
#[derive(Default, Debug)]
struct Analysis {
    /// The program store as it stands in this internal revision, taken on
    /// first use while the program is constructed; unused afterwards.
    program: OnceLock<Rc<Ast>>,
    /// The module of each node of the program of this analysis asked for so
    /// far, and of the nodes on the way up (see
    /// [`Database::module_of_node`]).
    modules: ModuleOf,
    /// The declarations and members of the modules: the keyed state of name
    /// and member lookups.
    scope: OnceLock<Rc<FileScope>>,
    /// The name resolution of the function bodies and the header type
    /// positions, with the keys that each name read.
    body_scopes: OnceLock<BodyScopes>,
    /// The declarations whose checks exist: the functions, static functions,
    /// extern declarations and classes, and the static functions of the
    /// anonymous classes.
    checked: OnceLock<HashSet<DeclId>>,
    /// The header type positions whose checks exist.
    type_positions: OnceLock<HashSet<TypeExprId>>,
    /// The diagnostics of entry-point validation, for
    /// [`Database::entry_point_diagnostics`].
    entry_point_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The evaluation units with their names as printed at the end of the
    /// analysis (see [`Database::evaluation_units`]).
    units: OnceLock<Vec<Rc<Function>>>,
    /// The diagnostics of all checks and of entry-point validation, sorted
    /// (see [`Database::check_diagnostics`]).
    check_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The diagnostics of compile-time-only operations reachable at runtime
    /// (`E0048`), which are not errors of the function containing them.
    runtime_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The handles of the token-sequence literals.
    token_sequences: OnceLock<TokenSequences>,
    /// The semantic diagnostics of the file, those of compile-time
    /// evaluation included.
    semantic_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The syntax and semantic diagnostics of the file.
    diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The functions with syntax errors of their own.
    functions_with_syntax_errors: OnceLock<HashSet<FunctionId>>,
    /// The evaluation sites of the function bodies.
    sites: OnceLock<Sites>,
    /// The program table: the BIR function IDs and signatures of the
    /// functions and extern functions.
    program_table: OnceLock<Result<ProgramTable, BirBuildError>>,
    /// The BIR program of the file, or `None` if the file has errors.
    bir: OnceLock<Option<Result<Program, BirBuildError>>>,
    /// The tables of the next internal revision, once it has advanced.
    next: OnceLock<Box<Self>>,
}

/// The derived results of one analysis, each memoized with its dependency
/// record (see [`crate::tracking`]): that of the construction, which events
/// discard result by result, or that of the constructed program, which no
/// event changes.
#[derive(Debug)]
struct Results {
    /// The types of the expressions of each root expression of a body or a
    /// type position, each inferred on first use.
    ///
    /// Types are inferred per root, not per body: the type of a path depends
    /// on the value of its left side (decision
    /// 0020-classes-and-type-values, §8), which may be a binding of an
    /// earlier statement, so a root is inferred only once the evaluations
    /// before it are done.
    types: Memo<ExprId, ExprTypes>,
    /// The diagnostics of the check of each root expression of a body or a
    /// type position (see [`Database::root_check_diagnostics`]).
    root_checks: Memo<ExprId, Rc<[Diagnostic]>>,
    /// The diagnostics of the check of each function, static function,
    /// extern declaration and class (see
    /// [`Database::own_check_diagnostics`]).
    checks: Memo<DeclId, Rc<[Diagnostic]>>,
    /// The diagnostics of the check of each type position that is not a
    /// single name.
    type_position_checks: Memo<TypeExprId, Rc<[Diagnostic]>>,
    /// The diagnostics of entry-point validation.
    entry_point: Memo<(), Rc<[Diagnostic]>>,
    /// The memoized evaluations, their diagnostics and the operations in
    /// progress.
    evaluation: EvaluationState,
    /// The analyses of the bodies of the static functions of each created
    /// type (decision 0022-factories-and-identity, §6), in the order they
    /// were first needed.
    instances: Instances,
}

impl Results {
    /// An empty analysis that records its dependencies with `tracker`.
    fn new(tracker: &Rc<Tracker>) -> Self {
        Self::with_evaluation(EvaluationState::new(tracker))
    }

    /// An empty analysis with the evaluation state `evaluation`.
    fn with_evaluation(evaluation: EvaluationState) -> Self {
        Self {
            types: Memo::default(),
            root_checks: Memo::default(),
            checks: Memo::default(),
            type_position_checks: Memo::default(),
            entry_point: Memo::default(),
            evaluation,
            instances: Instances::default(),
        }
    }

    /// An empty analysis of the bodies of the static functions of the
    /// created type `handle`, which shares the operations in progress of
    /// this one.
    fn sibling(&self, handle: TypeHandle) -> Self {
        Self::with_evaluation(self.evaluation.sibling(handle))
    }
}

/// The analyses of the bodies of the static functions of the created
/// types, one per type, as a chain that only grows, so that references into
/// it stay valid (see [`Database::with_instance`]).
#[derive(Default, Debug)]
struct Instances {
    /// The analysis of the type that was needed first.
    first: OnceLock<Box<InstanceAnalysis>>,
}

/// The analysis of the bodies of the static functions of one created type.
#[derive(Debug)]
struct InstanceAnalysis {
    /// The type.
    handle: TypeHandle,
    /// The analysis.
    analysis: Results,
    /// The analysis of the type that was needed next.
    next: OnceLock<Box<Self>>,
}

impl Instances {
    /// The analysis of the created type `handle`, added by `make` if there
    /// is none yet.
    fn get(&self, handle: TypeHandle, make: impl Fn() -> Results) -> &Results {
        let mut slot = &self.first;
        loop {
            let node = slot.get_or_init(|| {
                Box::new(InstanceAnalysis {
                    handle,
                    analysis: make(),
                    next: OnceLock::new(),
                })
            });
            if node.handle == handle {
                return &node.analysis;
            }
            slot = &node.next;
        }
    }

    /// The created types with their analyses, in the order they were first
    /// needed.
    fn all(&self) -> Vec<(TypeHandle, &Results)> {
        let mut all = Vec::new();
        let mut next = self.first.get();
        while let Some(node) = next {
            all.push((node.handle, &node.analysis));
            next = node.next.get();
        }
        all
    }
}

/// The table from [`TypeHandle`] to the type it denotes (decision
/// 0020-classes-and-type-values, §6): a handle is the index of its type.
///
/// The built-in types have the first handles, in a fixed order: `I32`,
/// `Unit`, `TokenSequence`, `Type`. Two handles denote the same type exactly
/// when they are equal. The table only grows: a declared class gets its
/// handle when its type value first needs one, and a type that an anonymous
/// class expression creates gets a new handle at its creation
/// ([`Self::allocate`]), never shared by equality.
#[derive(Debug)]
struct TypeTable {
    /// The type of each handle, indexed by the handle's number.
    types: RefCell<Vec<Type>>,
}

impl Default for TypeTable {
    fn default() -> Self {
        Self {
            types: RefCell::new(vec![Type::I32, Type::Unit, Type::TokenSequence, Type::Type]),
        }
    }
}

impl TypeTable {
    /// The handle of `ty`, added to the table if it has none yet, or `None`
    /// if `ty` is not a type that a type value can denote (a function type,
    /// the type known per call or the error type) or the table is full.
    fn handle(&self, ty: &Type) -> Option<TypeHandle> {
        if matches!(
            ty,
            Type::Function(_)
                | Type::ExternFunction(_)
                | Type::CreatedFunction(..)
                | Type::PerCall
                | Type::Error
        ) {
            return None;
        }
        let mut types = self.types.borrow_mut();
        let index = if let Some(index) = types.iter().position(|known| known == ty) {
            index
        } else {
            types.push(ty.clone());
            types.len().checked_sub(1)?
        };
        u32::try_from(index).ok().map(TypeHandle::new)
    }

    /// A new handle for a type that `make` builds from it, never shared
    /// with another type: the handle of a type that an anonymous class
    /// expression creates (decision 0022-factories-and-identity, §3), or
    /// `None` if the table is full.
    fn allocate(&self, make: &dyn Fn(TypeHandle) -> Type) -> Option<TypeHandle> {
        let mut types = self.types.borrow_mut();
        let handle = TypeHandle::new(u32::try_from(types.len()).ok()?);
        types.push(make(handle));
        Some(handle)
    }

    /// The type that `handle` denotes, or `None` if no type has the handle.
    fn get(&self, handle: TypeHandle) -> Option<Type> {
        let index = usize::try_from(handle.index()).ok()?;
        self.types.borrow().get(index).cloned()
    }

    /// Every handle of the table with its type, in handle order.
    fn entries(&self) -> Vec<(TypeHandle, Type)> {
        self.types
            .borrow()
            .iter()
            .enumerate()
            .filter_map(|(index, ty)| {
                Some((TypeHandle::new(u32::try_from(index).ok()?), ty.clone()))
            })
            .collect()
    }
}

/// The semantic database of a project or a single source file.
///
/// It owns the input, a [`Project`]: the program store with one root per
/// module, the source text and the syntax diagnostics of each module and
/// those of `project.bs`; and the [`ExecutionPolicy`] of compile-time
/// evaluations, together with its [`Revision`], and answers semantic queries
/// about it. A single source file is a project with one module whose path is
/// empty ([`Database::new`]). See the [crate documentation](crate) for the
/// design and an example.
#[derive(Debug)]
pub struct Database {
    /// The project: its modules, their texts and syntax diagnostics, and
    /// the program store.
    project: Project,
    /// The module tree of the project.
    tree: ModuleTree,
    /// The syntax diagnostics of `project.bs` and of every module, in that
    /// order.
    syntax_diagnostics: Diagnostics,
    /// The execution policy of compile-time evaluations.
    policy: ExecutionPolicy,
    /// The environment that compile-time code reads through granted
    /// capabilities, and the read log of the revision.
    environment: EnvironmentInput,
    /// The tool that analyzes the input, which chooses the note of `E0045`.
    frontend: Frontend,
    /// The revision of the input.
    revision: Revision,
    /// Whether every event of the construction discards every derived
    /// result (see [`set_conservative_invalidation`](Self::set_conservative_invalidation)).
    conservative: bool,
    /// Results derived from the input in the current revision.
    derived: Derived,
    /// The test-only hook inside evaluations (see
    /// [`set_evaluation_hook`](Self::set_evaluation_hook)).
    #[cfg(any(test, feature = "test-hooks"))]
    evaluation_hook: EvaluationHook,
}

/// A test-only callback that the host calls inside compile-time
/// evaluations (see [`Database::set_evaluation_hook`]).
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
struct EvaluationHook(Option<Box<dyn Fn()>>);

#[cfg(any(test, feature = "test-hooks"))]
impl std::fmt::Debug for EvaluationHook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("EvaluationHook")
            .field(&self.0.as_ref().map(|_| "Fn()"))
            .finish()
    }
}

/// The tool that runs the analysis, an input of the [`Database`] that
/// chooses how a denied capability is explained (decision
/// 0028-ide-semantic-services, §7).
///
/// The driver's setting is the default; the language server sets
/// [`Frontend::LanguageServer`] (owner review R8 on #395). Only the note and
/// the help of `E0045` depend on it: the language server grants no
/// capabilities, so it names no API through which they could be granted.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[non_exhaustive]
pub enum Frontend {
    /// The driver API and the command line: `E0045` notes that capabilities
    /// are granted through the execution policy of the driver API and helps
    /// with the capability to grant.
    #[default]
    Driver,
    /// The language server: `E0045` notes that the language server grants
    /// no capabilities, without help.
    LanguageServer,
}

impl Database {
    /// Creates a database whose input is the single source file with the
    /// source text `text`, the AST `ast` lowered from it and the
    /// diagnostics `syntax_diagnostics` of parsing it: the lexical,
    /// structural and expression diagnostics, as returned by
    /// `backseat_syntax::Parse::diagnostics` ([`Project::single_file`]).
    ///
    /// The spans of the AST's provenance must refer to `text`; diagnostic
    /// messages quote the text they cover. The syntax diagnostics must be
    /// those of the parse that `ast` was lowered from: the database reports
    /// them in [`diagnostics`](Self::diagnostics) and relies on them for the
    /// error-recovery artifacts of the AST (error nodes, functions without
    /// a name), which semantic analysis does not report again.
    ///
    /// Compile-time evaluations use the default
    /// [`ExecutionPolicy`]; [`set_execution_policy`](Self::set_execution_policy)
    /// replaces it.
    #[must_use]
    pub fn new(text: impl Into<String>, ast: Ast, syntax_diagnostics: Diagnostics) -> Self {
        Self::from_project(Project::single_file(text, ast, syntax_diagnostics))
    }

    /// Creates a database whose input is the project `project` (decision
    /// 0025-modules-imports-and-the-scheduler, §11), with the default
    /// [`ExecutionPolicy`].
    #[must_use]
    pub fn from_project(mut project: Project) -> Self {
        project.mount_core();
        let tree = ModuleTree::of(&project);
        let syntax_diagnostics = syntax_diagnostics_of(&project);
        Self {
            project,
            tree,
            syntax_diagnostics,
            policy: ExecutionPolicy::default(),
            environment: EnvironmentInput::default(),
            frontend: Frontend::default(),
            revision: Revision::INITIAL,
            conservative: false,
            derived: Derived::new(false),
            #[cfg(any(test, feature = "test-hooks"))]
            evaluation_hook: EvaluationHook::default(),
        }
    }

    /// Replaces the input with the single source file with the source text
    /// `text`, the AST `ast` lowered from it and the diagnostics
    /// `syntax_diagnostics` of parsing it (see [`new`](Self::new)).
    ///
    /// The revision is incremented and all derived results are discarded
    /// (conservative invalidation), so subsequent queries answer for the
    /// new input.
    pub fn set_input(
        &mut self,
        text: impl Into<String>,
        ast: Ast,
        syntax_diagnostics: Diagnostics,
    ) {
        self.set_project(Project::single_file(text, ast, syntax_diagnostics));
    }

    /// Replaces the input with the project `project`, as a whole (decision
    /// 0025-modules-imports-and-the-scheduler, §11).
    ///
    /// The revision is incremented and all derived results are discarded,
    /// as with [`set_input`](Self::set_input).
    pub fn set_project(&mut self, mut project: Project) {
        project.mount_core();
        self.tree = ModuleTree::of(&project);
        self.syntax_diagnostics = syntax_diagnostics_of(&project);
        self.project = project;
        self.new_revision();
    }

    /// Replaces the execution policy of compile-time evaluations (decision
    /// record 0011-execution-policy, §2).
    ///
    /// The policy is an input of the database: the revision is incremented
    /// and all derived results are discarded, like with
    /// [`set_input`](Self::set_input), because the results of evaluations
    /// and their diagnostics depend on the budgets. Every evaluation, a
    /// nested one included, starts with the full budgets of the policy.
    pub fn set_execution_policy(&mut self, policy: ExecutionPolicy) {
        self.policy = policy;
        self.new_revision();
    }

    /// Replaces the provider of the environment variables that compile-time
    /// code reads through granted capabilities (decision
    /// 0015-capability-gate, §3).
    ///
    /// The provider is an input of the database: the revision is
    /// incremented and all derived results and the read log are discarded,
    /// like with [`set_input`](Self::set_input). A new database has an empty
    /// environment, in which every variable is unset; sema never reads the
    /// process environment itself.
    pub fn set_environment(&mut self, environment: Rc<dyn Environment>) {
        self.environment = EnvironmentInput::new(environment);
        self.new_revision();
    }

    /// Replaces the tool that runs the analysis (decision
    /// 0028-ide-semantic-services, §7), which chooses the note and the help of
    /// `E0045`; a new database has [`Frontend::Driver`].
    ///
    /// The frontend is an input of the database: the revision is incremented
    /// and all derived results are discarded, like with
    /// [`set_input`](Self::set_input), because the diagnostics depend on it.
    pub fn set_frontend(&mut self, frontend: Frontend) {
        self.frontend = frontend;
        self.new_revision();
    }

    /// The input: the tool that runs the analysis.
    #[must_use]
    pub const fn frontend(&self) -> Frontend {
        self.frontend
    }

    /// Starts a new revision of the input: increments the revision and
    /// discards all derived results and the read log.
    fn new_revision(&mut self) {
        self.revision = self.revision.next();
        self.derived = Derived::new(self.conservative);
        self.environment.clear_log();
    }

    /// Restores conservative invalidation if `conservative`: every event of
    /// the construction (an edit, a commit, a rollback, the end of a block,
    /// a fixed field, a completed class, a Finalized module) discards every
    /// derived result of the construction, instead of the results that read
    /// a key it changed (decision 0027-dependency-tracking-and-invalidation,
    /// §13).
    ///
    /// Dependency tracking is not observable: both modes give the same
    /// diagnostics, dumps and results, which a differential test over every
    /// fixture and example checks. The option is that test's safety net and
    /// not part of the interface: neither the command-line interface nor
    /// the language server sets it. Like an input change, it starts a new
    /// revision.
    #[doc(hidden)]
    pub fn set_conservative_invalidation(&mut self, conservative: bool) {
        self.conservative = conservative;
        self.new_revision();
    }

    /// The environment of the input with the read log of the revision.
    pub(crate) const fn environment(&self) -> &EnvironmentInput {
        &self.environment
    }

    /// The input: the execution policy of compile-time evaluations.
    #[must_use]
    pub const fn execution_policy(&self) -> &ExecutionPolicy {
        &self.policy
    }

    /// The revision of the current input.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// The input: the project, with its modules and the program store.
    #[must_use]
    pub const fn project(&self) -> &Project {
        &self.project
    }

    /// The input: the program store with one root per module.
    #[must_use]
    pub const fn ast(&self) -> &Ast {
        self.project.ast()
    }

    /// The input: the lexical and syntax diagnostics of `project.bs` and of
    /// every module, in module-path order, each module's as given.
    #[must_use]
    pub const fn syntax_diagnostics(&self) -> &Diagnostics {
        &self.syntax_diagnostics
    }

    /// The input: the source text of the first module in module-path order,
    /// the file of a single source file; empty for a project without
    /// modules.
    #[must_use]
    pub fn source_text(&self) -> &str {
        self.project
            .modules()
            .first()
            .map_or("", ProjectModule::text)
    }

    /// The module tree of the input.
    pub(crate) const fn tree(&self) -> &ModuleTree {
        &self.tree
    }

    /// The program constructed from the input (decision
    /// 0014-transactions-and-compile-time-blocks, §3, §6): the store that
    /// starts as a copy of the [input](Self::ast) and that every compile-time
    /// block of the input edits in its own transaction, in source order.
    ///
    /// The query runs the action "construct the program" if it has not run
    /// to its end in this revision (see the
    /// [crate documentation](crate#compile-time-blocks)). The IDs of the
    /// input's nodes are valid in the program, which adds the functions
    /// that the committed blocks injected (see the
    /// [crate documentation](crate#injection)).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if a block's run is canceled (see the
    /// [crate documentation](crate#cancellation)).
    pub fn program(&self) -> Result<&Ast, Canceled> {
        self.construct()?;
        self.derived.construction.program().ok_or(Canceled)
    }

    /// The outcome of every compile-time block of the input, in source
    /// order (decision 0014-transactions-and-compile-time-blocks, §3, §6):
    /// whether the block was committed, rolled back or not performed, the
    /// diagnostics it reports, and its evaluation unit.
    ///
    /// The outcomes are the record of an action, not a derived result: each
    /// block runs at most once per revision, and no query runs it again.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if a block's run is canceled (see the
    /// [crate documentation](crate#cancellation)).
    pub fn block_outcomes(&self) -> Result<&[BlockOutcome], Canceled> {
        self.construct()?;
        self.derived.construction.outcomes().ok_or(Canceled)
    }

    /// The functions that the program declares, in source order, without
    /// the extern functions, which [`lookup`](Self::lookup) finds.
    ///
    /// Only the first declaration of each name is included: later
    /// declarations with the same name are duplicates (reported by
    /// [`diagnostics`](Self::diagnostics)) and are not found by name. A
    /// function without a name declares nothing.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn declared_functions(&self) -> Result<&[FunctionId], Canceled> {
        self.construct()?;
        Ok(self.declared_functions_now())
    }

    /// Looks up `name` in the namespace of the entry module (see
    /// [`lookup_in`](Self::lookup_in)): the module of a single source file,
    /// or the module `main` of a project, else its first module.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn lookup(&self, name: &str) -> Result<Option<Definition>, Canceled> {
        self.construct()?;
        Ok(self.lookup_now(name))
    }

    /// Looks up `name` in the namespace of the module `module` (decision
    /// 0025-modules-imports-and-the-scheduler, §7): first among its imports
    /// and its declared functions, extern functions and classes, then in
    /// the prelude (decision 0005-milestone-1-grammar,
    /// §5; decision 0017-first-output-slice, §6; decision
    /// 0033-core-library-and-prelude, §9).
    ///
    /// The inner result is `None` if the name is not declared, and also if
    /// an import of the module adds the name but does not resolve (an
    /// import with an error, or any import of a single file): such a name
    /// has the error type, and the prelude is not consulted for it.
    /// The parameters and the compile-time-only bindings of a body are not
    /// part of the namespace; a name in a body is resolved with
    /// [`resolve_name`](Self::resolve_name), which considers them first.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn lookup_in(&self, module: ModuleId, name: &str) -> Result<Option<Definition>, Canceled> {
        self.construct()?;
        Ok(self.lookup_in_now(module, name))
    }

    /// The modules that export a written declaration named `name`, in
    /// module-path order (decision 0028-ide-semantic-services, §11): the
    /// modules that the import help of `E0005` and `E0006` names and that
    /// their suggestions import from (decision
    /// 0025-modules-imports-and-the-scheduler, §7; decision 0028, §10).
    /// None in a single file, which has no imports.
    ///
    /// The answer comes from the input, whose written exported declarations
    /// are all that an import can name, so nothing is constructed.
    ///
    /// # Errors
    ///
    /// Never returns [`Canceled`]; the result has the form of the other
    /// queries for the IDE.
    pub fn exporting_modules(&self, name: &str) -> Result<Vec<ModulePath>, Canceled> {
        Ok(crate::imports::exporters(self, name, None))
    }

    /// Resolves a name expression ([`Expr::Name`](backseat_ast::Expr::Name))
    /// of a function body or a compile-time block to the value it denotes.
    ///
    /// The name is looked up first among the compile-time-only bindings in
    /// scope at the expression, the most recent first, then among the
    /// parameters of the function whose body contains it
    /// ([`Definition::Param`]), then in the program's namespace
    /// ([`lookup`](Self::lookup)); see the
    /// [crate documentation](crate#name-resolution). A name that denotes a
    /// binding resolves to [`Definition::Binding`], also in a runtime
    /// context, where using it is an error (reported by
    /// [`diagnostics`](Self::diagnostics)) and type checking gives it the
    /// error type; likewise, a name that denotes a parameter resolves to
    /// [`Definition::Param`], also in a compile-time context.
    ///
    /// A name that denotes a type resolves to [`Definition::BuiltinType`]: used
    /// as an expression, it is a value of type [`Type::Type`] (decision
    /// 0020-classes-and-type-values, §6). The names in the header type
    /// positions that are not single names are resolved too, with nothing
    /// but the program's namespace in scope.
    ///
    /// The inner result is `None` if the name is not declared (reported by
    /// [`diagnostics`](Self::diagnostics)), and also if `expr` is not a name
    /// expression of a body, a block or a header type position. Type
    /// checking gives a name without a value the error type, so it causes no
    /// follow-up diagnostics.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn resolve_name(&self, expr: ExprId) -> Result<Option<Definition>, Canceled> {
        self.construct()?;
        Ok(self.resolve_name_now(expr))
    }

    /// The type that a type expression denotes.
    ///
    /// A name is resolved; a type position that contains a call is an
    /// evaluation site ([`EvaluationSite::Type`]), which this query
    /// evaluates if it is not evaluated yet, and denotes the type of the
    /// handle that its evaluation returns (decision
    /// 0020-classes-and-type-values, §7).
    ///
    /// The inner result is [`Type::Error`] if the type expression is an
    /// error node, if its name is not declared or names a function (both
    /// reported by [`diagnostics`](Self::diagnostics)), if it is a site
    /// whose evaluation failed or was not performed, if it is a path that is
    /// not called, which is not supported yet, or if it does not exist in
    /// the program.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) or
    /// evaluating the site is canceled.
    pub fn resolve_type(&self, type_expr: TypeExprId) -> Result<Type, Canceled> {
        self.construct()?;
        evaluation::ensure_type_position(self, type_expr)?;
        Ok(self.resolve_type_now(type_expr))
    }

    /// The signature of a function declaration, its parameter types and its
    /// return type; the inner result is `None` if the function does not
    /// exist in the program.
    ///
    /// Functions without a name and duplicate declarations have a signature
    /// as well, so that their bodies can be checked. The header sites of
    /// the function are evaluated first, if they are not evaluated yet (see
    /// [`resolve_type`](Self::resolve_type)).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) or
    /// evaluating a header site is canceled.
    pub fn function_signature(
        &self,
        function: FunctionId,
    ) -> Result<Option<FunctionSignature>, Canceled> {
        self.construct()?;
        evaluation::ensure_callable(self, Callable::Function(function))?;
        Ok(self.function_signature_now(function))
    }

    /// The function of the program with the BIR function ID `id` (decision
    /// record 0010-interpreter-and-host-interface, §4): `fnN` is the `N`-th
    /// function of the program, counting functions without a name,
    /// duplicates and extern functions (see
    /// [`function_bir`](Self::function_bir)). The inner result is `None` for
    /// an extern function ([`extern_function_of`](Self::extern_function_of)).
    ///
    /// The interpreter knows functions only by their BIR function ID, so
    /// this query names the functions of the frames of an
    /// [`EvaluationError`](crate::EvaluationError). It never evaluates.
    ///
    /// The inner result is `None` if the program has no function with this
    /// ID.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn function_of(&self, id: FuncId) -> Result<Option<FunctionId>, Canceled> {
        self.construct()?;
        Ok(self.function_of_now(id))
    }

    /// The hook table of the module `module` (decision
    /// 0026-initialization-hooks-and-edit-ownership, §5): its registrations
    /// in order, those of its initialization first, in source order, then
    /// those of its module-level blocks in the order the blocks committed
    /// and, within a block, in statement order. Every initialization is
    /// checked before any module is constructed; a second `init` of a
    /// module, a statement with an error and a block that failed or was
    /// canceled register nothing.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn hook_table(&self, module: ModuleId) -> Result<Vec<Registration>, Canceled> {
        self.construct()?;
        Ok(self.construction().table(module))
    }

    /// The outcomes of the hook runs of the construction (decision
    /// 0026-initialization-hooks-and-edit-ownership, §6), in the order they
    /// ran: one per event and handler attribute of the class (decision
    /// 0036-attributes, §10), then one per event and registration of the
    /// hook table at the event, committed, rolled back or not performed. A
    /// canceled run has none.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn hook_outcomes(&self) -> Result<Vec<crate::HookOutcome>, Canceled> {
        self.construct()?;
        Ok(self.construction().hook_record.outcomes())
    }

    /// The name of the function `function` of the program as diagnostics,
    /// dumps and symbols print it: its name, qualified with its class's name
    /// for a static function (`Point::seen`; decision
    /// 0020-classes-and-type-values, §4, §13), and in a project with its
    /// module's path (`shapes::Point::seen`; decision
    /// 0025-modules-imports-and-the-scheduler, §10). The inner result is `None` if
    /// the function does not exist or it or its class has no name. It never
    /// evaluates.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn function_name(&self, function: FunctionId) -> Result<Option<String>, Canceled> {
        self.construct()?;
        Ok(self
            .function_name_now(function)
            .map(|name| crate::instance::render(self, &name)))
    }

    /// The declaration of the program with the BIR function ID `id`, a
    /// function or an extern function (decision 0017-first-output-slice,
    /// §7), as [`function_of`](Self::function_of) and
    /// [`extern_function_of`](Self::extern_function_of) find it. Its name in
    /// the [program](Self::program) is [`Ast::decl_name`]. It never
    /// evaluates.
    ///
    /// The inner result is `None` if the program has no function or extern
    /// function with this ID.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn declaration_of(&self, id: FuncId) -> Result<Option<DeclId>, Canceled> {
        self.construct()?;
        Ok(self.declaration_of_now(id))
    }

    /// The extern function of the program with the BIR function ID `id`
    /// (decision 0017-first-output-slice, §7): extern functions are
    /// numbered together with the other functions, in declaration order
    /// (see [`function_bir`](Self::function_bir)). It never evaluates.
    ///
    /// The inner result is `None` if the program has no extern function
    /// with this ID, also if `id` is a function with a body
    /// ([`function_of`](Self::function_of)).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn extern_function_of(&self, id: FuncId) -> Result<Option<ExternFunctionId>, Canceled> {
        self.construct()?;
        Ok(match self.declaration_of_now(id) {
            Some(DeclId::ExternFunction(function)) => Some(function),
            Some(DeclId::Function(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_)) | None => None,
        })
    }

    /// The type of an expression in a function body, a compile-time block
    /// or a header type position.
    ///
    /// The inner result is [`Type::Error`] for an expression whose type
    /// cannot be determined because of a reported error (see the
    /// [crate documentation](crate#type-checking)), and `None` if `expr` is
    /// not part of a body, a block or a header type position of the
    /// program. Every expression of a body has a type, including the
    /// initializers of its statements and the operands of its compile-time
    /// expressions. The header sites of the functions that the expression's
    /// body or type position calls are evaluated first, if they are not
    /// evaluated yet.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) or
    /// evaluating a header site is canceled.
    pub fn type_of(&self, expr: ExprId) -> Result<Option<Type>, Canceled> {
        self.construct()?;
        evaluation::ensure_expr_at_root(self, expr)?;
        Ok(self.type_of_now(expr))
    }

    /// The type that the type value `handle` denotes (decision
    /// 0020-classes-and-type-values, §6), or `None` if no type has the
    /// handle.
    ///
    /// A [`Value::Type`] that an evaluation returns resolves here. Two
    /// handles denote the same type exactly when they are equal. The table
    /// belongs to the revision of the input: within it, a handle never
    /// changes its type. This query never evaluates or constructs anything.
    #[must_use]
    pub fn type_for_handle(&self, handle: TypeHandle) -> Option<Type> {
        self.derived.types.get(handle)
    }

    /// The name of the type that the type value `handle` denotes, as
    /// dumps print it (`I32`; decision 0020-classes-and-type-values, §11), a
    /// class of a project with its module's path (`shapes::Point`; decision
    /// 0025-modules-imports-and-the-scheduler, §10), or `None` if no type has the
    /// handle. This query never evaluates or constructs anything.
    #[must_use]
    pub fn type_name(&self, handle: TypeHandle) -> Option<String> {
        let name = type_name(self, &self.type_for_handle(handle)?)?;
        Some(crate::instance::render(self, &name))
    }

    /// The token-sequence literal that `handle` refers to (decision
    /// 0016-token-sequences-and-inject, §2), or `None` if no literal of the
    /// input has the handle.
    ///
    /// Semantic analysis assigns one handle per literal of a function body
    /// and builds each literal as the BIR constant of its handle
    /// (`const tokens0`). The interpreter only passes handles around, so a
    /// [`Value::TokenSequence`] that an evaluation returns resolves here to
    /// the literal it came from. Handles are numbered in source order (the
    /// functions in declaration order) and stay the same within a
    /// revision. This query never evaluates compile-time expressions, but
    /// it constructs the [program](Self::program) first; the inner result is
    /// `None` if no literal of the program has the handle.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the program is canceled.
    pub fn token_sequence(&self, handle: TokenSequenceHandle) -> Result<Option<ExprId>, Canceled> {
        self.construct()?;
        Ok(self.token_sequences().literal(handle))
    }

    /// The tokens of the token sequence `handle`, trivia included, each with
    /// its kind, text and origin (decision 0021-reflection, §7, §8), or
    /// `None` if no sequence has the handle.
    ///
    /// The handle may be that of a literal without splices
    /// ([`token_sequence`](Self::token_sequence)), whose tokens are written
    /// in it, or that of a sequence that an evaluation of a literal with
    /// splices created: the literal's tokens with the tokens of the values
    /// in place of its splices. Each evaluation of such a literal creates a
    /// new sequence with a handle of its own, which stays valid for the
    /// revision of the input. Like [`token_sequence`](Self::token_sequence),
    /// this query constructs the [program](Self::program) first.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the program is canceled.
    pub fn token_sequence_tokens(
        &self,
        handle: TokenSequenceHandle,
    ) -> Result<Option<Vec<SequenceToken>>, Canceled> {
        self.construct()?;
        Ok(self
            .sequence(handle)
            .map(|sequence| sequence.tokens.to_vec()))
    }

    /// The function that is the entry point of the program: `function main`
    /// of the file of a single source file, or of `src/main.bs` in a
    /// project (decision 0025-modules-imports-and-the-scheduler, §5), or
    /// `None` if there is none (`E0001`). The entry function's own
    /// diagnostics are [`entry_point_diagnostics`](Self::entry_point_diagnostics).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn entry_function(&self) -> Result<Option<FunctionId>, Canceled> {
        self.construct()?;
        Ok(self.entry_function_now())
    }

    /// The diagnostics of entry-point validation (decision
    /// 0006-entry-point-and-linking, §2): a missing `main` function or a
    /// `main` function with the wrong signature.
    ///
    /// Every Milestone 1 program is an executable, so
    /// [`diagnostics`](Self::diagnostics) includes these diagnostics.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is
    /// canceled.
    pub fn entry_point_diagnostics(&self) -> Result<&[Diagnostic], Canceled> {
        self.construct()?;
        if let Some(Definition::Function(main)) = self.entry_definition_now() {
            evaluation::ensure_callable(self, Callable::Function(main))?;
        }
        let diagnostics = self.entry_point_diagnostics_now();
        Ok(self
            .analysis()
            .entry_point_diagnostics
            .get_or_init(|| diagnostics.to_vec()))
    }

    /// The semantic diagnostics of the file, in a deterministic order.
    ///
    /// The diagnostics of name resolution, type checking,
    /// [entry-point validation](Self::entry_point_diagnostics), the
    /// compile-time-only operations reachable at runtime (`E0048`) and
    /// compile-time evaluation are sorted by the start of their primary
    /// label, which for a lowered file is source order. The sort is stable:
    /// diagnostics whose primary labels start at the same position keep the
    /// order in which they are found (per function its name, return type and
    /// body, then the entry point, then the runtime uses, then the
    /// evaluations), and diagnostics without a primary label come last. See the
    /// [crate documentation](crate#diagnostics) for the reported problems.
    ///
    /// To report the failed evaluations, this query evaluates every
    /// evaluation site of the file: it requests the
    /// [checked BIR](Self::function_bir) of every function in declaration
    /// order (decision record 0010-interpreter-and-host-interface, §6).
    ///
    /// Tools report all diagnostics of a file with
    /// [`diagnostics`](Self::diagnostics), which includes these.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)); nothing that depends on
    /// it is memoized.
    pub fn semantic_diagnostics(&self) -> Result<&[Diagnostic], Canceled> {
        if let Some(diagnostics) = self.analysis().semantic_diagnostics.get() {
            return Ok(diagnostics);
        }
        let outcomes = self.block_outcomes()?;
        evaluation::ensure_all(self)?;
        let mut diagnostics = self.check_diagnostics().to_vec();
        diagnostics.extend_from_slice(self.runtime_diagnostics());
        // The initializations were checked before construction (decision
        // 0026-initialization-hooks-and-edit-ownership, §5).
        diagnostics.extend_from_slice(self.construction().hooks().diagnostics());
        // The handlers' signatures are checked after construction (decision
        // 0026-initialization-hooks-and-edit-ownership, §4).
        diagnostics.extend(crate::hooks::signature_diagnostics(self));
        // The transformer references are checked once per operator
        // declaration after construction (decision 0034, §2).
        diagnostics.extend(crate::expansion::reference_diagnostics(self));
        for id in program_functions(self.program_now()) {
            self.function_bir(id)?;
        }
        // The static functions of created types that the program calls at
        // runtime are lowered with it (decision 0022-factories-and-identity,
        // §6).
        for (function, handle) in runtime::created_reachable(self) {
            evaluation::created_bir(self, function, handle)?;
        }
        diagnostics.extend(self.results().evaluation.diagnostics());
        // The failures of memo entries are reported once, whichever
        // analysis missed (decision 0022-factories-and-identity, §8).
        diagnostics.extend(
            self.memos()
                .diagnostics(self)
                .into_iter()
                .map(|diagnostic| kept::render_per_call(self, diagnostic)),
        );
        diagnostics.extend(self.instance_diagnostics());
        // The cycles across modules, once each (decision
        // 0025-modules-imports-and-the-scheduler, §14).
        diagnostics.extend(self.construction().scheduler().diagnostics());
        kept::report(self, outcomes, &mut diagnostics);
        let diagnostics = crate::hooks::with_late_registrations(self, diagnostics);
        let diagnostics = inject::with_injection_labels(self, diagnostics);
        // Diagnostics in expanded code get the expansion labels (decision
        // 0034, §11).
        let diagnostics = crate::expansion::label_expanded(self, diagnostics);
        // The names of created types and units are printed as they stand at
        // the end of the analysis (see `crate::instance`).
        // A diagnostic of `core`'s sources is an internal compiler error
        // (decision 0033-core-library-and-prelude, §2).
        let core_file = self.project.core_file();
        let mut diagnostics: Vec<Diagnostic> = diagnostics
            .into_iter()
            .map(|diagnostic| crate::instance::render_diagnostic(self, diagnostic))
            .map(|diagnostic| {
                let in_core = diagnostic
                    .primary_label()
                    .is_some_and(|label| Some(label.span().file()) == core_file);
                if in_core {
                    crate::library::as_internal_error(diagnostic)
                } else {
                    diagnostic
                }
            })
            .collect();
        self.sort_diagnostics(&mut diagnostics);
        Ok(self
            .analysis()
            .semantic_diagnostics
            .get_or_init(|| diagnostics))
    }

    /// All diagnostics of the file: the [syntax diagnostics](Self::syntax_diagnostics)
    /// of the input and the [semantic diagnostics](Self::semantic_diagnostics),
    /// merged into one list.
    ///
    /// The list is sorted by the start of the primary label, which for a
    /// lowered file is source order. The sort is stable, with the syntax
    /// diagnostics before the semantic ones: at the same position, syntax
    /// diagnostics come first (in their given order), then semantic
    /// diagnostics (in the order of
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)); diagnostics
    /// without a primary label come last.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)).
    pub fn diagnostics(&self) -> Result<&[Diagnostic], Canceled> {
        if let Some(diagnostics) = self.analysis().diagnostics.get() {
            return Ok(diagnostics);
        }
        self.construct()?;
        let mut diagnostics = self.syntax_diagnostics.as_slice().to_vec();
        diagnostics.extend_from_slice(self.semantic_diagnostics()?);
        self.sort_diagnostics(&mut diagnostics);
        Ok(self.analysis().diagnostics.get_or_init(|| diagnostics))
    }

    /// Whether the file has errors: a [diagnostic](Self::diagnostics) of
    /// severity [`Severity::Error`], syntax or semantic, a failed
    /// compile-time evaluation included.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)).
    pub fn has_errors(&self) -> Result<bool, Canceled> {
        Ok(self
            .diagnostics()?
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error))
    }

    /// The checked BIR of one function, or why there is none (decision
    /// record 0010-interpreter-and-host-interface, §6).
    ///
    /// Building the BIR first evaluates every evaluation site of the
    /// function's body in source order ([`comptime_value`](Self::comptime_value)).
    /// The result is [`CheckedFunctionBir::HasErrors`] if the function has
    /// errors of its own, calls a function whose signature has errors, or
    /// has an evaluation in its body that failed or was not performed.
    /// Errors in the bodies of called functions don't count, and neither do
    /// errors elsewhere in the file. A syntax diagnostic of severity
    /// [`Severity::Error`] is the function's own if the range of its primary
    /// label lies within the function's span (both ends inclusive, so a
    /// label at the end of the function belongs to it); a semantic one if
    /// the function's check produced it, an entry-point diagnostic about
    /// `main` included, but not the diagnostic for a missing `main` function
    /// (`E0001`), which belongs to no function. See the
    /// [crate documentation](crate#bir-construction).
    ///
    /// Otherwise the result is [`CheckedFunctionBir::Built`] with the
    /// function's BIR, which has passed
    /// [`Function::validate_with`](backseat_ir::Function::validate_with)
    /// against the signatures of the program table, those of the file's
    /// functions and extern functions, or
    /// [`CheckedFunctionBir::InternalError`] if BIR construction or an
    /// evaluation finds a violated invariant
    /// ([`BirBuildError::Evaluation`] for an evaluation). The function is
    /// `fnN` if it is the `N`-th function of the file, including functions
    /// without a name, duplicates and extern functions, which have no BIR of
    /// their own. Each transfer in the body is the
    /// constant of its value, and a `comptime let` leaves nothing.
    ///
    /// The result is memoized per revision: within a revision, every call
    /// returns the same shared function. A function that does not exist in
    /// the input is an [internal error](BirBuildError::MissingNode).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)); neither the function's
    /// BIR nor anything that depends on the canceled evaluation is
    /// memoized.
    pub fn function_bir(&self, function: FunctionId) -> Result<CheckedFunctionBir, Canceled> {
        self.construct()?;
        evaluation::function_bir(self, function)
    }

    /// The result of an evaluation site (decision record
    /// 0010-interpreter-and-host-interface, §5): the value of a transfer or
    /// of the initializer of a `comptime let`, computed at compile time by
    /// the interpreter, or why there is none ([`EvaluationFailure`]).
    ///
    /// Returns `None` if `site` is not an evaluation of the input: a
    /// `comptime` expression in a compile-time context (nested, reported by
    /// the parser), or an ID that is not a `comptime` expression or a
    /// `comptime let` statement of a body.
    ///
    /// The result is memoized per site and revision, and a site is evaluated
    /// at most once per revision, whichever query asks first. Evaluating a
    /// site first evaluates the earlier sites of the same body. See the
    /// [crate documentation](crate#compile-time-evaluation).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if the site is not memoized and its evaluation,
    /// an evaluation it depends on or one nested in it is canceled (see the
    /// [crate documentation](crate#cancellation)); the site's result is not
    /// memoized then.
    pub fn comptime_value(
        &self,
        site: EvaluationSite,
    ) -> Result<Option<Result<Value, EvaluationFailure>>, Canceled> {
        self.construct()?;
        // A site in the body of a static function of an anonymous class is
        // evaluated per created type (decision 0022-factories-and-identity,
        // §6).
        let per_type = self
            .site_function(site)
            .is_some_and(|function| anonymous_class_of(self.program_now(), function).is_some());
        if !self.sites().contains(site) || !self.is_unit_site(site) || per_type {
            return Ok(None);
        }
        evaluation::evaluate_site(self, site).map(Some)
    }

    /// The compile-time evaluation units of the file (decision record
    /// 0010-interpreter-and-host-interface, §5), for debugging and tests
    /// (`backseat dump bir --comptime`): every unit as it was built during
    /// analysis, in source order (the modules in module-path order, the
    /// declarations of each in declaration order, the sites of each body in
    /// source order), whatever order the blocks ran in. Each unit's own name
    /// ([`Function::name`]) is `comptime@L:C` (decision 0015 §8.3), qualified
    /// by the module path in a project (`a::comptime@5:1`, decision
    /// 0025-modules-imports-and-the-scheduler, §10). The units of blocks,
    /// field types, hooks and attributes, built during the construction,
    /// refer to functions by their arena indices (decision
    /// 0014-transactions-and-compile-time-blocks, §5); they are returned with the IDs of the constructed
    /// program instead, under which
    /// [`functions_called_at_compile_time`](Self::functions_called_at_compile_time)
    /// lists the functions.
    ///
    /// To build the units, this query evaluates every evaluation site of
    /// the file, as [`semantic_diagnostics`](Self::semantic_diagnostics)
    /// does. A unit is memoized with the result of its site, so it is the
    /// unit of the evaluation whose result [`comptime_value`](Self::comptime_value)
    /// returns; an [abandoned](crate#cancellation) evaluation leaves no unit.
    /// A site has no unit if its unit was never built: the evaluation was
    /// not performed because of errors at the site, in its function's
    /// syntax or in the signatures it uses, or because it uses a binding
    /// without a value ([`EvaluationFailure::NotPerformed`]); building the
    /// unit found an internal error; or the site is on a cycle that is
    /// longer than the nesting limit (`E0044`). A file without errors has a
    /// unit for each site. A built unit is included whatever the result of
    /// its evaluation. The units are memoized per revision, and shared with
    /// the analysis unless their names changed: a unit's name is printed as
    /// it stands at the end of the analysis, with `#n` for units of copies
    /// of injected code whose names collide, and the units of the bodies of
    /// the static functions of created types follow, by type, named
    /// `class@L:C::comptime@L:C` (decision 0022-factories-and-identity, §9,
    /// §10).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)), like
    /// [`semantic_diagnostics`](Self::semantic_diagnostics).
    pub fn evaluation_units(&self) -> Result<Vec<Rc<Function>>, Canceled> {
        if let Some(units) = self.analysis().units.get() {
            return Ok(units.clone());
        }
        self.semantic_diagnostics()?;
        let outcomes = self.block_outcomes()?;
        let state = self.evaluation_state();
        // The units built during the construction are shown with the IDs of
        // the constructed program (#530).
        let ids = self.construction_ids();
        let mut units = Vec::new();
        let function_units = |function: FunctionId| {
            self.sites()
                .header(Callable::Function(function))
                .iter()
                .chain(self.unit_sites(function))
                .filter_map(|&site| state.unit(site))
                .collect::<Vec<_>>()
        };
        for decl in self.program_now().all_decls() {
            match decl {
                DeclId::Function(function) => units.extend(function_units(function)),
                DeclId::ExternFunction(function) => units.extend(
                    self.sites()
                        .header(Callable::Extern(function))
                        .iter()
                        .filter_map(|&site| state.unit(site)),
                ),
                DeclId::ComptimeBlock(block) => units.extend(
                    outcomes
                        .iter()
                        .filter(|outcome| outcome.block() == block)
                        .filter_map(|outcome| outcome.unit().cloned())
                        .map(|unit| ids.apply(unit)),
                ),
                // The field sites and the static functions in member order.
                DeclId::Class(class) => {
                    let members = self
                        .program_now()
                        .class(class)
                        .filter(|class| !class.is_anonymous())
                        .map_or(&[][..], backseat_ast::Class::members);
                    for &member in members {
                        match member {
                            MemberId::Field(field) => units.extend(
                                self.construction()
                                    .field_record(field)
                                    .and_then(|record| record.unit)
                                    .map(|unit| ids.apply(unit)),
                            ),
                            MemberId::Function(function) => {
                                units.extend(function_units(function));
                            }
                            MemberId::ComptimeBlock(block) => units.extend(
                                outcomes
                                    .iter()
                                    .filter(|outcome| outcome.block() == block)
                                    .filter_map(|outcome| outcome.unit().cloned())
                                    .map(|unit| ids.apply(unit)),
                            ),
                        }
                    }
                    // The hook units of the class, at its end in registration
                    // order (decision
                    // 0026-initialization-hooks-and-edit-ownership, §10).
                    units.extend(
                        self.construction()
                            .hook_record
                            .outcomes()
                            .iter()
                            .filter(|outcome| outcome.class() == class)
                            .filter_map(|outcome| outcome.unit().cloned())
                            .map(|unit| ids.apply(unit)),
                    );
                }
            }
        }
        // The units of the bodies of the static functions of created types,
        // by type, then in source order (decision
        // 0022-factories-and-identity, §10).
        let ast = self.program_now();
        for (handle, results) in self.instance_analyses() {
            let functions = self
                .creations()
                .class_of(handle)
                .map_or_else(Vec::new, |class| anonymous_functions(ast, class));
            for function in functions {
                let sites = self.with_instance(Some(handle), || self.unit_sites(function).to_vec());
                units.extend(
                    sites
                        .iter()
                        .filter_map(|&site| results.evaluation.unit(site)),
                );
            }
        }
        // Their names are printed as they stand at the end of the analysis
        // (see `crate::instance`).
        let units = units
            .into_iter()
            .map(|unit| {
                let name = crate::instance::render(self, unit.name());
                if name == unit.name() {
                    unit
                } else {
                    let mut renamed = Function::clone(&unit);
                    renamed.set_name(name);
                    Rc::new(renamed)
                }
            })
            .collect();
        Ok(self.analysis().units.get_or_init(|| units).clone())
    }

    /// The IDs of the constructed program by those of the construction
    /// (see [`ProgramTable::construction_ids`]); none if the program table
    /// has an error.
    fn construction_ids(&self) -> ConstructionIds {
        self.program_table()
            .as_ref()
            .map(ProgramTable::construction_ids)
            .unwrap_or_default()
    }

    /// Runs the function `function` with the interpreter and returns its
    /// result (decision record 0010-interpreter-and-host-interface, §9), for
    /// differential tests that compare interpreted and native execution.
    ///
    /// The entry is the function's [checked BIR](Self::function_bir), which
    /// is built if it is not built yet. The run uses the same host and cycle
    /// detection as compile-time evaluation, and the database's
    /// [`ExecutionPolicy`] with the full budgets (decision record
    /// 0011-execution-policy, §1).
    ///
    /// The run is not part of the program's analysis: it adds nothing to
    /// [`diagnostics`](Self::diagnostics), and its result is not memoized.
    /// The BIR of the functions it builds and the evaluations this performs
    /// are the memoized results of [`function_bir`](Self::function_bir) and
    /// [`comptime_value`](Self::comptime_value), the same as if those
    /// queries had been asked first.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if building the BIR of the function or of a
    /// function it calls is canceled, or if the run is canceled (see the
    /// [crate documentation](crate#cancellation)).
    ///
    /// Otherwise the inner result is an [`InterpretError`]:
    ///
    /// - [`NotPerformed`](InterpretError::NotPerformed) if the function has
    ///   parameters (decision 0017-first-output-slice, §2), whose arguments
    ///   the run would have to guess, or if the function or a
    ///   function it calls has no BIR because of errors that
    ///   [`diagnostics`](Self::diagnostics) reports, a compile-time cycle
    ///   included;
    /// - [`Failed`](InterpretError::Failed) with the interpreter's error and
    ///   frame stack if the run exhausts the step budget or exceeds the
    ///   call-depth limit; the last frame of the stack is the entry, whose
    ///   function is `None`;
    /// - [`Internal`](InterpretError::Internal) for a violated invariant,
    ///   such as a function that does not exist in the input
    ///   ([`EvaluationInternalError::FunctionBuild`]) or an internal error of the
    ///   interpreter ([`EvaluationInternalError::FunctionInterpretation`]).
    ///
    /// [`EvaluationInternalError::FunctionBuild`]: crate::EvaluationInternalError::FunctionBuild
    /// [`EvaluationInternalError::FunctionInterpretation`]: crate::EvaluationInternalError::FunctionInterpretation
    pub fn interpret(
        &self,
        function: FunctionId,
    ) -> Result<Result<Value, InterpretError>, Canceled> {
        self.construct()?;
        evaluation::interpret(self, function)
    }

    /// The checked BIR program of the file, assembled from the
    /// [checked BIR of its functions](Self::function_bir) (see
    /// [`CheckedBir`]).
    ///
    /// The result is [`CheckedBir::HasErrors`] if the file has any error,
    /// syntax or semantic ([`has_errors`](Self::has_errors)); the errors are
    /// reported by [`diagnostics`](Self::diagnostics). Otherwise it is
    /// [`CheckedBir::Built`] with the runtime program (decision
    /// 0033-core-library-and-prelude, §14): `main` and the functions and
    /// extern functions that it reaches through calls and function
    /// constants, each under its ID in the whole program (so the IDs can
    /// have gaps) and with its name (see the
    /// [crate documentation](crate#bir-construction) for the mapping); the
    /// functions that only compile-time code calls are
    /// [`functions_called_at_compile_time`](Self::functions_called_at_compile_time).
    /// The program always passes [`Program::validate`]. If BIR
    /// construction finds a violated invariant, such as a problem that
    /// semantic analysis should have reported or BIR that does not pass the
    /// validator, the result is [`CheckedBir::InternalError`]: a compiler
    /// bug, not a problem of the program.
    ///
    /// Only the BIR of a file without errors is built, so every caller gets
    /// checked, executable BIR (architecture document §3.3). The result is
    /// memoized per revision.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled while the file is
    /// checked (see [`has_errors`](Self::has_errors)); nothing that depends
    /// on it is memoized.
    pub fn bir(&self) -> Result<CheckedBir<'_>, Canceled> {
        let result = if let Some(result) = self.analysis().bir.get() {
            result
        } else {
            let result = if self.has_errors()? {
                None
            } else {
                Some(bir::program(self)?)
            };
            self.analysis().bir.get_or_init(|| result)
        };
        Ok(match result {
            Some(Ok(program)) => CheckedBir::Built(program),
            Some(Err(error)) => CheckedBir::InternalError(error.clone()),
            None => CheckedBir::HasErrors,
        })
    }

    /// The functions that compile-time evaluations called and that the
    /// runtime program of [`bir`](Self::bir) does not hold, in the order of
    /// their IDs, each with its ID and checked BIR (decision
    /// 0033-core-library-and-prelude, §14): helpers of blocks, hook
    /// handlers and factories. `dump bir --comptime` shows them in the
    /// section `// functions called at compile time`. A program with errors
    /// has none.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled, like
    /// [`bir`](Self::bir); the inner error is that of
    /// [`bir`](Self::bir).
    pub fn functions_called_at_compile_time(
        &self,
    ) -> Result<Result<CalledFunctions, BirBuildError>, Canceled> {
        if self.has_errors()? {
            return Ok(Ok(Vec::new()));
        }
        self.evaluation_units()?;
        // The IDs of the constructed program.
        let table = self.program_table();
        let called = self
            .derived
            .called
            .borrow()
            .iter()
            .filter_map(|&callable| match callable {
                Callable::Created(function, handle) => self.created_func_id(function, handle),
                Callable::Function(_) | Callable::Extern(_) => {
                    table.as_ref().ok()?.callable_id(callable).ok()
                }
            })
            .collect();
        bir::compile_time_functions(self, &called)
    }

    /// Records that a compile-time evaluation called the function with the
    /// BIR function ID `id` as the program stands now (see
    /// [`functions_called_at_compile_time`](Self::functions_called_at_compile_time)).
    pub(crate) fn record_compile_time_call(&self, id: FuncId) {
        if let Some(callable) = self.callable_of_now(id) {
            self.derived.called.borrow_mut().insert(callable);
        }
    }

    /// Runs the action "construct the program" to its end, unless it has
    /// already done so in this revision (see [`construct`]).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if a block's run is canceled.
    pub(crate) fn construct(&self) -> Result<(), Canceled> {
        construct::construct(self)
    }

    /// The construction record of the current revision.
    pub(crate) const fn construction(&self) -> &Construction {
        &self.derived.construction
    }

    /// The AST that analysis reads now: the constructed
    /// [program](Self::program) once the action "construct the program" has
    /// run to its end, and before, while the blocks run, the program store
    /// as it stands, with the committed injections of earlier blocks and the
    /// uncommitted ones of the running block (the transactional view of
    /// decision 0014-transactions-and-compile-time-blocks, §5).
    ///
    /// While the blocks run, each internal revision reads the store through
    /// a shared snapshot taken on first use. Every edit advances the
    /// internal revision, so the snapshot of the current one is the store as
    /// it stands; the store copies itself on its next edit only if a
    /// snapshot still shares it.
    pub(crate) fn program_now(&self) -> &Ast {
        if let Some(program) = self.derived.construction.program() {
            return program;
        }
        self.analysis()
            .program
            .get_or_init(|| self.derived.construction.snapshot(self))
    }

    /// Advances the internal revision of the construction (decision
    /// 0014-transactions-and-compile-time-blocks, §5): after an edit of the
    /// program store, a commit, a rollback, the end of a block or a hook
    /// run, a completed class, and when the construction has run to its
    /// end. The next read takes a new snapshot of the program store.
    ///
    /// The advance discards no result by itself (decision
    /// 0027-dependency-tracking-and-invalidation, §7): it compares the
    /// namespaces and members of the store as it stands now with those of
    /// the previous internal revision and changes the keys of the name
    /// slots, member slots and member lists that differ (§4). An injected
    /// declaration or member and its undoing change their slots; a finished
    /// class-level block reveals the members after it, which changes their
    /// slots and the class's member list.
    pub(crate) fn advance_internal_revision(&self) {
        let tracker = &self.derived.tracker;
        tracker.event();
        self.derived.during_construction.advance();
        if self.is_constructed() {
            return;
        }
        let now = Rc::clone(tracker.isolated(|| self.scope_rc()));
        let before = self.derived.baseline.replace(Some(Rc::clone(&now)));
        if let Some(before) = before {
            for key in before.changes(&now) {
                tracker.change(key);
            }
        }
    }

    /// Advances the internal revision after an expansion was linked into
    /// the program store (decision 0034, §8): no event, since no key
    /// changes, but the tables of the next revision see the expansion.
    pub(crate) fn advance_for_expansion(&self) {
        if !self.is_constructed() {
            self.derived.during_construction.advance();
        }
    }

    /// The expansions of the operator uses of the input revision.
    pub(crate) const fn expansions(&self) -> &crate::expansion::Expansions {
        &self.derived.expansions
    }

    /// Records that a compile-time evaluation called the function
    /// `function` (see [`record_compile_time_call`](Self::record_compile_time_call)).
    pub(crate) fn record_compile_time_call_of(&self, function: FunctionId) {
        self.derived
            .called
            .borrow_mut()
            .insert(Callable::Function(function));
    }

    /// The check of the declaration `decl` in the analysis of the
    /// construction, if it is memoized and valid, without recording
    /// anything.
    #[cfg(test)]
    pub(crate) fn construction_check(&self, decl: DeclId) -> Option<Rc<Entry<Rc<[Diagnostic]>>>> {
        self.derived.results.checks.peek(self.tracker(), &decl)
    }

    /// The evaluation state of the analysis of the construction.
    #[cfg(test)]
    pub(crate) const fn construction_evaluation(&self) -> &EvaluationState {
        &self.derived.results.evaluation
    }

    /// Takes the namespaces and members of the program store before its
    /// first edit, against which the first event is compared (see
    /// [`advance_internal_revision`](Self::advance_internal_revision)).
    pub(crate) fn begin_tracking(&self) {
        if self.derived.baseline.borrow().is_some() {
            return;
        }
        let tracker = &self.derived.tracker;
        let scope = Rc::clone(tracker.isolated(|| self.scope_rc()));
        self.derived.baseline.replace(Some(scope));
    }

    /// The dependency tracker of the input revision (see
    /// [`crate::tracking`]).
    pub(crate) fn tracker(&self) -> &Tracker {
        &self.derived.tracker
    }

    /// The dependency tracker of the input revision, shared.
    pub(crate) fn tracker_handle(&self) -> Rc<Tracker> {
        Rc::clone(&self.derived.tracker)
    }

    /// The record of the field `field`, if its type is fixed, which the
    /// innermost computation reads (decision
    /// 0027-dependency-tracking-and-invalidation, §2).
    pub(crate) fn field_record(&self, field: FieldId) -> Option<FieldRecord> {
        self.tracker()
            .read(Key::Field(field), self.program_now().module_of(field));
        self.construction().field_record(field)
    }

    /// Whether the action "construct the program" has run to its end in the
    /// current revision, so that analysis reads the constructed program.
    pub(crate) fn is_constructed(&self) -> bool {
        self.derived.construction.program().is_some()
    }

    /// Sets the test-only hook inside compile-time evaluations: `hook` is
    /// called each time the host has served a function to the interpreter
    /// during an evaluation or a run, before the interpreter's next step,
    /// which checks the cancellation flag of the [`ExecutionPolicy`].
    ///
    /// A test can pause the analysis there, set the flag and resume it: the
    /// interpreter then stops the evaluation before its next step (decision
    /// 0028-ide-semantic-services, §16). The hook is not an input: setting it
    /// keeps the revision and the derived results. It exists only in this
    /// crate's tests and with the feature `test-hooks`, which only tests
    /// enable.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn set_evaluation_hook(&mut self, hook: impl Fn() + 'static) {
        self.evaluation_hook = EvaluationHook(Some(Box::new(hook)));
    }

    /// Calls the test-only hook inside evaluations, if a test set one.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn reach_evaluation_hook(&self) {
        if let Some(hook) = &self.evaluation_hook.0 {
            hook();
        }
    }

    /// Makes a test cancel the analysis at `point`, in the analysis during
    /// construction or of the constructed program.
    #[cfg(test)]
    pub(crate) fn cancel_at(&self, point: CancelPoint) {
        self.derived.cancel_at.set(Some(point));
    }

    /// Sets the cancellation flag if a test asked to cancel at `point`,
    /// once.
    #[cfg(test)]
    pub(crate) fn reach_cancel_point(&self, point: CancelPoint) {
        if self.derived.cancel_at.get() == Some(point) {
            self.derived.cancel_at.set(None);
            self.policy.cancellation.cancel();
        }
    }

    /// The tables of the AST that analysis reads now (see
    /// [`program_now`](Self::program_now)).
    fn analysis(&self) -> &Analysis {
        if self.is_constructed() {
            &self.derived.constructed
        } else {
            self.derived.during_construction.current()
        }
    }

    /// The derived results of the analysis that reads the program now: the
    /// one analysis of the construction, or that of the constructed
    /// program.
    fn results(&self) -> &Results {
        if self.is_constructed() {
            &self.derived.constructed_results
        } else {
            &self.derived.results
        }
    }

    /// Runs `f` with `instance` as the created type whose static functions'
    /// bodies are checked, evaluated or built (decision
    /// 0022-factories-and-identity, §6), and restores the previous one
    /// afterwards.
    ///
    /// While a type is set, the types, checks and evaluations of the bodies
    /// of its class's static functions are those of that type, kept in an
    /// analysis of their own, and `Self` there denotes the type; a body of
    /// another function is analyzed as always. The evaluation and the build
    /// of a function set the type that their function needs, or none.
    pub(crate) fn with_instance<T>(
        &self,
        instance: Option<TypeHandle>,
        f: impl FnOnce() -> T,
    ) -> T {
        let previous = self.derived.instance.replace(instance);
        let result = f();
        self.derived.instance.set(previous);
        result
    }

    /// The created type whose static functions' bodies are analyzed now, if
    /// any (see [`with_instance`](Self::with_instance)).
    pub(crate) const fn current_instance(&self) -> Option<TypeHandle> {
        self.derived.instance.get()
    }

    /// The created type for which the body of `function` is analyzed now:
    /// the [current type](Self::current_instance) if `function` is a static
    /// function of the anonymous class that created it.
    pub(crate) fn instance_of(&self, function: FunctionId) -> Option<TypeHandle> {
        let handle = self.current_instance()?;
        let class = anonymous_class_of(self.program_now(), function)?;
        (self.creations().class_of(handle) == Some(class)).then_some(handle)
    }

    /// The analysis that holds the results of the body of `function`: the
    /// analysis of the created type for which it is analyzed now (see
    /// [`instance_of`](Self::instance_of)), otherwise that of the program.
    fn analysis_for(&self, function: Option<FunctionId>) -> (&Results, Option<TypeHandle>) {
        let results = self.results();
        let instance = function.and_then(|function| self.instance_of(function));
        let results = instance.map_or(results, |handle| {
            results.instances.get(handle, || results.sibling(handle))
        });
        (results, instance)
    }

    /// The analyses of the bodies of the static functions of the created
    /// types, with their types, in the fixed order of the types (decision
    /// 0022-factories-and-identity, §9).
    fn instance_analyses(&self) -> Vec<(TypeHandle, &Results)> {
        let mut analyses = self.results().instances.all();
        let mut handles: Vec<TypeHandle> = analyses.iter().map(|&(handle, _)| handle).collect();
        self.creations().sort_by_order(self, &mut handles);
        analyses.sort_by_key(|&(handle, _)| handles.iter().position(|&known| known == handle));
        analyses
    }

    /// The diagnostics of the bodies of the static functions of created
    /// types that were requested (decision 0022-factories-and-identity,
    /// §6): those of their checks and of their evaluations, each with the
    /// note ``in `get` of `class@3:5#2` ``. Identical diagnostics of
    /// several types are reported once, with the note of the first type in
    /// the fixed order of §9.
    fn instance_diagnostics(&self) -> Vec<Diagnostic> {
        let ast = self.program_now();
        let mut seen: Vec<Diagnostic> = Vec::new();
        let mut diagnostics = Vec::new();
        for (handle, analysis) in self.instance_analyses() {
            let functions = self
                .creations()
                .class_of(handle)
                .map_or_else(Vec::new, |class| anonymous_functions(ast, class));
            let mut found: Vec<(Option<FunctionId>, Diagnostic)> = Vec::new();
            for &function in &functions {
                let own = analysis
                    .checks
                    .peek(self.tracker(), &DeclId::Function(function));
                found.extend(
                    own.iter()
                        .flat_map(|own| own.value.iter())
                        .map(|diagnostic| (Some(function), diagnostic.clone())),
                );
            }
            for diagnostic in analysis.evaluation.diagnostics() {
                let function = self.instance_function_at(handle, &diagnostic);
                found.push((function, diagnostic));
            }
            for (function, diagnostic) in found {
                if seen.contains(&diagnostic) {
                    continue;
                }
                seen.push(diagnostic.clone());
                diagnostics.push(self.with_instance_note(handle, function, diagnostic));
            }
        }
        diagnostics
    }

    /// The static function of the class of the created type `handle` whose
    /// body contains the primary label of `diagnostic`, if any. A label in
    /// expanded code, such as the literal of one of `core`'s transformers,
    /// lies in the body that contains the outermost use of the expansion to
    /// which the diagnostic is traced (decision 0034, §11; #533).
    pub(crate) fn instance_function_at(
        &self,
        handle: TypeHandle,
        diagnostic: &Diagnostic,
    ) -> Option<FunctionId> {
        let class = self.creations().class_of(handle)?;
        let functions = anonymous_functions(self.program_now(), class);
        let direct = functions.iter().copied().find(|&function| {
            node_span(self, function.into()).is_some_and(|span| span_owns_error(span, diagnostic))
        });
        if direct.is_some() || diagnostic.severity() != Severity::Error {
            return direct;
        }
        let label = diagnostic.primary_label()?.span();
        let use_ = crate::expansion::ExpandedSpans::new(self).outermost_use_at(self, label)?;
        let function = self.expr_function(use_)?;
        functions.contains(&function).then_some(function)
    }

    /// `diagnostic` of the body of the static function `function` checked
    /// or evaluated for the created type `handle`, with the note ``in `get`
    /// of `class@3:5#2` ``, or ``in `class@3:5#2` `` without a function
    /// (decision 0022-factories-and-identity, §6).
    pub(crate) fn with_instance_note(
        &self,
        handle: TypeHandle,
        function: Option<FunctionId>,
        diagnostic: Diagnostic,
    ) -> Diagnostic {
        let name = function
            .and_then(|function| self.program_now().function(function)?.name())
            .map(|name| name.text().to_owned());
        let type_name = self.type_marker(handle);
        match name {
            Some(name) => diagnostic.with_note(format!("in `{name}` of `{type_name}`")),
            None => diagnostic.with_note(format!("in `{type_name}`")),
        }
    }

    /// The diagnostics of the check of the function `function` whose BIR a
    /// unit read for the created type `instance`, or for none (see
    /// [`evaluation::read_results`]): for a type, those of the check of the
    /// body for that type, each with the note of
    /// [`with_instance_note`](Self::with_instance_note).
    pub(crate) fn read_check_diagnostics(
        &self,
        function: FunctionId,
        instance: Option<TypeHandle>,
    ) -> Vec<Diagnostic> {
        let own = self.with_instance(instance, || self.own_check_diagnostics(function));
        own.iter()
            .map(|diagnostic| {
                instance.map_or_else(
                    || diagnostic.clone(),
                    |handle| self.with_instance_note(handle, Some(function), diagnostic.clone()),
                )
            })
            .collect()
    }

    /// The function whose body contains the expression `expr`, if any.
    pub(crate) fn expr_function(&self, expr: ExprId) -> Option<FunctionId> {
        let scopes = self.body_scopes();
        scopes
            .owner(expr)
            .and_then(|owner| scopes.body_function(owner))
    }

    /// The function whose body contains the site `site`, if any: a site of
    /// a body or a left side of a path in a body.
    pub(crate) fn site_function(&self, site: EvaluationSite) -> Option<FunctionId> {
        self.sites().function(site).or_else(|| match site {
            EvaluationSite::Type(type_expr) => self
                .body_scopes()
                .body_function(Owner::TypePosition(type_expr)),
            EvaluationSite::Transfer(_) | EvaluationSite::Binding(_) => None,
        })
    }

    /// The created type for which the site `site` is evaluated now, if it
    /// is in the body of a static function of the type's class (see
    /// [`instance_of`](Self::instance_of)).
    pub(crate) fn site_instance(&self, site: EvaluationSite) -> Option<TypeHandle> {
        self.site_function(site)
            .and_then(|function| self.instance_of(function))
    }

    /// The signature of the static function `function` of the created type
    /// `handle`, evaluated at the type's creation (decision
    /// 0022-factories-and-identity, §6).
    pub(crate) fn created_signature(
        &self,
        function: FunctionId,
        handle: TypeHandle,
    ) -> Option<FunctionSignature> {
        self.creations().signature(handle, function)
    }

    /// The BIR function ID of the static function `function` of the created
    /// type `handle` (see [`crate::instance`]).
    pub(crate) fn created_func_id(
        &self,
        function: FunctionId,
        handle: TypeHandle,
    ) -> Option<FuncId> {
        self.derived.created_functions.id(function, handle)
    }

    /// The static function and created type with the BIR function ID `id`,
    /// if it is one (see [`crate::instance`]).
    pub(crate) fn created_function(&self, id: FuncId) -> Option<(FunctionId, TypeHandle)> {
        self.derived.created_functions.get(id)
    }

    /// The function, extern function or static function of a created type
    /// with the BIR function ID `id`, as the program stands now.
    pub(crate) fn callable_of_now(&self, id: FuncId) -> Option<Callable> {
        if let Some((function, handle)) = self.created_function(id) {
            return Some(Callable::Created(function, handle));
        }
        self.program_table().as_ref().ok()?.entry(id)
    }

    /// The markers of the names that are printed at the end (see
    /// [`crate::instance`]).
    pub(crate) const fn markers(&self) -> &Markers {
        &self.derived.markers
    }

    /// The marker of the name of the created type `handle`, which the
    /// diagnostics and dumps print as the name stands at their end
    /// (decision 0022-factories-and-identity, §9).
    pub(crate) fn type_marker(&self, handle: TypeHandle) -> String {
        self.markers().marker(Printed::Type(handle))
    }

    /// The name of the built-in type `name` of `core` for a diagnostic
    /// (decision 0033-core-library-and-prelude, §9): its plain name if no
    /// module of the program shadows it, else the marker that a diagnostic
    /// about a module that shadows it prints as `core::I32` (see
    /// [`Printed::Builtin`]).
    pub(crate) fn builtin_marker(&self, name: &'static str) -> String {
        let ast = self.program_now();
        if ast.modules().all(|module| self.prints_plain(module, name)) {
            name.to_owned()
        } else {
            self.markers().marker(Printed::Builtin(name))
        }
    }

    /// Whether a diagnostic about the module `module` names the built-in
    /// type `name` of `core` by its plain name (decision
    /// 0033-core-library-and-prelude, §9): in `core` itself, and where the
    /// module reaches it through the prelude, neither declaring nor
    /// importing the name.
    pub(crate) fn prints_plain(&self, module: ModuleId, name: &str) -> bool {
        if crate::library::core_module(self.program_now()) == Some(module) {
            return true;
        }
        self.imports().name(module, name).is_none()
            && self.scope().declaration(module, name).is_none()
            && matches!(
                self.prelude_now(module, name),
                Some(Definition::BuiltinType(_))
            )
    }

    /// The name of the declaration `decl` for a diagnostic: in a project the
    /// marker of its name, which a diagnostic about another module prints as
    /// its path (see [`crate::instance`]); in a single file its plain name.
    /// `None` if it has no name.
    pub(crate) fn decl_marker(&self, decl: DeclId) -> Option<String> {
        if self.tree().is_single_file() {
            return self
                .program_now()
                .decl_name(decl)
                .map(|name| name.text().to_owned());
        }
        Some(self.markers().marker(Printed::Decl(decl)))
    }

    /// The functions that the program declares, in source order, as it
    /// stands now (see [`declared_functions`](Self::declared_functions)).
    ///
    /// The `_now` queries answer for the program as it stands, without
    /// constructing it first: the analysis that a block's run requests uses
    /// them (decision 0014-transactions-and-compile-time-blocks, §5), and so
    /// does the analysis of the constructed program.
    pub(crate) fn declared_functions_now(&self) -> &[FunctionId] {
        self.scope().declared()
    }

    /// What `name` denotes in the namespace of the entry module as it stands
    /// now (see [`lookup`](Self::lookup)).
    pub(crate) fn lookup_now(&self, name: &str) -> Option<Definition> {
        self.lookup_in_now(self.entry_module()?, name)
    }

    /// What `name` denotes in the namespace of the module `module` as it
    /// stands now (see [`lookup_in`](Self::lookup_in)).
    ///
    /// The innermost computation reads the name slot of `name` in `module`,
    /// also when nothing declares it and for a built-in name, unless an
    /// import adds it (decision 0027-dependency-tracking-and-invalidation,
    /// §3, §8).
    pub(crate) fn lookup_in_now(&self, module: ModuleId, name: &str) -> Option<Definition> {
        if let Some((_, target)) = self.imports().name(module, name) {
            return target;
        }
        self.read_name(module, name);
        self.scope()
            .declaration(module, name)
            .or_else(|| self.prelude_now(module, name))
    }

    /// What `name` denotes in the prelude of the module `module`: an
    /// exported declaration or precedence group of `core` with that name
    /// (decision 0033-core-library-and-prelude, §4, §9), with the lowest priority of
    /// a module's names. `core` itself has no prelude, and neither has a
    /// module whose file begins with `prelude = false;` (§8): it loses all
    /// prelude names, `I32` included.
    pub(crate) fn prelude_now(&self, module: ModuleId, name: &str) -> Option<Definition> {
        let ast = self.program_now();
        let core = crate::library::core_module(ast).filter(|&core| core != module)?;
        if ast
            .prelude(module)
            .is_some_and(backseat_ast::PreludeDirective::opts_out)
        {
            return None;
        }
        let definition = self.scope().declaration(core, name)?;
        // A group of `core` is a prelude name too (§4), like its types and
        // intrinsics, if it is exported.
        let exported = match (&definition, self.scope().declaration_decl(core, name)) {
            (_, Some(decl)) => crate::imports::is_exported(ast, decl),
            (Definition::Group(group), None) => ast
                .precedence(*group)
                .is_some_and(backseat_ast::PrecedenceDecl::is_exported),
            (_, None) => false,
        };
        exported.then_some(definition)
    }

    /// What the name `name` denotes among the declarations of `core`,
    /// exported or not: the referent of a bound name of a built-in type or
    /// intrinsic (decision 0035-hygiene-bound-names, §6).
    pub(crate) fn core_declaration_now(&self, name: &str) -> Option<Definition> {
        let core = crate::library::core_module(self.program_now())?;
        self.scope().declaration(core, name)
    }

    /// Whether an import of the module `module` adds `name` without
    /// resolving it, so that the name has the error type and its uses cause
    /// no further diagnostics (decision
    /// 0025-modules-imports-and-the-scheduler, §21, "Cascades").
    pub(crate) fn is_unresolved_import(&self, module: Option<ModuleId>, name: &str) -> bool {
        module
            .and_then(|module| self.imports().name(module, name))
            .is_some_and(|(_, target)| target.is_none())
    }

    /// The declaration of the module `module` that declares `name` as the
    /// program stands now: the first function, extern function or class
    /// with that name, or `None` if none has it. Imports are not
    /// declarations.
    pub(crate) fn declaration_now(&self, module: ModuleId, name: &str) -> Option<DeclId> {
        self.read_name(module, name);
        self.scope().declaration_decl(module, name)
    }

    /// What the name `main` denotes among the declarations of the module of
    /// the entry point, as the program stands now (decision
    /// 0025-modules-imports-and-the-scheduler, §5): the module of a single
    /// source file, the module `main` of a project. `None` without such a
    /// module or declaration; an import of `main` is no declaration.
    pub(crate) fn entry_definition_now(&self) -> Option<Definition> {
        let module = self.entry_file_module()?;
        self.read_name(module, "main");
        self.scope().declaration(module, "main")
    }

    /// Records that the innermost computation reads the name slot of `name`
    /// in the namespace of `module` (see [`crate::tracking`]).
    pub(crate) fn read_name(&self, module: ModuleId, name: &str) {
        let tracker = self.tracker();
        if tracker.is_active() {
            tracker.read(Key::Name(module, name.into()), Some(module));
        }
    }

    /// Records that the innermost computation reads `key` of the declared
    /// class `class`, of the module of the class.
    fn read_class_key(&self, class: ClassId, key: impl FnOnce() -> Key) {
        let tracker = self.tracker();
        if tracker.is_active() {
            tracker.read(key(), self.program_now().module_of(class));
        }
    }

    /// The function that is the entry point as the program stands now, if
    /// the entry module declares `function main` (see
    /// [`entry_definition_now`](Self::entry_definition_now)). Sema determines
    /// it; code generation and the interpreter's differential run use it.
    pub(crate) fn entry_function_now(&self) -> Option<FunctionId> {
        if let Definition::Function(main) = self.entry_definition_now()? {
            Some(main)
        } else {
            None
        }
    }

    /// The module whose file holds the entry point: the module of a single
    /// source file, or the module `main` of a project if it has a file
    /// (`src/main.bs`).
    pub(crate) fn entry_file_module(&self) -> Option<ModuleId> {
        if self.tree.is_single_file() {
            return self.ast().modules().next();
        }
        let main = ModulePath::new(["main"]);
        self.tree.file(&main)?;
        self.tree.module(&main)
    }

    /// The imports of the input, resolved (memoized per input revision).
    pub(crate) fn imports(&self) -> &Imports {
        self.derived.imports.get_or_init(|| Imports::build(self))
    }

    /// The module of the embedded `core` library, which every compilation
    /// mounts beside the program's modules (decision
    /// 0033-core-library-and-prelude); the dumps of the AST leave it out.
    #[must_use]
    pub fn core_module(&self) -> Option<ModuleId> {
        crate::library::core_module(self.ast())
    }

    /// The entry module: the module of a single source file, or the module
    /// `main` of a project (decision 0025-modules-imports-and-the-scheduler,
    /// §5), else the first module, so that [`lookup`](Self::lookup) has a
    /// namespace; `None` for a store without modules.
    pub(crate) fn entry_module(&self) -> Option<ModuleId> {
        self.tree
            .module(&ModulePath::new(["main"]))
            .or_else(|| self.ast().modules().next())
    }

    /// The referent of the marked path with the index `index` of the
    /// token-sequence literal `literal`, as the check of its body resolved
    /// it, or `None` if it has none: an error, or something that cannot be
    /// bound (decision 0035-hygiene-bound-names, §3, §4, §6).
    pub(crate) fn marked_referent(
        &self,
        literal: ExprId,
        index: usize,
    ) -> Option<backseat_ast::Referent> {
        crate::hygiene::referent(&self.body_scopes().marked(literal, index)?.outcome)
    }

    /// The module whose root the node `node` of the program as it stands is
    /// attached to, or else the module of the file of its span; `None` for
    /// a node of neither.
    ///
    /// The module roots are found through a memo of the analysis, which
    /// walks each parent edge of the program at most once (#422, #429):
    /// name resolution and the diagnostics of unresolved names share it.
    pub(crate) fn module_of_node(&self, node: impl Into<NodeId>) -> Option<ModuleId> {
        let node = node.into();
        let attached = self.analysis().modules.module_of(self.program_now(), node);
        self.attached_or_file(attached, node)
    }

    /// The memo of [`module_of_node`](Self::module_of_node) of the analysis
    /// that reads the program now.
    #[cfg(test)]
    pub(crate) fn module_memo(&self) -> &ModuleOf {
        &self.analysis().modules
    }

    /// `attached`, the module whose root the node `node` of the program as
    /// it stands is attached to, or else the module of the file of its
    /// span.
    fn attached_or_file(&self, attached: Option<ModuleId>, node: NodeId) -> Option<ModuleId> {
        attached.or_else(|| {
            let span = self.program_now().provenance(node)?.span()?;
            self.module_of_file(span.file())
        })
    }

    /// The module of the file `file`, or `None` if it is no module's.
    pub(crate) fn module_of_file(&self, file: FileId) -> Option<ModuleId> {
        let index = self.tree.index(file)?;
        self.tree.module(self.project.modules().get(index)?.path())
    }

    /// The position of the module of the file `file` in module-path order,
    /// the first key of the fixed order of units and created types
    /// (decision 0025-modules-imports-and-the-scheduler, §10); `None` for a
    /// file of no module.
    pub(crate) fn file_rank(&self, file: FileId) -> Option<usize> {
        self.tree.index(file)
    }

    /// The unit or created-type name `name` at a position of the file
    /// `file`, qualified by the path of the file's module in a project,
    /// `a::comptime@5:1`, and unchanged in a single file, for a module with
    /// the empty path or without a file (decision
    /// 0025-modules-imports-and-the-scheduler, §10).
    pub(crate) fn qualified_in_file(&self, file: Option<FileId>, name: String) -> String {
        let path = file
            .and_then(|file| self.tree.index(file))
            .and_then(|index| self.project.modules().get(index))
            .map(ProjectModule::path)
            .filter(|path| !path.is_empty());
        match path {
            Some(path) => format!("{path}::{name}"),
            None => name,
        }
    }

    /// The first member named `name` of the declared class `class`, as the
    /// program stands now, or `None` if it has none.
    pub(crate) fn member_now(&self, class: ClassId, name: &str) -> Option<MemberId> {
        self.read_class_key(class, || Key::Member(class, name.into()));
        self.scope().member(class, name)
    }

    /// The static function named `name` of the declared class `class`, as
    /// the program stands now, or `None` if the class's first member with
    /// that name is no static function.
    pub(crate) fn static_function_now(&self, class: ClassId, name: &str) -> Option<FunctionId> {
        self.read_class_key(class, || Key::Member(class, name.into()));
        self.scope().static_function(class, name)
    }

    /// The fields of the declared class `class` in its state as the program
    /// stands now, in member order (decision 0021-reflection, §10); none for
    /// a class that is not declared in the file root.
    pub(crate) fn fields_now(&self, class: ClassId) -> &[FieldId] {
        self.read_class_key(class, || Key::Members(class));
        self.scope().fields(class)
    }

    /// The first unfinished class-level block of the declared class `class`
    /// as the program stands now, if written fields after it are not
    /// introduced yet (decision 0021-reflection, §2).
    pub(crate) fn fields_pending_on_now(&self, class: ClassId) -> Option<ComptimeBlockId> {
        self.read_class_key(class, || Key::Members(class));
        self.scope().fields_pending_on(class)
    }

    /// The first class-level block of the declared class `class` that has
    /// not finished as the program stands now, if there is one: the class
    /// is not complete yet (decision 0021-reflection, §10).
    pub(crate) fn pending_block_now(&self, class: ClassId) -> Option<ComptimeBlockId> {
        self.read_class_key(class, || Key::Members(class));
        self.scope().pending_block(class)
    }

    /// The name of the function `function` for diagnostics, dumps and
    /// symbols, as the program stands now: its name, qualified with its
    /// class's name for a static function (`Point::seen`; owner preference 1
    /// on #333), or `None` if the function or its class has no name.
    pub(crate) fn function_name_now(&self, function: FunctionId) -> Option<String> {
        if let Some(handle) = self.instance_of(function) {
            return self.created_function_name(function, handle);
        }
        if self.tree().is_single_file() {
            return qualified_name(self.program_now(), function);
        }
        // In a project, the outermost declaration is a marker, printed as
        // its path in a diagnostic about another module (owner R9.14).
        let ast = self.program_now();
        let name = ast.function(function)?.name()?.text();
        match class_of(ast, function) {
            Some(class) => Some(format!(
                "{}::{name}",
                self.decl_marker(DeclId::Class(class))?
            )),
            None => self.decl_marker(DeclId::Function(function)),
        }
    }

    /// The name of the static function `function` of the created type
    /// `handle` for diagnostics, `class@L:C::name`, with the marker of the
    /// type's name (see [`crate::instance`]).
    pub(crate) fn created_function_name(
        &self,
        function: FunctionId,
        handle: TypeHandle,
    ) -> Option<String> {
        let name = self.program_now().function(function)?.name()?;
        Some(format!("{}::{}", self.type_marker(handle), name.text()))
    }

    /// The value that the name expression `expr` denotes, as the program
    /// stands now (see [`resolve_name`](Self::resolve_name)).
    pub(crate) fn resolve_name_now(&self, expr: ExprId) -> Option<Definition> {
        self.body_scopes().name(expr).cloned()
    }

    /// The type that `type_expr` denotes, as the program stands now (see
    /// [`resolve_type`](Self::resolve_type)).
    ///
    /// A header site denotes the type of its memoized value: it is never
    /// evaluated here, so the caller evaluates the sites it needs first. A
    /// site that is not memoized has the error type; it is then in progress
    /// on the active stack, on a cycle that fails it.
    pub(crate) fn resolve_type_now(&self, type_expr: TypeExprId) -> Type {
        // The type of a field is fixed once (decision 0021-reflection, §9).
        if let Some(NodeId::Field(field)) = self.program_now().parent(type_expr) {
            return self
                .field_record(field)
                .map_or(Type::Error, |record| record.ty);
        }
        if site_expr(self.program_now(), type_expr).is_some() {
            return match self.memoized_value(EvaluationSite::Type(type_expr)) {
                Some(Value::Type(handle)) => self.type_for_handle(handle).unwrap_or(Type::Error),
                Some(_) | None => Type::Error,
            };
        }
        self.resolve_type_name(type_expr)
            .and_then(|(_, definition)| definition?.as_type())
            .unwrap_or(Type::Error)
    }

    /// The type of the parameter type or return type `type_expr` in a
    /// signature: the type it denotes, or the error type for a class, which
    /// has no values yet (`E0058`, decision 0020-classes-and-type-values,
    /// §9).
    fn signature_type(&self, type_expr: TypeExprId) -> Type {
        let ty = self.resolve_type_now(type_expr);
        if ty.is_class() { Type::Error } else { ty }
    }

    /// The signature of `function`, as the program stands now (see
    /// [`function_signature`](Self::function_signature)).
    pub(crate) fn function_signature_now(&self, function: FunctionId) -> Option<FunctionSignature> {
        // The static function of an anonymous class has the signature of
        // the created type for which its body is analyzed (decision
        // 0022-factories-and-identity, §6).
        if let Some(handle) = self.instance_of(function) {
            return self.created_signature(function, handle);
        }
        let function = self.program_now().function(function)?;
        let params = self
            .program_now()
            .params(function.params())
            .iter()
            .map(|&param| {
                self.program_now()
                    .param(param)
                    .map_or(Type::Error, |param| self.signature_type(param.ty()))
            })
            .collect();
        Some(FunctionSignature {
            params,
            return_type: self.signature_type(function.return_type()),
        })
    }

    /// The signature of the extern function `function`, as the program
    /// stands now, or `None` if it does not exist (decision
    /// 0017-first-output-slice, §3).
    ///
    /// A type without a C counterpart (`E0053`), a `Unit` parameter or
    /// `TokenSequence` or `Type` anywhere, is [`Type::Error`] like an unknown type
    /// (§11, cascades), so the signature has errors; so is a class
    /// (`E0058`).
    pub(crate) fn extern_signature_now(
        &self,
        function: ExternFunctionId,
    ) -> Option<FunctionSignature> {
        let function = self.program_now().extern_function(function)?;
        let c_type = |ty: Type, is_param: bool| {
            if ty.has_c_counterpart(is_param) {
                ty
            } else {
                Type::Error
            }
        };
        let params = self
            .program_now()
            .params(function.params())
            .iter()
            .map(|&param| {
                self.program_now()
                    .param(param)
                    .map_or(Type::Error, |param| {
                        c_type(self.signature_type(param.ty()), true)
                    })
            })
            .collect();
        Some(FunctionSignature {
            params,
            return_type: c_type(self.signature_type(function.return_type()), false),
        })
    }

    /// The signature of `callable`, a function or an extern function, as
    /// the program stands now.
    pub(crate) fn callable_signature_now(&self, callable: Callable) -> Option<FunctionSignature> {
        match callable {
            Callable::Function(function) => self.function_signature_now(function),
            Callable::Extern(function) => self.extern_signature_now(function),
            Callable::Created(function, handle) => self.created_signature(function, handle),
        }
    }

    /// The function with the BIR function ID `id`, as the program stands
    /// now (see [`function_of`](Self::function_of)).
    pub(crate) fn function_of_now(&self, id: FuncId) -> Option<FunctionId> {
        match self.declaration_of_now(id)? {
            DeclId::Function(function) => Some(function),
            DeclId::ExternFunction(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_) => None,
        }
    }

    /// The declaration with the BIR function ID `id`, as the program stands
    /// now (see [`declaration_of`](Self::declaration_of)).
    pub(crate) fn declaration_of_now(&self, id: FuncId) -> Option<DeclId> {
        self.program_table()
            .as_ref()
            .ok()?
            .entry(id)
            .map(DeclId::from)
    }

    /// The type of the expression `expr`, as the program stands now (see
    /// [`type_of`](Self::type_of)).
    pub(crate) fn type_of_now(&self, expr: ExprId) -> Option<Type> {
        let root = self.body_scopes().root(expr)?;
        self.root_types(root)?.value.get(&expr).cloned()
    }

    /// The types of the expressions of the root expression `root`
    /// (memoized), or `None` if it is no root. The signatures of the
    /// functions it calls and the values of the left sides of its paths are
    /// read as they are memoized (see [`resolve_type_now`](Self::resolve_type_now)).
    fn root_types(&self, root: ExprId) -> Option<Rc<Entry<ExprTypes>>> {
        if self.body_scopes().root(root) != Some(root) {
            return None;
        }
        // The uses of the root expand before its types are inferred
        // (decision 0034, §4).
        crate::expansion::ensure_expanded(self, root);
        let (results, instance) = self.analysis_for(self.expr_function(root));
        Some(results.types.get(
            self.tracker(),
            root,
            Computed::Types(root, instance),
            || typeck::infer(self, root),
        ))
    }

    /// The diagnostics of the check of the root expression `root`
    /// (memoized; see [`typeck::check_root`]): those of its expressions and,
    /// for the tail expression of a function body, a type other than the
    /// return type. They are part of the check of the declaration or block
    /// that contains the root, and an evaluation site in the root owns them
    /// by its span.
    pub(crate) fn root_check_diagnostics(&self, root: ExprId) -> Rc<[Diagnostic]> {
        if self.body_scopes().root(root) != Some(root) {
            return Rc::new([]);
        }
        crate::expansion::ensure_expanded(self, root);
        let (results, instance) = self.analysis_for(self.expr_function(root));
        let entry = results.root_checks.get(
            self.tracker(),
            root,
            Computed::RootCheck(root, instance),
            || {
                let mut own = Vec::new();
                typeck::check_root(self, root, &mut own);
                own.into()
            },
        );
        Rc::clone(&entry.value)
    }

    /// The handle of the type `ty` for a type value, or `None` if no type
    /// value can denote it (see [`TypeTable::handle`]).
    pub(crate) fn type_handle(&self, ty: &Type) -> Option<TypeHandle> {
        self.derived.types.handle(ty)
    }

    /// A new handle for a created type that `make` builds from it (see
    /// [`TypeTable::allocate`]).
    pub(crate) fn allocate_type(&self, make: &dyn Fn(TypeHandle) -> Type) -> Option<TypeHandle> {
        self.derived.types.allocate(make)
    }

    /// The created types and the creation log of the input revision.
    pub(crate) const fn creations(&self) -> &Creations {
        &self.derived.creations
    }

    /// The memo tables of memoized factories (see [`crate::memo`]).
    pub(crate) const fn memos(&self) -> &crate::memo::Memos {
        &self.derived.memos
    }

    /// The check points of the input revision (see [`crate::dependent`]).
    pub(crate) const fn check_points(&self) -> &crate::dependent::CheckPoints {
        &self.derived.check_points
    }

    /// The classes that the per-call `E0059`s of the input revision looked
    /// in (see [`crate::dependent::LookedIn`]).
    pub(crate) const fn looked_in_classes(&self) -> &crate::dependent::LookedInClasses {
        &self.derived.looked_in
    }

    /// Every type of the type table with its handle and name, in handle
    /// order.
    pub(crate) fn type_names(&self) -> Vec<(TypeHandle, String)> {
        self.derived
            .types
            .entries()
            .into_iter()
            .filter_map(|(handle, ty)| {
                let name = type_name(self, &ty)?;
                Some((handle, crate::instance::render(self, &name)))
            })
            .collect()
    }

    /// The diagnostics of entry-point validation, as the program stands now
    /// (see [`entry_point_diagnostics`](Self::entry_point_diagnostics);
    /// memoized).
    pub(crate) fn entry_point_diagnostics_now(&self) -> Rc<[Diagnostic]> {
        let entry =
            self.results()
                .entry_point
                .get(self.tracker(), (), Computed::EntryPoint, || {
                    entry_point::diagnostics(self)
                        .into_iter()
                        .map(|diagnostic| crate::instance::render_diagnostic(self, diagnostic))
                        .collect()
                });
        Rc::clone(&entry.value)
    }

    /// Whether the function `function` has errors of its own (see
    /// [`function_bir`](Self::function_bir)): a syntax diagnostic of
    /// severity [`Severity::Error`] whose primary label lies within the
    /// function's span, or a semantic one of the function's own check
    /// ([`own_check_diagnostics`](Self::own_check_diagnostics)).
    ///
    /// Only the syntax diagnostics of the input and the
    /// [diagnostics of the checks](Self::check_diagnostics) are considered,
    /// never those of compile-time evaluation, which depend on the BIR of
    /// the functions (decision record 0010-interpreter-and-host-interface,
    /// §6).
    pub(crate) fn has_own_errors(&self, function: FunctionId) -> bool {
        self.has_own_syntax_errors(function)
            || self
                .own_check_diagnostics(function)
                .iter()
                .any(|diagnostic| diagnostic.severity() == Severity::Error)
    }

    /// The diagnostics that the check of the function `function` produced,
    /// the entry-point diagnostics about `main` included, in the order they
    /// were found.
    ///
    /// Semantic diagnostics are attributed to the declaration whose check
    /// produced them, not by their span (decision
    /// 0014-transactions-and-compile-time-blocks, §7): the nodes of an
    /// injected function have spans inside the token-sequence literal of
    /// the function that injected it.
    ///
    /// The check reads the signatures as they are memoized: the caller
    /// evaluates the header sites that the function's header and body need
    /// first (see `evaluation::ensure_owner`).
    pub(crate) fn own_check_diagnostics(&self, function: FunctionId) -> Rc<[Diagnostic]> {
        self.decl_checks(DeclId::Function(function))
    }

    /// The diagnostics that the check of the extern declaration `function`
    /// produced, in the order they were found.
    pub(crate) fn own_extern_check_diagnostics(
        &self,
        function: ExternFunctionId,
    ) -> Rc<[Diagnostic]> {
        self.decl_checks(DeclId::ExternFunction(function))
    }

    /// The diagnostics that the check of the class `class` produced, in the
    /// order they were found (see [`class::check`]):
    /// its name, its members' names and its fields' types. The static
    /// functions have checks of their own.
    pub(crate) fn own_class_check_diagnostics(&self, class: ClassId) -> Rc<[Diagnostic]> {
        self.decl_checks(DeclId::Class(class))
    }

    /// The diagnostics of the check of the function, static function, extern
    /// declaration or class `decl` (memoized): its name, its header and, for
    /// a function, its body, and the entry-point diagnostics about `main`.
    fn decl_checks(&self, decl: DeclId) -> Rc<[Diagnostic]> {
        let function = match decl {
            DeclId::Function(function) => Some(function),
            DeclId::ExternFunction(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_) => None,
        };
        let checked = self.analysis().checked.get_or_init(|| {
            let ast = self.program_now();
            let anonymous = self
                .body_scopes()
                .anonymous_classes()
                .iter()
                .flat_map(|&class| anonymous_functions(ast, class));
            ast.all_decls()
                .filter(|decl| !matches!(decl, DeclId::ComptimeBlock(_)))
                .chain(program_functions(ast).into_iter().map(DeclId::Function))
                .chain(anonymous.map(DeclId::Function))
                .collect()
        });
        if !checked.contains(&decl) {
            return Rc::new([]);
        }
        let (results, instance) = self.analysis_for(function);
        let entry = results.checks.get(
            self.tracker(),
            decl,
            Computed::Check(decl, instance),
            || {
                let mut own = Vec::new();
                match decl {
                    // The body of a static function of an anonymous class
                    // is checked for each created type that needs it; its
                    // header and names are checked once, with the code
                    // around the class (decision 0022-factories-and-identity,
                    // §2, §6).
                    DeclId::Function(id)
                        if anonymous_class_of(self.program_now(), id).is_some() =>
                    {
                        if self.instance_of(id).is_some()
                            && let Some(function) = self.program_now().function(id)
                        {
                            typeck::check_body(self, id, function, &mut own);
                        }
                    }
                    DeclId::Function(id) => {
                        if let Some(function) = self.program_now().function(id) {
                            resolve::check_declaration(self, id, function, &mut own);
                            typeck::check_body(self, id, function, &mut own);
                        }
                        if let Some(Definition::Function(main)) = self.entry_definition_now()
                            && main == id
                        {
                            own.extend_from_slice(&self.entry_point_diagnostics_now());
                        }
                    }
                    DeclId::ExternFunction(id) => {
                        if let Some(function) = self.program_now().extern_function(id) {
                            resolve::check_extern_declaration(self, id, function, &mut own);
                        }
                    }
                    DeclId::Class(id) => class::check(self, id, &mut own),
                    DeclId::ComptimeBlock(_) => {}
                }
                own.into()
            },
        );
        Rc::clone(&entry.value)
    }

    /// The diagnostics of the check of the header type position
    /// `type_expr` if it is not a single name (memoized; see
    /// [`typeck::check_type_position`]); they are part of the check of its
    /// declaration.
    pub(crate) fn type_position_checks(&self, type_expr: TypeExprId) -> Rc<[Diagnostic]> {
        let positions = self.analysis().type_positions.get_or_init(|| {
            self.body_scopes()
                .owners()
                .iter()
                .filter_map(|owner| match owner {
                    Owner::TypePosition(type_expr) => Some(*type_expr),
                    Owner::Function(_) | Owner::Block(_) => None,
                })
                .collect()
        });
        if !positions.contains(&type_expr) {
            return Rc::new([]);
        }
        let function = self
            .body_scopes()
            .body_function(Owner::TypePosition(type_expr));
        let (results, _) = self.analysis_for(function);
        let entry = results.type_position_checks.get(
            self.tracker(),
            type_expr,
            Computed::TypePosition(type_expr),
            || {
                let mut own = Vec::new();
                typeck::check_type_position(self, type_expr, &mut own);
                own.into()
            },
        );
        Rc::clone(&entry.value)
    }

    /// Whether the function `function` has syntax errors of its own: a
    /// syntax diagnostic of severity [`Severity::Error`] whose primary label
    /// lies within the span of a function of the input (see
    /// [`span_owns_error`]). Syntax diagnostics exist only for source text,
    /// so they keep this span rule.
    pub(crate) fn has_own_syntax_errors(&self, function: FunctionId) -> bool {
        self.analysis()
            .functions_with_syntax_errors
            .get_or_init(|| self.collect_functions_with_errors(self.syntax_diagnostics.iter()))
            .contains(&function)
    }

    /// The diagnostics of name resolution, type checking, the naming
    /// convention and entry-point validation, sorted like
    /// [`semantic_diagnostics`](Self::semantic_diagnostics), which adds
    /// those of compile-time evaluation (memoized).
    ///
    /// The checks read the signatures as they are memoized: the caller
    /// evaluates every header site first (`evaluation::ensure_all`).
    pub(crate) fn check_diagnostics(&self) -> &[Diagnostic] {
        self.analysis().check_diagnostics.get_or_init(|| {
            let mut diagnostics = Vec::new();
            for id in program_functions(self.program_now()) {
                diagnostics.extend_from_slice(&self.own_check_diagnostics(id));
            }
            for (id, _) in self.program_now().all_extern_functions() {
                diagnostics.extend_from_slice(&self.own_extern_check_diagnostics(id));
            }
            for (id, _) in self.program_now().all_classes() {
                diagnostics.extend_from_slice(&self.own_class_check_diagnostics(id));
            }
            // The naming convention is independent of the checks of the
            // declarations: a violation does not give a function errors of
            // its own (see `naming`).
            for decl in naming_decls(self.program_now()) {
                diagnostics.extend(naming::check_decl(self, decl));
            }
            diagnostics.extend(naming::check_groups(self));
            // Intrinsic attributes outside `core` (`E0080`, decision
            // 0033-core-library-and-prelude, §3).
            diagnostics.extend(crate::attributes::intrinsic_diagnostics(self));
            // The intrinsic declarations of `core` and the functions without
            // a body (decision 0033-core-library-and-prelude, §3).
            diagnostics.extend(crate::library::core_diagnostics(self));
            diagnostics.extend(crate::library::without_body(self));
            // The diagnostics about a `main` function are part of its check;
            // the others belong to no declaration.
            if !matches!(self.entry_definition_now(), Some(Definition::Function(_))) {
                diagnostics.extend_from_slice(&self.entry_point_diagnostics_now());
            }
            // The imports belong to no declaration either (decision
            // 0025-modules-imports-and-the-scheduler, §6).
            diagnostics.extend(self.imports().diagnostics(self));
            // Neither do the conflicts of extern declarations across
            // modules (decision 0025-modules-imports-and-the-scheduler, §9).
            diagnostics.extend(resolve::extern_signature_conflicts(self));
            self.sort_diagnostics(&mut diagnostics);
            diagnostics
        })
    }

    /// The diagnostics of the compile-time-only operations that are
    /// reachable at runtime (`E0048`) and of the declared classes that
    /// contain themselves (`E0061`, decision 0022-factories-and-identity,
    /// §5), memoized. They are not errors of a function, so they are not
    /// part of [`check_diagnostics`](Self::check_diagnostics); they are
    /// found after the last block, in the constructed program.
    fn runtime_diagnostics(&self) -> &[Diagnostic] {
        self.analysis().runtime_diagnostics.get_or_init(|| {
            let mut diagnostics = runtime::diagnostics(self);
            diagnostics.extend(crate::created::declared_cycles(self));
            self.sort_diagnostics(&mut diagnostics);
            diagnostics
        })
    }

    /// The handle of the token-sequence literal `literal`, or `None` if it
    /// is not a literal of a function body.
    pub(crate) fn token_sequence_handle(&self, literal: ExprId) -> Option<TokenSequenceHandle> {
        self.token_sequences().handle(literal)
    }

    /// The token-sequence literal that `handle` refers to, or `None` if no
    /// literal has the handle.
    pub(crate) fn token_sequence_literal(&self, handle: TokenSequenceHandle) -> Option<ExprId> {
        self.token_sequences().literal(handle)
    }

    /// The reference of the token-sequence literal with splices `literal`,
    /// or `None` if it is not one of a function body.
    pub(crate) fn splice_reference(&self, literal: ExprId) -> Option<SpliceLiteral> {
        self.token_sequences().reference(literal)
    }

    /// The token-sequence literal with splices that `reference` refers to,
    /// or `None` if no literal has the reference.
    pub(crate) fn splice_literal(&self, reference: SpliceLiteral) -> Option<ExprId> {
        self.token_sequences().spliced(reference)
    }

    /// The token sequence `handle`: the tokens of a literal without splices
    /// of the program as it stands, or a sequence that an evaluation
    /// created; `None` if no sequence has the handle.
    pub(crate) fn sequence(&self, handle: TokenSequenceHandle) -> Option<Sequence> {
        self.derived.created.get(handle).or_else(|| {
            let literal = self.token_sequence_literal(handle)?;
            Sequence::of_literal(self, literal)
        })
    }

    /// The token sequences created in the current input revision.
    pub(crate) const fn created_sequences(&self) -> &CreatedSequences {
        &self.derived.created
    }

    /// The handles of the token-sequence literals (memoized).
    ///
    /// While the program is constructed, the table of each internal
    /// revision extends that of the previous one, so that a handle in a
    /// result that an event did not discard still names its literal; the
    /// constructed program gets a table of its own.
    fn token_sequences(&self) -> &TokenSequences {
        self.analysis().token_sequences.get_or_init(|| {
            if self.is_constructed() {
                return TokenSequences::collect(self);
            }
            let mut table = self.derived.token_table.borrow_mut();
            let grown = table
                .take()
                .unwrap_or_else(|| TokenSequences::collect(self))
                .grown(self.program_now());
            *table = Some(grown.clone());
            grown
        })
    }

    /// The sites of the body of `function` that are evaluated as units of
    /// their own: none for a compile-time-only function, whose `comptime`
    /// code is evaluated per call (decision 0022-factories-and-identity,
    /// §1), otherwise its sites in source order.
    pub(crate) fn unit_sites(&self, function: FunctionId) -> &[EvaluationSite] {
        if runtime::is_compile_time_only(self, function) {
            return &[];
        }
        self.sites().of(function)
    }

    /// Whether the site `site` is evaluated as a unit of its own: not a
    /// site in the body of a compile-time-only function (see
    /// [`unit_sites`](Self::unit_sites)).
    pub(crate) fn is_unit_site(&self, site: EvaluationSite) -> bool {
        self.sites()
            .function(site)
            .is_none_or(|function| !runtime::is_compile_time_only(self, function))
    }

    /// The evaluation sites of the function bodies (memoized).
    pub(crate) fn sites(&self) -> &Sites {
        self.analysis()
            .sites
            .get_or_init(|| self.tracker().isolated(|| Sites::collect(self)))
    }

    /// The evaluation state of the current revision.
    pub(crate) fn evaluation_state(&self) -> &EvaluationState {
        let results = self.results();
        self.current_instance()
            .map_or(&results.evaluation, |handle| {
                &results
                    .instances
                    .get(handle, || results.sibling(handle))
                    .evaluation
            })
    }

    /// The memoized value of `site`, if it was evaluated successfully and
    /// is valid; never evaluates.
    pub(crate) fn memoized_value(&self, site: EvaluationSite) -> Option<Value> {
        self.analysis_for(self.site_function(site))
            .0
            .evaluation
            .value(site)
    }

    /// The evaluation site of the `comptime let` that introduces `binding`.
    pub(crate) fn binding_site(&self, binding: BindingId) -> Option<EvaluationSite> {
        self.sites().binding(binding)
    }

    /// The line index of the source text of the module file `file`
    /// (memoized), or `None` if `file` is no module's or its text is longer
    /// than `u32::MAX` bytes and thus has no line index.
    pub(crate) fn line_index(&self, file: FileId) -> Option<&LineIndex> {
        let index = self.tree.index(file)?;
        self.derived
            .line_indexes
            .get_or_init(|| {
                self.project
                    .modules()
                    .iter()
                    .map(|_| OnceLock::new())
                    .collect()
            })
            .get(index)?
            .get_or_init(|| {
                self.project
                    .modules()
                    .get(index)
                    .and_then(|module| LineIndex::new(module.text()).ok())
            })
            .as_ref()
    }

    /// The program table of the file as it stands (memoized): the BIR
    /// function IDs of its functions and extern functions.
    pub(crate) fn program_table(&self) -> &Result<ProgramTable, BirBuildError> {
        self.analysis()
            .program_table
            .get_or_init(|| self.tracker().isolated(|| ProgramTable::collect(self)))
    }

    /// The source text that `span` covers, or `None` if the span is not in
    /// the file of a module or not within its source text on character
    /// boundaries.
    pub(crate) fn source_text_of(&self, span: Span) -> Option<&str> {
        let module = self.project.modules().get(self.tree.index(span.file())?)?;
        module.text().get(Range::<usize>::from(span.range()))
    }

    /// Sorts `diagnostics` stably by the order of decision
    /// 0025-modules-imports-and-the-scheduler, §12: those of `project.bs`
    /// first, then the modules in module-path order, each by the start of
    /// the primary label; diagnostics without a primary label last.
    pub(crate) fn sort_diagnostics(&self, diagnostics: &mut [Diagnostic]) {
        diagnostics.sort_by_key(|diagnostic| self.tree.sort_key(diagnostic));
    }

    /// The type expression's name and what it denotes, or `None` if the type
    /// expression is an error node, is not a single name or a
    /// module-qualified path to a declaration, or does not exist in the
    /// input; also for a name that an unresolved import adds and for an
    /// erroneous module-qualified path, which have the error type without
    /// further diagnostics (decision 0025-modules-imports-and-the-scheduler,
    /// §21).
    ///
    /// The left side of a path in a body is resolved with the names in scope
    /// at the path ([`BodyScopes::type_name`]); every other type position
    /// with the namespace of its module and, inside a class, `Self`
    /// (decision 0020-classes-and-type-values, §5), which is looked up
    /// first. A module-qualified path (`shapes::Point`) is named by its
    /// written path.
    pub(crate) fn resolve_type_name(
        &self,
        type_expr: TypeExprId,
    ) -> Option<(Cow<'_, str>, Option<Definition>)> {
        match self.program_now().type_expr(type_expr)? {
            TypeExpr::Name(name) => {
                // A bound name of injected code denotes its referent, without
                // a lookup (decision 0035-hygiene-bound-names, §6).
                if let Some(definition) = crate::hygiene::bound_definition(self, type_expr.into()) {
                    let name = crate::hygiene::bound_name(self, type_expr.into())
                        .map_or(Cow::Borrowed(name.as_str()), Cow::Owned);
                    return Some((name, Some(definition)));
                }
                if self.body_scopes().is_member_type(type_expr) {
                    let definition = self.body_scopes().member_name(type_expr).cloned();
                    return self.unless_unresolved(type_expr, name, definition);
                }
                if self.body_scopes().left(type_expr).is_some() {
                    let definition = self.body_scopes().type_name(type_expr).cloned();
                    return self.unless_unresolved(type_expr, name, definition);
                }
                let self_type = (name == SELF)
                    .then(|| enclosing_class(self.program_now(), type_expr))
                    .flatten()
                    .map(Definition::Class);
                let definition =
                    self_type.or_else(|| self.lookup_in_now(self.module_of_node(type_expr)?, name));
                self.unless_unresolved(type_expr, name, definition)
            }
            // A module-qualified path that names a declaration is named like
            // it; any other type position with a call is a site, one with a
            // path that is not called is not supported yet (`E0023`), and
            // one with an anonymous class expression is a site.
            TypeExpr::Expr(expr) => {
                let definition = self.body_scopes().qualified_definition(*expr)?.clone();
                let text = crate::qualified::path_text(self, *expr)?;
                Some((Cow::Owned(text), Some(definition)))
            }
            TypeExpr::Error => None,
        }
    }

    /// The name `name` of the type expression `type_expr` with what it
    /// denotes, or `None` if it denotes nothing because an unresolved import
    /// of its module adds it.
    fn unless_unresolved<'a>(
        &self,
        type_expr: TypeExprId,
        name: &'a str,
        definition: Option<Definition>,
    ) -> Option<(Cow<'a, str>, Option<Definition>)> {
        if definition.is_none() && self.is_unresolved_import(self.module_of_node(type_expr), name) {
            return None;
        }
        Some((Cow::Borrowed(name), definition))
    }

    /// The functions with errors of their own among `diagnostics` (see
    /// [`has_own_errors`](Self::has_own_errors)).
    fn collect_functions_with_errors<'a>(
        &self,
        diagnostics: impl Iterator<Item = &'a Diagnostic>,
    ) -> HashSet<FunctionId> {
        let spans: Vec<(FunctionId, Span)> = program_functions(self.ast())
            .into_iter()
            .filter_map(|id| Some((id, node_span(self, id.into())?)))
            .collect();
        diagnostics
            .flat_map(|diagnostic| {
                spans
                    .iter()
                    .filter(|&&(_, span)| span_owns_error(span, diagnostic))
                    .map(|&(id, _)| id)
            })
            .collect()
    }

    /// The name resolution of the function bodies (memoized).
    ///
    /// It is rebuilt per internal revision, outside of every computation:
    /// each name records the keys that its resolution read, which the
    /// computation that reads the name reads (see [`BodyScopes::name`]).
    pub(crate) fn body_scopes(&self) -> &BodyScopes {
        self.analysis()
            .body_scopes
            .get_or_init(|| self.tracker().isolated(|| BodyScopes::build(self)))
    }

    /// The declarations and members of the modules as the program stands
    /// now (memoized): the keyed state of name and member lookups (decision
    /// 0027-dependency-tracking-and-invalidation, §2).
    fn scope(&self) -> &FileScope {
        self.scope_rc()
    }

    /// The declarations and members of the modules, shared (see
    /// [`scope`](Self::scope)).
    fn scope_rc(&self) -> &Rc<FileScope> {
        self.analysis().scope.get_or_init(|| {
            let construction = self.construction();
            Rc::new(FileScope::build(self.program_now(), &|block| {
                construction.is_finished(block)
            }))
        })
    }
}

/// Whether the error `diagnostic` belongs to the source range `span`, of a
/// function or an evaluation site: its severity is [`Severity::Error`], it
/// is not the diagnostic for a missing `main` function (`E0001`), which
/// belongs to no function, and the range of its primary label lies within
/// `span`, both ends inclusive (see
/// [`Database::function_bir`]).
pub(crate) fn span_owns_error(span: Span, diagnostic: &Diagnostic) -> bool {
    diagnostic.severity() == Severity::Error
        && diagnostic.code().map(DiagnosticCode::as_str) != Some(entry_point::NO_MAIN)
        && diagnostic.primary_label().is_some_and(|label| {
            let label = label.span();
            label.file() == span.file() && span.range().contains_range(label.range())
        })
}

/// The name of the type `ty` of the program of `db` as diagnostics and
/// dumps print it (decision 0020-classes-and-type-values, §11; a created
/// type `class@L:C#n`, decision 0022-factories-and-identity, §9; a memoized
/// factory `Memoize(Box)`, §8), or `None`
/// if it has none: a function type, the error type, or a class without a
/// name (from erroneous source).
pub(crate) fn type_name(db: &Database, ty: &Type) -> Option<String> {
    let ast = db.program_now();
    match ty {
        Type::Anonymous(handle) => Some(db.type_marker(*handle)),
        Type::I32 => Some(db.builtin_marker("I32")),
        Type::Unit => Some(db.builtin_marker("Unit")),
        Type::TokenSequence => Some(db.builtin_marker("TokenSequence")),
        Type::Type => Some(db.builtin_marker("Type")),
        Type::Class(class) => {
            ast.decl_name(DeclId::Class(*class))?;
            db.decl_marker(DeclId::Class(*class))
        }
        Type::Memoized(function) => Some(format!("Memoize({})", qualified_name(ast, *function)?)),
        // Hover prints the type of a value known per call this way
        // (decision 0029-parameter-dependent-paths, §13).
        Type::PerCall => Some("known per call".to_owned()),
        Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..) | Type::Error => {
            None
        }
    }
}

/// The name of the function `function` of the program `ast`, qualified
/// with its class's name for a static function (`Point::seen`; decision
/// 0020-classes-and-type-values, §4), or `None` if the function or its
/// class has no name.
pub(crate) fn qualified_name(ast: &Ast, function: FunctionId) -> Option<String> {
    let name = ast.function(function)?.name()?.text();
    match class_of(ast, function) {
        Some(class) => Some(format!(
            "{}::{name}",
            ast.decl_name(DeclId::Class(class))?.text()
        )),
        None => Some(name.to_owned()),
    }
}

/// The declarations of the program `ast` whose names the naming convention
/// checks (see [`naming::check_decl`]): its functions, static functions
/// included, extern functions, classes and compile-time blocks, whose
/// code may contain anonymous classes.
pub(crate) fn naming_decls(ast: &Ast) -> Vec<DeclId> {
    program_functions(ast)
        .into_iter()
        .map(DeclId::Function)
        .chain(
            ast.all_extern_functions()
                .map(|(id, _)| DeclId::ExternFunction(id)),
        )
        .chain(ast.all_classes().map(|(id, _)| DeclId::Class(id)))
        .chain(
            ast.all_comptime_blocks()
                .map(|(id, _)| DeclId::ComptimeBlock(id)),
        )
        .chain(
            ast.all_classes()
                .flat_map(|(_, class)| class.members())
                .filter_map(|member| match *member {
                    MemberId::ComptimeBlock(block) => Some(DeclId::ComptimeBlock(block)),
                    MemberId::Field(_) | MemberId::Function(_) => None,
                }),
        )
        .collect()
}

/// The syntax diagnostics of the project `project`: those of `project.bs`,
/// then those of each module in module-path order.
fn syntax_diagnostics_of(project: &Project) -> Diagnostics {
    project
        .project_diagnostics()
        .iter()
        .chain(
            project
                .modules()
                .iter()
                .flat_map(|module| module.syntax_diagnostics().iter()),
        )
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_with_errors_in_an_error_free_file_are_internal_errors() {
        use backseat_ast::lower;
        use backseat_base::SourceMap;

        let text = "function main() ~> I32 { 1 }";
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        let [main] = *db.declared_functions().unwrap() else {
            panic!("expected one function");
        };
        // Only a compiler bug can make the memoized result inconsistent with
        // the diagnostics; simulate it.
        db.evaluation_state()
            .memoize_bir(main, CheckedFunctionBir::HasErrors);
        let error = BirBuildError::UnexpectedFunctionErrors { function: main };
        assert_eq!(
            error.to_string(),
            format!("{main} has errors, but the file has none")
        );
        assert_eq!(db.bir(), Ok(CheckedBir::InternalError(error)));
    }

    #[test]
    fn a_span_owns_the_errors_whose_primary_label_lies_within_it() {
        use backseat_base::{SourceMap, TextRange, TextSize};

        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "0123456789").unwrap();
        let other = sources.add("b.bs", "0123456789").unwrap();
        let span = |file, start, end| {
            Span::new(
                file,
                TextRange::new(TextSize::new(start), TextSize::new(end)),
            )
        };
        let owner = span(file, 2, 6);
        let error = |label| Diagnostic::error("error").with_primary_span(label);

        // Both ends are inclusive, so an empty label at the end belongs to it.
        assert!(span_owns_error(owner, &error(span(file, 2, 6))));
        assert!(span_owns_error(owner, &error(span(file, 6, 6))));
        assert!(!span_owns_error(owner, &error(span(file, 5, 7))));
        assert!(!span_owns_error(owner, &error(span(other, 3, 4))));
        assert!(!span_owns_error(owner, &Diagnostic::error("no label")));
        assert!(!span_owns_error(
            owner,
            &Diagnostic::warning("warning").with_primary_span(span(file, 3, 4))
        ));
        // A missing `main` belongs to no function.
        assert!(!span_owns_error(
            owner,
            &error(span(file, 6, 6)).with_code(entry_point::NO_MAIN)
        ));
    }

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        use backseat_ast::lower;
        use backseat_base::SourceMap;

        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The function of the program named `name`.
    fn function(db: &Database, name: &str) -> FunctionId {
        match db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    #[test]
    fn every_edit_commit_rollback_and_the_end_of_the_construction_are_events() {
        // The first block injects and commits, the second injects and rolls back.
        let db = database(
            "comptime { inject(`{ function a() ~> I32 { 1 } }`); }\n\
             comptime { inject(`{ function b() ~> I32 { 1 } }`); inject(`{ }`); }\n\
             function main() ~> I32 { 0 }\n",
        );
        db.program().unwrap();
        // Two injections, a commit, a rollback, the end of each block (decision
        // 0021-reflection, §10) and the end of the construction advance the internal
        // revision; none of them discards a result by itself (decision
        // 0027-dependency-tracking-and-invalidation, §7).
        assert_eq!(db.tracker().events(), 7);
        let module = db.entry_module().unwrap();
        let counters = db.tracker().counters();
        // The injection of `a`; the injection of `b` and its undoing by the rollback.
        assert_eq!(counters.invalidations(&Key::Name(module, "a".into())), 1);
        assert_eq!(counters.invalidations(&Key::Name(module, "b".into())), 2);
        assert_eq!(counters.invalidations(&Key::Name(module, "main".into())), 0);
        // The input revision is unchanged.
        assert_eq!(db.revision(), Revision::INITIAL);
    }

    #[test]
    fn a_query_in_an_inconsistent_state_returns_a_recoverable_result() {
        // After the first injection, `b` calls the undeclared `a`; `probe` is built in this
        // state.
        let db = database(
            "function probe() ~> I32 { 0 }\n\
             comptime {\n\
             \x20   inject(`{ function b() ~> I32 { a() } }`);\n\
             \x20   probe();\n\
             \x20   inject(`{ function a() ~> I32 { 7 } }`);\n\
             }\n\
             function main() ~> I32 { 0 }\n",
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let b = function(&db, "b");
        let probe = function(&db, "probe");
        // Checks are computed per declaration, on first use: building `probe` after the
        // first injection checked `probe`, but not `b`, whose `E0005` (a name that is not
        // found) would fail nothing. The block continued and committed.
        let counters = db.tracker().counters();
        assert_eq!(
            counters.computations(Computed::Check(DeclId::Function(probe), None)),
            1
        );
        assert_eq!(
            counters.computations(Computed::Check(DeclId::Function(b), None)),
            0
        );
        assert_eq!(
            db.block_outcomes().unwrap()[0].result(),
            &crate::BlockResult::Committed
        );
        assert_eq!(*db.own_check_diagnostics(b), []);
    }

    #[test]
    fn a_commit_discards_nothing() {
        // Both blocks need `probe`: the second reuses the BIR that the first built, which
        // its commit did not discard (decision 0027-dependency-tracking-and-invalidation,
        // Examples).
        let db = database(
            "function probe() ~> I32 { 0 }\n\
             comptime { probe(); }\ncomptime { probe(); }\n\
             function main() ~> I32 { 0 }\n",
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let probe = function(&db, "probe");
        let counters = db.tracker().counters();
        assert_eq!(counters.computations(Computed::Bir(probe, None)), 1);
        assert_eq!(counters.discards(Computed::Bir(probe, None)), 0);
    }

    #[test]
    fn revisions_increase() {
        assert!(Revision::INITIAL < Revision::INITIAL.next());
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
