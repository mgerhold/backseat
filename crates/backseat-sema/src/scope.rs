//! Scopes: the functions, extern functions and classes a file declares,
//! the members of its classes, and the parameters and compile-time-only
//! bindings of function bodies with the names they resolve, the contexts of
//! their expressions and the unsafe contexts.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use backseat_ast::{
    Ast, Binding, BindingId, Block, ClassId, ComptimeBlockId, DeclId, Expr, ExprId, FieldId,
    Function, FunctionId, MemberId, ModuleId, NodeId, Param, ParamId, Provenance, Stmt, TypeExpr,
    TypeExprId,
};

use crate::database::{Database, Definition};
use crate::evaluation::EvaluationSite;
use crate::hygiene::Resolution;
use crate::module::AllModules;
use crate::qualified::{Candidate, Qualified};
use crate::tracking::{Key, Record, Tracker};
use crate::ty::Callable;
use crate::walk::{ExprWalk, WalkEvent};

/// The name that denotes the enclosing class inside a class (decision
/// 0020-classes-and-type-values, §5).
pub(crate) const SELF: &str = "Self";

/// The functions, extern functions and classes declared in each module,
/// keyed by name, and the members of each declared class.
///
/// Built in one pass over the declarations of every module, so name
/// resolution does not depend on declaration order. Within a module,
/// functions, extern functions and classes share the namespace (decision
/// 0017-first-output-slice, §6; decision 0020-classes-and-type-values, §1;
/// decision 0025-modules-imports-and-the-scheduler, §7). There is no
/// overloading: the first declaration of a name in source order declares
/// it, and every later declaration with the same name is a duplicate. A
/// declaration without a name (from erroneous source) declares nothing. The
/// imports of a module are part of its namespace too; they are resolved
/// once per revision, from the input (see [`crate::imports`]).
///
/// The members of a class, its fields and static functions, share one
/// member namespace of the class in the same way, in member order (decision
/// 0020-classes-and-type-values, §1). They are not part of the module's
/// namespace: a member is only found through a path.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct FileScope {
    /// The declaring function, extern function or class of each name of
    /// each module.
    by_name: HashMap<ModuleId, HashMap<String, Definition>>,
    /// The declaration of each name of each module: for an intrinsic
    /// declaration of `core`, which denotes a built-in type or an
    /// intrinsic, the declaration as written.
    decls: HashMap<ModuleId, HashMap<String, DeclId>>,
    /// The declaring functions in module-path order, each module's in
    /// source order, without extern functions and the functions of `core`.
    declared: Vec<FunctionId>,
    /// The members of each declared class of a module root.
    members: HashMap<ClassId, Members>,
}

/// The member namespace of one declared class in its state at one point of
/// the construction (decision 0021-reflection, §10).
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Members {
    /// The first member of each name in the state, in member order.
    by_name: HashMap<String, MemberId>,
    /// The fields in the state, in member order, without duplicates: the
    /// fields that the reflection intrinsics count and return.
    fields: Vec<FieldId>,
    /// The first class-level block of the class that has not finished, if
    /// there is one: the written members after it are not in the state.
    pending: Option<ComptimeBlockId>,
    /// Whether the class has written fields after `pending`.
    fields_after: bool,
}

impl FileScope {
    /// Collects the declarations of every module of `ast` and the members of
    /// its classes, each in its state at this point of the construction:
    /// `finished` tells whether a class-level block has finished (decision
    /// 0021-reflection, §10).
    pub(crate) fn build(ast: &Ast, finished: &dyn Fn(ComptimeBlockId) -> bool) -> Self {
        let mut scope = Self::default();
        for (module, decl) in ast.module_decls() {
            if let DeclId::Class(id) = decl {
                scope
                    .members
                    .insert(id, Members::collect(ast, id, finished));
            }
            let Some(name) = ast.decl_name(decl) else {
                continue;
            };
            let definition = match decl {
                DeclId::Function(id) => Definition::Function(id),
                DeclId::ExternFunction(id) => Definition::ExternFunction(id),
                DeclId::Class(id) => Definition::Class(id),
                DeclId::ComptimeBlock(_) => continue,
            };
            // An intrinsic declaration of `core` denotes the built-in type
            // or intrinsic (decision 0033-core-library-and-prelude, §3).
            let definition =
                crate::library::intrinsic_definition(ast, module, decl).unwrap_or(definition);
            let names = scope.by_name.entry(module).or_default();
            if !names.contains_key(name.text()) {
                // `core`'s functions, its transformers, are no functions
                // that the program declares (decision
                // 0033-core-library-and-prelude, §4).
                if let Definition::Function(id) = definition
                    && !crate::library::is_core(ast, module)
                {
                    scope.declared.push(id);
                }
                names.insert(name.text().to_owned(), definition);
                scope
                    .decls
                    .entry(module)
                    .or_default()
                    .insert(name.text().to_owned(), decl);
            }
        }
        // The groups share the namespace of the declarations (decision
        // 0032, §6); a group named like a declaration is the builder's
        // `E0004`, and the declaration keeps the name.
        for module in ast.modules() {
            for (id, group) in ast.precedence_decls(module) {
                scope
                    .by_name
                    .entry(module)
                    .or_default()
                    .entry(group.name().text().to_owned())
                    .or_insert(Definition::Group(id));
            }
        }
        scope
    }

    /// The keys of the name slots, member slots and member lists that differ
    /// between this state and the later state `now` (decision
    /// 0027-dependency-tracking-and-invalidation, §2, §4).
    pub(crate) fn changes(&self, now: &Self) -> Vec<Key> {
        let mut keys = Vec::new();
        let modules: HashSet<ModuleId> = self
            .by_name
            .keys()
            .chain(now.by_name.keys())
            .copied()
            .collect();
        let empty = HashMap::new();
        for module in modules {
            let before = self.by_name.get(&module).unwrap_or(&empty);
            let after = now.by_name.get(&module).unwrap_or(&empty);
            let names: HashSet<&String> = before.keys().chain(after.keys()).collect();
            for name in names {
                if before.get(name) != after.get(name) {
                    keys.push(Key::Name(module, name.as_str().into()));
                }
            }
        }
        let classes: HashSet<ClassId> = self
            .members
            .keys()
            .chain(now.members.keys())
            .copied()
            .collect();
        let none = Members::default();
        for class in classes {
            let before = self.members.get(&class).unwrap_or(&none);
            let after = now.members.get(&class).unwrap_or(&none);
            if before == after {
                continue;
            }
            let names: HashSet<&String> =
                before.by_name.keys().chain(after.by_name.keys()).collect();
            for name in names {
                if before.by_name.get(name) != after.by_name.get(name) {
                    keys.push(Key::Member(class, name.as_str().into()));
                }
            }
            keys.push(Key::Members(class));
        }
        keys
    }

    /// The function, extern function or class of the module `module` that
    /// declares `name`, if any.
    pub(crate) fn declaration(&self, module: ModuleId, name: &str) -> Option<Definition> {
        self.by_name.get(&module)?.get(name).cloned()
    }

    /// The declaration of the module `module` that declares `name`, if any,
    /// as written: also an intrinsic declaration of `core`.
    pub(crate) fn declaration_decl(&self, module: ModuleId, name: &str) -> Option<DeclId> {
        self.decls.get(&module)?.get(name).copied()
    }

    /// The declaring functions in module-path order.
    pub(crate) fn declared(&self) -> &[FunctionId] {
        &self.declared
    }

    /// The first member named `name` of the class `class` in its state, if
    /// any.
    pub(crate) fn member(&self, class: ClassId, name: &str) -> Option<MemberId> {
        self.members.get(&class)?.by_name.get(name).copied()
    }

    /// The static function named `name` of the class `class`, if the first
    /// member with that name is one.
    pub(crate) fn static_function(&self, class: ClassId, name: &str) -> Option<FunctionId> {
        match self.member(class, name)? {
            MemberId::Function(function) => Some(function),
            MemberId::Field(_) | MemberId::ComptimeBlock(_) => None,
        }
    }

    /// The fields of the class `class` in its state, in member order; none
    /// for a type that is not a declared class of the file root.
    pub(crate) fn fields(&self, class: ClassId) -> &[FieldId] {
        self.members
            .get(&class)
            .map_or(&[], |members| members.fields.as_slice())
    }

    /// The first class-level block of the class `class` that has not
    /// finished, if there is one.
    pub(crate) fn pending_block(&self, class: ClassId) -> Option<ComptimeBlockId> {
        self.members.get(&class).and_then(|members| members.pending)
    }

    /// The first class-level block of the class `class` that has not
    /// finished, if the class has written fields after it, which are not
    /// introduced yet.
    pub(crate) fn fields_pending_on(&self, class: ClassId) -> Option<ComptimeBlockId> {
        self.members
            .get(&class)
            .filter(|members| members.fields_after)
            .and_then(|members| members.pending)
    }
}

impl Members {
    /// Collects the member namespace of the class `class` of `ast` in its
    /// state: its written members up to its first block that has not
    /// finished, and its injected members; a member whose name an earlier
    /// member in the state has is a duplicate and not part of it (decision
    /// 0021-reflection, §10, §12).
    fn collect(ast: &Ast, class: ClassId, finished: &dyn Fn(ComptimeBlockId) -> bool) -> Self {
        let mut members = Self::default();
        let Some(node) = ast.class(class) else {
            return members;
        };
        for &member in node.members() {
            let written = ast
                .provenance(NodeId::from(member))
                .and_then(Provenance::injection)
                .is_none();
            let name = match member {
                MemberId::Field(field) => ast.field(field).and_then(backseat_ast::Field::name),
                MemberId::Function(function) => ast.function(function).and_then(Function::name),
                MemberId::ComptimeBlock(block) => {
                    if members.pending.is_none() && !finished(block) {
                        members.pending = Some(block);
                    }
                    None
                }
            };
            if written && members.pending.is_some() {
                if let MemberId::Field(_) = member {
                    members.fields_after = true;
                }
                continue;
            }
            let Some(name) = name else {
                continue;
            };
            if members.by_name.contains_key(name.text()) {
                continue;
            }
            members.by_name.insert(name.text().to_owned(), member);
            if let MemberId::Field(field) = member {
                members.fields.push(field);
            }
        }
        members
    }
}

/// The compile-time blocks of `ast` in the order of the construction walk
/// (decision 0021-reflection, §9): the blocks of the file root and the
/// class-level blocks of its declared classes, in source order.
pub(crate) fn all_blocks(ast: &Ast) -> Vec<ComptimeBlockId> {
    let mut blocks = Vec::new();
    for decl in ast.all_decls() {
        match decl {
            DeclId::ComptimeBlock(block) => blocks.push(block),
            DeclId::Class(class) => blocks.extend(class_blocks(ast, class)),
            DeclId::Function(_) | DeclId::ExternFunction(_) => {}
        }
    }
    blocks
}

/// The class-level blocks of the declared class `class` of `ast`, in member
/// order.
pub(crate) fn class_blocks(ast: &Ast, class: ClassId) -> Vec<ComptimeBlockId> {
    ast.class(class)
        .filter(|class| !class.is_anonymous())
        .map_or_else(Vec::new, |class| {
            class
                .members()
                .iter()
                .filter_map(|&member| match member {
                    MemberId::ComptimeBlock(block) => Some(block),
                    MemberId::Field(_) | MemberId::Function(_) => None,
                })
                .collect()
        })
}

/// The declared class whose class-level block `block` is, or `None` for a
/// block of the file root.
pub(crate) fn block_class(ast: &Ast, block: ComptimeBlockId) -> Option<ClassId> {
    let NodeId::Class(class) = ast.parent(block)? else {
        return None;
    };
    Some(class)
}

/// The functions of the program `ast` with a body, in the order of the
/// program table (decision 0020-classes-and-type-values, §4): the functions
/// of the file root in source order, with the static functions of each
/// declared class at the class's position, in member order.
pub(crate) fn program_functions(ast: &Ast) -> Vec<FunctionId> {
    let mut functions = Vec::new();
    for (module, decl) in ast.module_decls() {
        match decl {
            // The intrinsic functions of `core` have no body to check
            // (decision 0033-core-library-and-prelude, §3).
            DeclId::Function(_)
                if crate::library::intrinsic_definition(ast, module, decl).is_some() => {}
            DeclId::Function(id) => functions.push(id),
            DeclId::Class(id) => functions.extend(static_functions(ast, id)),
            DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => {}
        }
    }
    functions
}

/// The static functions of the declared class `class` of `ast`, in member
/// order; none for an anonymous class.
pub(crate) fn static_functions(ast: &Ast, class: ClassId) -> Vec<FunctionId> {
    ast.class(class)
        .filter(|class| !class.is_anonymous())
        .map_or_else(Vec::new, |class| {
            class
                .members()
                .iter()
                .filter_map(|&member| match member {
                    MemberId::Function(function) => Some(function),
                    MemberId::Field(_) | MemberId::ComptimeBlock(_) => None,
                })
                .collect()
        })
}

/// The type positions of the fields of the declared class `class` of
/// `ast`, in member order, each with its field.
pub(crate) fn field_types(ast: &Ast, class: ClassId) -> Vec<(FieldId, TypeExprId)> {
    ast.class(class)
        .filter(|class| !class.is_anonymous())
        .map_or_else(Vec::new, |class| {
            class
                .members()
                .iter()
                .filter_map(|&member| match member {
                    MemberId::Field(field) => Some((field, ast.field(field)?.ty())),
                    MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
                })
                .collect()
        })
}

/// The type positions of the members of the anonymous class `class` of
/// `ast`, in member order, each with its member: the type of a field, the
/// parameter types and then the return type of a static function (decision
/// 0022-factories-and-identity, §3). None for a declared class.
pub(crate) fn member_type_positions(ast: &Ast, class: ClassId) -> Vec<(MemberId, TypeExprId)> {
    let Some(node) = ast.class(class).filter(|class| class.is_anonymous()) else {
        return Vec::new();
    };
    let mut positions = Vec::new();
    for &member in node.members() {
        match member {
            MemberId::Field(field) => {
                if let Some(field) = ast.field(field) {
                    positions.push((member, field.ty()));
                }
            }
            MemberId::Function(function) => positions.extend(
                header_types(ast, Callable::Function(function))
                    .into_iter()
                    .map(|type_expr| (member, type_expr)),
            ),
            MemberId::ComptimeBlock(_) => {}
        }
    }
    positions
}

/// The static functions of the anonymous class `class` of `ast`, in member
/// order; none for a declared class.
pub(crate) fn anonymous_functions(ast: &Ast, class: ClassId) -> Vec<FunctionId> {
    ast.class(class)
        .filter(|class| class.is_anonymous())
        .map_or_else(Vec::new, |class| {
            class
                .members()
                .iter()
                .filter_map(|&member| match member {
                    MemberId::Function(function) => Some(function),
                    MemberId::Field(_) | MemberId::ComptimeBlock(_) => None,
                })
                .collect()
        })
}

/// The anonymous class expression whose static function `function` is, or
/// `None` for another function.
pub(crate) fn anonymous_class_of(ast: &Ast, function: FunctionId) -> Option<ClassId> {
    let NodeId::Class(class) = ast.parent(function)? else {
        return None;
    };
    ast.class(class)
        .is_some_and(backseat_ast::Class::is_anonymous)
        .then_some(class)
}

/// The declaration of the program whose code contains the node `node`: a
/// function or compile-time block of the file root, or the static function,
/// compile-time block or else the declared class itself for a node in a
/// declared class. A node of an anonymous class belongs to the declaration
/// around the class expression.
pub(crate) fn outermost_decl(ast: &Ast, node: impl Into<NodeId>) -> Option<DeclId> {
    let mut chain = Vec::new();
    let mut current = Some(node.into());
    while let Some(node) = current {
        match node {
            NodeId::Function(function) => chain.push(DeclId::Function(function)),
            NodeId::ComptimeBlock(block) => chain.push(DeclId::ComptimeBlock(block)),
            NodeId::Class(class) => chain.push(DeclId::Class(class)),
            NodeId::Module(_)
            | NodeId::Import(_)
            | NodeId::Init(_)
            | NodeId::ExternFunction(_)
            | NodeId::Field(_)
            | NodeId::Attribute(_)
            | NodeId::ParamList(_)
            | NodeId::Param(_)
            | NodeId::TypeExpr(_)
            | NodeId::Block(_)
            | NodeId::Expr(_)
            | NodeId::Stmt(_)
            | NodeId::Binding(_) => {}
        }
        current = ast.parent(node);
    }
    let outermost = chain.pop()?;
    match (outermost, chain.last()) {
        (DeclId::Class(_), Some(&member @ (DeclId::Function(_) | DeclId::ComptimeBlock(_)))) => {
            Some(member)
        }
        _ => Some(outermost),
    }
}

/// What `Self` denotes at the node `node` of `ast` if the innermost class
/// around it is an anonymous class expression: the type it creates
/// (decision 0022-factories-and-identity, §4).
pub(crate) fn anonymous_self(ast: &Ast, node: impl Into<NodeId>) -> Option<ClassId> {
    let mut current = node.into();
    loop {
        if let NodeId::Class(class) = current {
            return ast
                .class(class)
                .filter(|class| class.is_anonymous())
                .map(|_| class);
        }
        current = ast.parent(current)?;
    }
}

/// The declared class whose static function `function` is, or `None` for a
/// function of the file root.
pub(crate) fn class_of(ast: &Ast, function: FunctionId) -> Option<ClassId> {
    let NodeId::Class(class) = ast.parent(function)? else {
        return None;
    };
    ast.class(class)
        .is_some_and(|class| !class.is_anonymous())
        .then_some(class)
}

/// The declared class that encloses the node `node` of `ast`, which `Self`
/// denotes there (decision 0020-classes-and-type-values, §5), or `None`
/// outside every class. Inside an anonymous class, `Self` denotes the type
/// being created ([`anonymous_self`]), not a declared class.
pub(crate) fn enclosing_class(ast: &Ast, node: impl Into<NodeId>) -> Option<ClassId> {
    let mut current = node.into();
    loop {
        if let NodeId::Class(class) = current {
            return ast
                .class(class)
                .filter(|class| !class.is_anonymous())
                .map(|_| class);
        }
        current = ast.parent(current)?;
    }
}

/// Whether the path `path` of `ast` is the callee of a call.
pub(crate) fn is_called(ast: &Ast, path: ExprId) -> bool {
    matches!(
        ast.parent(path),
        Some(NodeId::Expr(call))
            if matches!(ast.expr(call), Some(Expr::Call { callee, .. }) if *callee == path)
    )
}

/// What an expression belongs to: the body of a function, the body of a
/// compile-time block, or a type position that is not a single name
/// (decision 0020-classes-and-type-values, §7). Expressions are
/// type-checked per owner.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Owner {
    /// The body of a function.
    Function(FunctionId),
    /// The body of a compile-time block.
    Block(ComptimeBlockId),
    /// A type position that is not a single name: a call, a path or an
    /// anonymous class expression ([`TypeExpr::Expr`]). It is a parameter
    /// type or the return type of a function, a static function or an
    /// extern function, the type of a field of a declared class, or the left
    /// side of a path (decision 0020-classes-and-type-values, §7, §8).
    TypePosition(TypeExprId),
}

/// The type positions of the header of `callable` in `ast`, in source
/// order: the parameter types, then the return type.
pub(crate) fn header_types(ast: &Ast, callable: Callable) -> Vec<TypeExprId> {
    let (params, return_type) = match callable {
        Callable::Function(function) | Callable::Created(function, _) => {
            match ast.function(function) {
                Some(function) => (function.params(), function.return_type()),
                None => return Vec::new(),
            }
        }
        Callable::Extern(function) => match ast.extern_function(function) {
            Some(function) => (function.params(), function.return_type()),
            None => return Vec::new(),
        },
    };
    ast.params(params)
        .iter()
        .filter_map(|&param| ast.param(param).map(Param::ty))
        .chain([return_type])
        .collect()
}

/// The expression of the type position `type_expr` of `ast` if it is not a
/// single name ([`TypeExpr::Expr`]).
pub(crate) fn type_position_expr(ast: &Ast, type_expr: TypeExprId) -> Option<ExprId> {
    match ast.type_expr(type_expr)? {
        TypeExpr::Expr(expr) => Some(*expr),
        TypeExpr::Name(_) | TypeExpr::Error => None,
    }
}

/// The expression of the type position `type_expr` of `ast` if the type
/// position is an evaluation site: an expression that contains a call
/// (decision 0020-classes-and-type-values, §7) or an anonymous class
/// expression, which creates a type when it is evaluated (decision
/// 0022-factories-and-identity, §2). A path that is not called contains
/// neither.
pub(crate) fn site_expr(ast: &Ast, type_expr: TypeExprId) -> Option<ExprId> {
    let expr = type_position_expr(ast, type_expr)?;
    ExprWalk::new(ast, expr)
        .any(|event| {
            matches!(event, WalkEvent::Enter(id)
                if matches!(ast.expr(id), Some(Expr::Call { .. } | Expr::Class(_))))
        })
        .then_some(expr)
}

/// Whether an expression of a body is evaluated at runtime or at compile
/// time (decision 0009-compile-time-expressions, §5).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Context {
    /// A runtime context: the expressions of expression statements and the
    /// tail expression of a function body, with their subexpressions outside
    /// every `comptime` expression.
    Runtime,
    /// A compile-time context: the operand of a `comptime` expression, the
    /// initializer of a `comptime let`, the body of a compile-time block
    /// (decision 0013-compile-time-blocks, §1) or a type position of a
    /// header (decision 0020-classes-and-type-values, §7), with all their
    /// subexpressions.
    CompileTime,
}

/// The name resolution of all function bodies and compile-time blocks of a
/// file: what each name expression denotes, the context of each expression
/// and the initializer of each binding.
///
/// Built in one walk per body, in source order (decision
/// 0009-compile-time-expressions, §6, extended by decision
/// 0017-first-output-slice, §2): the parameters of a function are visible in
/// its whole body, and a `comptime let` introduces its binding after its own
/// initializer, for the following statements and the tail expression. The
/// expressions of expression statements and the tail expression are runtime
/// contexts. A name is looked up first as `Self` inside a class (decision
/// 0020-classes-and-type-values, §5), then among the bindings in scope, the
/// most recent first, then among the parameters, then in the file's
/// namespace ([`Database::lookup`]). A binding or parameter without a name
/// (from erroneous source) introduces nothing, but its initializer is still
/// resolved; of two parameters with the same name (`E0004`), the first one
/// is found. The body of a compile-time block is resolved the same way, but
/// every expression of it is in a compile-time context; it has neither
/// parameters nor bindings, since the parser rejects bindings there. The
/// static functions of the declared classes are resolved like the functions
/// of the file root, with `Self` in scope; a plain name does not find the
/// members of the class (§4).
///
/// The contents of an unsafe block, the expressions of its statements and
/// its tail with all their subexpressions, are in an unsafe context
/// (decision 0017-first-output-slice, §4). The rule is lexical: the context
/// does not extend into called functions, and a compile-time block is
/// none. An unsafe block inherits the context of its position and the names
/// in scope there; it introduces no names.
///
/// The expressions of the type positions that are not single names are
/// resolved too, each as an owner of its own, in a compile-time context:
/// those of the headers of functions, static functions and extern
/// functions and of the fields of declared classes with nothing but the
/// file's namespace (and `Self`) in scope, since the parameters of a
/// function are not visible in its own header (decision 0019-milestone-3b-plan,
/// §4); and the left side of each path with the names in scope at the path
/// (decision 0020-classes-and-type-values, §8). A left side that is a single
/// name is resolved the same way ([`type_name`](Self::type_name)).
#[derive(Default, Debug)]
pub(crate) struct BodyScopes {
    /// The dependency tracker that the accessors of the resolved names
    /// record their reads with, while the program is constructed.
    tracker: Option<Rc<Tracker>>,
    /// The keys that the resolution of each name expression, path and
    /// module-qualified path read (decision
    /// 0027-dependency-tracking-and-invalidation, §3).
    expr_records: HashMap<ExprId, Record>,
    /// The keys that the resolution of each single-name left side of a path
    /// and member type position read.
    type_records: HashMap<TypeExprId, Record>,
    /// The owner of every expression of every body and type position.
    owners: HashMap<ExprId, Owner>,
    /// The root expression of every expression: the initializer or the
    /// expression of a statement, the tail expression of a body, or the
    /// expression of a type position. Types are inferred per root.
    roots: HashMap<ExprId, ExprId>,
    /// Every owner with expressions, in the order they were resolved: the
    /// declarations in source order, each function with its header type
    /// positions before its body and each class with its members in member
    /// order, then the compile-time blocks; the left sides of the paths of
    /// an owner follow it.
    owner_list: Vec<Owner>,
    /// What each name expression with a declared name denotes, also a
    /// type. Undeclared names are not included.
    names: HashMap<ExprId, Definition>,
    /// What the left side of each path denotes if it is a single name with
    /// a declared name.
    type_names: HashMap<TypeExprId, Definition>,
    /// The left side of each path with its path.
    lefts: HashMap<TypeExprId, Left>,
    /// The declared class that encloses each owner inside a class.
    classes: HashMap<Owner, ClassId>,
    /// The context of every expression of every body.
    contexts: HashMap<ExprId, Context>,
    /// The initializer of every binding of every body.
    initializers: HashMap<BindingId, ExprId>,
    /// For each name that denotes a parameter in a compile-time context
    /// (`E0054`), the node whose `comptime` starts the context: the
    /// `comptime let` statement whose initializer contains it, or else the
    /// outermost `comptime` expression around it, or the path whose left
    /// side contains it. A `comptime` nested in the initializer (`E0037`)
    /// does not start the context.
    compile_time_starts: HashMap<ExprId, NodeId>,
    /// The expressions in an unsafe context (decision
    /// 0017-first-output-slice, §4): those inside an unsafe block, nested
    /// ones included.
    unsafe_exprs: HashSet<ExprId>,
    /// What the single-name member type positions of the anonymous classes
    /// denote, looked up in the scope of their class expression (decision
    /// 0022-factories-and-identity, §4); `None` for an undeclared name.
    member_names: HashMap<TypeExprId, Option<Definition>>,
    /// The static functions of anonymous classes whose bodies are resolved
    /// after the declarations, in the order their class expressions were
    /// reached.
    pending_functions: Vec<FunctionId>,
    /// For each static function of an anonymous class, the parameters and
    /// bindings of the enclosing code that its body cannot see, by name
    /// (decision 0022-factories-and-identity, §4).
    hidden: HashMap<FunctionId, HashMap<String, Definition>>,
    /// The anonymous class expressions in the order they were reached.
    anonymous_classes: Vec<ClassId>,
    /// What each path of the module part of a module-qualified path denotes
    /// (decision 0025-modules-imports-and-the-scheduler, §7); a path that
    /// denotes a declaration is in `names` as well.
    qualified: HashMap<ExprId, Qualified>,
    /// The resolution of each marked path of each token-sequence literal,
    /// by the literal and the index of the marked path (decision
    /// 0035-hygiene-bound-names, §3).
    marked: HashMap<(ExprId, usize), Resolution>,
    /// The keys that the resolution of each marked path read (§10).
    marked_records: HashMap<(ExprId, usize), Record>,
}

/// The left side of a path (decision 0020-classes-and-type-values, §8): a
/// type position in a compile-time context.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Left {
    /// The path.
    pub(crate) path: ExprId,
    /// The owner of the path.
    pub(crate) parent: Owner,
    /// The node whose `comptime` starts the compile-time context of the
    /// left side: the `comptime let` statement or the `comptime` expression
    /// around the path, or else the path itself.
    pub(crate) start: NodeId,
    /// The evaluation that evaluates the left side, if it contains a call,
    /// as a nested evaluation without a unit of its own (owner preference 2
    /// on #333), or `None` if the left side is a site of its own: a left
    /// side in a runtime context of a function body.
    pub(crate) anchor: Option<Anchor>,
}

/// The evaluation that a left side of a path inside a compile-time context
/// belongs to: an evaluation site, or the run of a compile-time block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Anchor {
    /// An evaluation site: a transfer, a binding or a type position.
    Site(EvaluationSite),
    /// The run of a compile-time block.
    Block(ComptimeBlockId),
}

/// One root expression to resolve: the expression, its owner, its context
/// and the node whose `comptime` starts a compile-time context.
type Pending = (ExprId, Owner, Context, Option<NodeId>);

impl BodyScopes {
    /// Resolves the names of all function bodies, static functions, field
    /// types and compile-time blocks of the database's input.
    ///
    /// The module of each name is found through the memo of the database
    /// ([`Database::module_of_node`]), in time linear in the size of the
    /// program (#422).
    pub(crate) fn build(db: &Database) -> Self {
        let ast = db.program_now();
        let mut scopes = Self::default();
        if db.tracker().is_active() {
            scopes.tracker = Some(db.tracker_handle());
        }
        for decl in ast.all_decls() {
            match decl {
                DeclId::Function(id) => scopes.function(db, id, None),
                DeclId::ExternFunction(id) => {
                    scopes.header(db, Callable::Extern(id), None);
                }
                DeclId::Class(class) => {
                    let Some(node) = ast.class(class).filter(|class| !class.is_anonymous()) else {
                        continue;
                    };
                    for &member in node.members() {
                        match member {
                            MemberId::Field(field) => {
                                if let Some(field) = ast.field(field) {
                                    scopes.type_position(db, field.ty(), Some(class));
                                }
                            }
                            MemberId::Function(function) => {
                                scopes.function(db, function, Some(class));
                            }
                            // A class-level block, with `Self` in scope.
                            MemberId::ComptimeBlock(block) => {
                                scopes.block(db, block, Some(class));
                            }
                        }
                    }
                }
                DeclId::ComptimeBlock(_) => {}
            }
        }
        for (id, _) in ast.all_comptime_blocks() {
            scopes.block(db, id, None);
        }
        // The bodies of the static functions of anonymous classes, with
        // those found in them; each class expression is reached once.
        let mut next = 0;
        while let Some(&function) = scopes.pending_functions.get(next) {
            next = next.saturating_add(1);
            scopes.anonymous_function(db, function);
        }
        scopes
    }

    /// Resolves the names of the body of the static function `function` of
    /// an anonymous class like the body of a function of the file root,
    /// with `Self` in scope (decision 0022-factories-and-identity, §4); its
    /// header is resolved with its class expression.
    fn anonymous_function(&mut self, db: &Database, function: FunctionId) {
        let ast = db.program_now();
        let Some(node) = ast.function(function) else {
            return;
        };
        if let Some(block) = ast.block(node.body()) {
            let params = params(ast, node);
            let owner = Owner::Function(function);
            self.owner_list.push(owner);
            self.body(db, block, (owner, None), Context::Runtime, &params);
        }
    }

    /// Resolves the names of the body of the compile-time block `id`, a
    /// class-level block of `class` if it is given.
    fn block(&mut self, db: &Database, id: ComptimeBlockId, class: Option<ClassId>) {
        let ast = db.program_now();
        let Some(block) = ast
            .comptime_block(id)
            .and_then(|comptime| ast.block(comptime.body()))
        else {
            return;
        };
        let owner = Owner::Block(id);
        self.owner_list.push(owner);
        if let Some(class) = class {
            self.classes.insert(owner, class);
        }
        self.body(
            db,
            block,
            (owner, class),
            Context::CompileTime,
            &HashMap::new(),
        );
    }

    /// Resolves the names of the header and the body of the function
    /// `function`, a static function of `class` if it is given.
    fn function(&mut self, db: &Database, function: FunctionId, class: Option<ClassId>) {
        let ast = db.program_now();
        self.header(db, Callable::Function(function), class);
        let Some(node) = ast.function(function) else {
            return;
        };
        if let Some(block) = ast.block(node.body()) {
            let params = params(ast, node);
            let owner = Owner::Function(function);
            self.owner_list.push(owner);
            if let Some(class) = class {
                self.classes.insert(owner, class);
            }
            self.body(db, block, (owner, class), Context::Runtime, &params);
        }
    }

    /// Resolves the names of the type positions of the header of
    /// `callable` that are not single names, each in a compile-time context
    /// with nothing but the file's namespace and the `Self` of `class` in
    /// scope.
    fn header(&mut self, db: &Database, callable: Callable, class: Option<ClassId>) {
        for type_expr in header_types(db.program_now(), callable) {
            self.type_position(db, type_expr, class);
        }
    }

    /// Resolves the names of the type position `type_expr` of a header or a
    /// field if it is not a single name, in a compile-time context with
    /// nothing but the file's namespace and the `Self` of `class` in scope.
    fn type_position(&mut self, db: &Database, type_expr: TypeExprId, class: Option<ClassId>) {
        let Some(expr) = type_position_expr(db.program_now(), type_expr) else {
            return;
        };
        let bindings = HashMap::new();
        let params = HashMap::new();
        let scope = Scope {
            this: class,
            bindings: &bindings,
            params: &params,
        };
        let owner = Owner::TypePosition(type_expr);
        self.owner_list.push(owner);
        if let Some(class) = class {
            self.classes.insert(owner, class);
        }
        self.walk(db, (expr, owner, Context::CompileTime, None), &scope);
    }

    /// Resolves the names of the body `block` of `owner`, inside the class
    /// `class` if it is given, whose expression statements and tail
    /// expression are in the context `context`: a runtime context in a
    /// function body (decision 0013-compile-time-blocks, §3), a
    /// compile-time context in a compile-time block (§1). `params` are the
    /// parameters of the function, by name.
    fn body(
        &mut self,
        db: &Database,
        block: &Block,
        (owner, class): (Owner, Option<ClassId>),
        context: Context,
        params: &HashMap<&str, ParamId>,
    ) {
        let ast = db.program_now();
        // The bindings in scope, by name. Bindings only accumulate in a
        // body, so a later binding replacing an earlier one of the same name
        // is exactly "the most recent first".
        let mut bindings: HashMap<&str, BindingId> = HashMap::new();
        for &statement in block.statements() {
            match ast.stmt(statement) {
                Some(Stmt::ComptimeLet {
                    binding,
                    initializer,
                }) => {
                    let scope = Scope {
                        this: class,
                        bindings: &bindings,
                        params,
                    };
                    self.walk(
                        db,
                        (
                            *initializer,
                            owner,
                            Context::CompileTime,
                            Some(statement.into()),
                        ),
                        &scope,
                    );
                    self.initializers.insert(*binding, *initializer);
                    if let Some(name) = ast.binding(*binding).and_then(Binding::name) {
                        bindings.insert(name.text(), *binding);
                    }
                }
                Some(Stmt::Expr { expr }) => {
                    let scope = Scope {
                        this: class,
                        bindings: &bindings,
                        params,
                    };
                    self.walk(db, (*expr, owner, context, None), &scope);
                }
                None => {}
            }
        }
        if let Some(tail) = block.tail() {
            let scope = Scope {
                this: class,
                bindings: &bindings,
                params,
            };
            self.walk(db, (tail, owner, context, None), &scope);
        }
    }

    /// Resolves the module part of the chain of paths whose outermost path
    /// is `path` (decision 0025-modules-imports-and-the-scheduler, §7), once:
    /// the outermost path of a chain is reached first.
    fn qualify(&mut self, db: &Database, path: ExprId, scope: &Scope<'_, '_>) {
        if self.qualified.contains_key(&path) {
            return;
        }
        let own = db.module_of_node(path);
        let (chain, record) = self.recording(db, || {
            crate::qualified::resolve(db, path, own, &|name, at| scope.candidate(db, name, at))
        });
        if let Some(record) = &record {
            self.expr_records.insert(path, record.clone());
        }
        let Some(chain) = chain else {
            return;
        };
        for (path, qualified) in chain {
            if let Some(record) = &record {
                self.expr_records.insert(path, record.clone());
            }
            if let Qualified::Decl(definition) = &qualified {
                self.names.insert(path, definition.clone());
            }
            self.qualified.insert(path, qualified);
        }
    }

    /// Resolves the marked paths `marked` of the literal `literal` in
    /// `scope`, each with the dependency record of its resolution (decision
    /// 0035-hygiene-bound-names, §3, §10).
    fn resolve_marked(
        &mut self,
        db: &Database,
        scope: &Scope<'_, '_>,
        literal: ExprId,
        marked: &[backseat_ast::MarkedPath],
    ) {
        for (index, path) in marked.iter().enumerate() {
            let (resolution, record) = self.recording(db, || {
                crate::hygiene::resolve(
                    db,
                    literal,
                    path,
                    &|name, at| scope.resolve(db, name, at),
                    &|name, at| scope.candidate(db, name, at),
                )
            });
            if let Some(record) = record {
                self.marked_records.insert((literal, index), record);
            }
            self.marked.insert((literal, index), resolution);
        }
    }

    /// Resolves the names of the root expression `root` of `owner` in the
    /// context `context` with the names of `scope` in scope, and records the
    /// owner, the root and the context of it and its subexpressions. `start`
    /// is the node whose `comptime` starts the context if it is a
    /// compile-time context of a function body: the `comptime let` statement
    /// of an initializer, which also starts the context of every `comptime`
    /// nested in it, or the path whose left side is resolved.
    ///
    /// The operand of a `comptime` expression is a compile-time context, so
    /// the walk tracks the outermost `comptime` expression it is inside of
    /// from its `Enter` to its `Exit` event; a nested `comptime` (reported
    /// by the parser) stays in the compile-time context. The left side of a
    /// path is a type position in a compile-time context: a single name is
    /// resolved in place, and an expression is resolved afterwards as an
    /// owner of its own, with the same names in scope. The [`ExprWalk`] does
    /// not recurse and the left sides wait in a work list, so deeply nested
    /// expressions cannot overflow the call stack.
    fn walk(&mut self, db: &Database, root: Pending, scope: &Scope<'_, '_>) {
        let ast = db.program_now();
        let mut work = vec![root];
        while let Some((root, owner, context, start)) = work.pop() {
            // The outermost `comptime` expression that the walk is inside of.
            let mut outermost_comptime = None;
            // The number of unsafe blocks that the walk is inside of.
            let mut unsafe_depth: usize = 0;
            for event in ExprWalk::new(ast, root) {
                let id = match event {
                    WalkEvent::Enter(id) => id,
                    WalkEvent::Exit(id) => {
                        if outermost_comptime == Some(id) {
                            outermost_comptime = None;
                        }
                        if let Some(Expr::Unsafe { .. }) = ast.expr(id) {
                            unsafe_depth = unsafe_depth.saturating_sub(1);
                        }
                        continue;
                    }
                };
                let context = if outermost_comptime.is_some() {
                    Context::CompileTime
                } else {
                    context
                };
                self.contexts.insert(id, context);
                self.owners.insert(id, owner);
                self.roots.insert(id, root);
                if unsafe_depth > 0 {
                    self.unsafe_exprs.insert(id);
                }
                let start = start.or_else(|| outermost_comptime.map(NodeId::from));
                match ast.expr(id) {
                    Some(Expr::Name(name)) => self.resolve_name(db, scope, name, id, start),
                    Some(Expr::Comptime { .. }) => {
                        outermost_comptime.get_or_insert(id);
                    }
                    Some(Expr::Unsafe { .. }) => unsafe_depth = unsafe_depth.saturating_add(1),
                    Some(Expr::Path { left, .. }) => {
                        self.qualify(db, id, scope);
                        let anchor = self.anchor(owner, context, start);
                        let start = start.unwrap_or_else(|| id.into());
                        self.lefts.insert(
                            *left,
                            Left {
                                path: id,
                                parent: owner,
                                start,
                                anchor,
                            },
                        );
                        match ast.type_expr(*left) {
                            Some(TypeExpr::Name(name)) => {
                                if let Some(definition) =
                                    self.resolve_type_name(db, scope, name, *left)
                                {
                                    self.type_names.insert(*left, definition);
                                }
                            }
                            Some(TypeExpr::Expr(expr)) => {
                                let left_owner = Owner::TypePosition(*left);
                                self.owner_list.push(left_owner);
                                if let Some(class) = scope.this {
                                    self.classes.insert(left_owner, class);
                                }
                                work.push((*expr, left_owner, Context::CompileTime, Some(start)));
                            }
                            Some(TypeExpr::Error) | None => {}
                        }
                    }
                    // The single-name member type positions are resolved in
                    // the scope of the class expression; the expressions of
                    // the others are its children. The bodies of its static
                    // functions are resolved later, without the names of
                    // this scope (decision 0022-factories-and-identity, §4).
                    Some(Expr::Class(class)) => {
                        self.anonymous_classes.push(*class);
                        for (_, type_expr) in member_type_positions(ast, *class) {
                            if let Some(TypeExpr::Name(name)) = ast.type_expr(type_expr) {
                                let definition = self.resolve_type_name(db, scope, name, type_expr);
                                self.member_names.insert(type_expr, definition);
                            }
                        }
                        for function in anonymous_functions(ast, *class) {
                            self.hidden.insert(function, scope.visible());
                            self.pending_functions.push(function);
                        }
                    }
                    // The marked paths of a literal are resolved as the
                    // same names written at the literal's position
                    // (decision 0035-hygiene-bound-names, §3).
                    Some(Expr::TokenSequence(tokens)) => {
                        self.resolve_marked(db, scope, id, tokens.marked_paths());
                    }
                    Some(
                        Expr::Call { .. }
                        | Expr::IntLiteral(_)
                        | Expr::Unit
                        | Expr::Group { .. }
                        | Expr::Operator { .. }
                        | Expr::Error,
                    )
                    | None => {}
                }
            }
        }
    }

    /// The evaluation that evaluates the left side of a path of `owner` in
    /// the context `context` whose compile-time context `start` starts, or
    /// `None` if the left side is a site of its own (see [`Left::anchor`]).
    fn anchor(&self, owner: Owner, context: Context, start: Option<NodeId>) -> Option<Anchor> {
        match owner {
            Owner::Function(_) => match (context, start) {
                (Context::CompileTime, Some(NodeId::Stmt(statement))) => {
                    Some(Anchor::Site(EvaluationSite::Binding(statement)))
                }
                (Context::CompileTime, Some(NodeId::Expr(transfer))) => {
                    Some(Anchor::Site(EvaluationSite::Transfer(transfer)))
                }
                (Context::Runtime | Context::CompileTime, _) => None,
            },
            Owner::Block(block) => Some(Anchor::Block(block)),
            Owner::TypePosition(type_expr) => Some(
                self.lefts
                    .get(&type_expr)
                    .and_then(|left| left.anchor)
                    .unwrap_or(Anchor::Site(EvaluationSite::Type(type_expr))),
            ),
        }
    }

    /// The owner of the expression `expr`, or `None` if it is not part of a
    /// body or a type position.
    pub(crate) fn owner(&self, expr: ExprId) -> Option<Owner> {
        self.owners.get(&expr).copied()
    }

    /// The root expression of the expression `expr`, or `None` if it is not
    /// part of a body or a type position.
    pub(crate) fn root(&self, expr: ExprId) -> Option<ExprId> {
        self.roots.get(&expr).copied()
    }

    /// Every root expression, each once, in no particular order.
    pub(crate) fn all_roots(&self) -> impl Iterator<Item = ExprId> {
        self.roots
            .values()
            .copied()
            .collect::<HashSet<ExprId>>()
            .into_iter()
    }

    /// Every owner with expressions, in the order they were resolved.
    pub(crate) fn owners(&self) -> &[Owner] {
        &self.owner_list
    }

    /// What the name expression `expr` of a body denotes, or `None` if the
    /// name is not declared or `expr` is not a name expression of a body.
    ///
    /// The innermost computation reads the keys that the resolution of the
    /// name read, also when it found nothing.
    pub(crate) fn name(&self, expr: ExprId) -> Option<&Definition> {
        self.read_expr(expr);
        self.names.get(&expr)
    }

    /// Resolves the name expression `id`, `name`, in `scope`, and keeps the
    /// keys it read for its readers; `start` is the start of the
    /// compile-time context that a parameter's use is inside of, if any.
    fn resolve_name(
        &mut self,
        db: &Database,
        scope: &Scope<'_, '_>,
        name: &str,
        id: ExprId,
        start: Option<NodeId>,
    ) {
        let (definition, record) = self.recording(db, || scope.resolve(db, name, id.into()));
        if let Some(record) = record {
            self.expr_records.insert(id, record);
        }
        if let Some(definition) = definition {
            if let Definition::Param(_) = definition
                && let Some(start) = start
            {
                self.compile_time_starts.insert(id, start);
            }
            self.names.insert(id, definition);
        }
    }

    /// Resolves `name` at the single-name type position `type_expr` in
    /// `scope`, and keeps the keys it read for the readers of the type
    /// position.
    fn resolve_type_name(
        &mut self,
        db: &Database,
        scope: &Scope<'_, '_>,
        name: &str,
        type_expr: TypeExprId,
    ) -> Option<Definition> {
        let (definition, record) = self.recording(db, || scope.resolve(db, name, type_expr.into()));
        if let Some(record) = record {
            self.type_records.insert(type_expr, record);
        }
        definition
    }

    /// Runs `resolve`, the resolution of a name, and returns its result
    /// with the keys it read while the program is constructed.
    fn recording<T>(&self, db: &Database, resolve: impl FnOnce() -> T) -> (T, Option<Record>) {
        if self.tracker.is_none() {
            return (resolve(), None);
        }
        let tracker = db.tracker();
        let (result, captured) = tracker.capture(resolve);
        tracker.pass_up(captured.diagnostics);
        (result, Some(captured.record))
    }

    /// Records that the innermost computation reads the resolution of the
    /// name expression or path `expr`.
    fn read_expr(&self, expr: ExprId) {
        if let Some(tracker) = &self.tracker
            && let Some(record) = self.expr_records.get(&expr)
        {
            tracker.merge(record);
        }
    }

    /// Records that the innermost computation reads the resolution of the
    /// single-name type position `type_expr`.
    fn read_type(&self, type_expr: TypeExprId) {
        if let Some(tracker) = &self.tracker
            && let Some(record) = self.type_records.get(&type_expr)
        {
            tracker.merge(record);
        }
    }

    /// The resolution of the marked path with the index `index` of the
    /// token-sequence literal `literal`, or `None` if the literal is not
    /// part of a body or has no such marked path (decision
    /// 0035-hygiene-bound-names, §3).
    ///
    /// The innermost computation reads the keys that the resolution read
    /// (§10).
    pub(crate) fn marked(&self, literal: ExprId, index: usize) -> Option<&Resolution> {
        if let Some(tracker) = &self.tracker
            && let Some(record) = self.marked_records.get(&(literal, index))
        {
            tracker.merge(record);
        }
        self.marked.get(&(literal, index))
    }

    /// What the path `path` denotes if it is part of the module part of a
    /// module-qualified path (decision
    /// 0025-modules-imports-and-the-scheduler, §7), or `None` for any other
    /// expression.
    pub(crate) fn qualified(&self, path: ExprId) -> Option<&Qualified> {
        self.read_expr(path);
        self.qualified.get(&path)
    }

    /// The declaration that the module-qualified path `path` denotes, if it
    /// denotes one.
    pub(crate) fn qualified_definition(&self, path: ExprId) -> Option<&Definition> {
        self.read_expr(path);
        match self.qualified.get(&path)? {
            Qualified::Decl(definition) => Some(definition),
            Qualified::Module(_) | Qualified::Error(_) | Qualified::Poisoned => None,
        }
    }

    /// What the left side `type_expr` of a path denotes if it is a single
    /// name, or `None` if the name is not declared or `type_expr` is no such
    /// left side.
    pub(crate) fn type_name(&self, type_expr: TypeExprId) -> Option<&Definition> {
        self.read_type(type_expr);
        self.type_names.get(&type_expr)
    }

    /// The left side `type_expr` of a path, or `None` if it is none.
    pub(crate) fn left(&self, type_expr: TypeExprId) -> Option<&Left> {
        self.lefts.get(&type_expr)
    }

    /// The left sides of all paths with their paths, in no particular
    /// order.
    pub(crate) fn lefts(&self) -> impl Iterator<Item = (TypeExprId, &Left)> {
        self.lefts
            .iter()
            .map(|(&type_expr, left)| (type_expr, left))
    }

    /// The declared class that encloses `owner`, or `None` outside every
    /// class.
    pub(crate) fn class(&self, owner: Owner) -> Option<ClassId> {
        self.classes.get(&owner).copied()
    }

    /// The function whose body contains `owner`: the function itself for a
    /// body, the function whose body contains the path for a left side of a
    /// path, and `None` for a compile-time block and the type positions of
    /// headers and fields.
    pub(crate) fn body_function(&self, mut owner: Owner) -> Option<FunctionId> {
        // Each left side belongs to a path of an owner resolved before it,
        // so the walk ends; the bound only guards against an inconsistent
        // map.
        for _ in 0..=self.lefts.len() {
            match owner {
                Owner::Function(function) => return Some(function),
                Owner::Block(_) => return None,
                Owner::TypePosition(type_expr) => owner = self.lefts.get(&type_expr)?.parent,
            }
        }
        None
    }

    /// The context of the expression `expr`, or `None` if it is not part of
    /// a function body or a compile-time block.
    pub(crate) fn context(&self, expr: ExprId) -> Option<Context> {
        self.contexts.get(&expr).copied()
    }

    /// The initializer of the binding `binding`, or `None` if it is not
    /// introduced by a statement of a function body.
    pub(crate) fn initializer(&self, binding: BindingId) -> Option<ExprId> {
        self.initializers.get(&binding).copied()
    }

    /// Whether the expression `expr` is in an unsafe context: inside an
    /// unsafe block (decision 0017-first-output-slice, §4).
    pub(crate) fn is_unsafe(&self, expr: ExprId) -> bool {
        self.unsafe_exprs.contains(&expr)
    }

    /// The anonymous class expressions of the bodies and type positions, in
    /// the order they were reached.
    pub(crate) fn anonymous_classes(&self) -> &[ClassId] {
        &self.anonymous_classes
    }

    /// Whether `type_expr` is a single-name member type position of an
    /// anonymous class, looked up in the scope of its class expression.
    pub(crate) fn is_member_type(&self, type_expr: TypeExprId) -> bool {
        self.member_names.contains_key(&type_expr)
    }

    /// What the single-name member type position `type_expr` of an
    /// anonymous class denotes, or `None` for an undeclared name or another
    /// type position.
    pub(crate) fn member_name(&self, type_expr: TypeExprId) -> Option<&Definition> {
        self.read_type(type_expr);
        self.member_names.get(&type_expr)?.as_ref()
    }

    /// The parameter or binding named `name` of the code around the class
    /// expression of the static function `function`, which its body cannot
    /// see (decision 0022-factories-and-identity, §4).
    pub(crate) fn hidden(&self, function: FunctionId, name: &str) -> Option<&Definition> {
        self.hidden.get(&function)?.get(name)
    }

    /// The node whose `comptime` starts the compile-time context of the
    /// name expression `expr`, which denotes a parameter: a `comptime`
    /// expression, a `comptime let` statement or a path. `None` if `expr` is
    /// not a name of a parameter in a compile-time context.
    pub(crate) fn compile_time_start(&self, expr: ExprId) -> Option<NodeId> {
        self.compile_time_starts.get(&expr).copied()
    }
}

/// The names in scope at an expression of a function body, before the
/// file's namespace: `Self` inside a class, the bindings and the
/// parameters.
struct Scope<'names, 'ast> {
    /// The class that `Self` denotes, or `None` outside every class.
    this: Option<ClassId>,
    /// The bindings in scope, by name; a later binding replaces an earlier
    /// one of the same name.
    bindings: &'names HashMap<&'ast str, BindingId>,
    /// The parameters of the function, by name.
    params: &'names HashMap<&'ast str, ParamId>,
}

impl Scope<'_, '_> {
    /// What `name` at the node `at` denotes: `Self` inside a class (the
    /// innermost class around `at`, an anonymous one included), then the
    /// bindings, then the parameters, then the namespace of the module of
    /// `at` and the prelude; `None` if nothing declares it.
    fn resolve(&self, db: &Database, name: &str, at: NodeId) -> Option<Definition> {
        // A bound name of injected code denotes its referent, without a
        // lookup (decision 0035-hygiene-bound-names, §6).
        if let Some(definition) = crate::hygiene::bound_definition(db, at) {
            return Some(definition);
        }
        if name == SELF
            && let Some(class) = anonymous_self(db.program_now(), at)
        {
            return Some(Definition::AnonymousSelf(class));
        }
        self.this
            .filter(|_| name == SELF)
            .map(Definition::Class)
            .or_else(|| {
                self.bindings
                    .get(name)
                    .map(|&binding| Definition::Binding(binding))
            })
            .or_else(|| self.params.get(name).map(|&param| Definition::Param(param)))
            .or_else(|| db.lookup_in_now(db.module_of_node(at)?, name))
    }

    /// What `name` at the node `at` names among the names of the file, for
    /// the first segment of a path (decision
    /// 0025-modules-imports-and-the-scheduler, §7): a binding or parameter
    /// in scope, an import or a declaration of the module of `at` (an
    /// unresolved import included), or a name of the prelude.
    pub(crate) fn candidate(&self, db: &Database, name: &str, at: NodeId) -> Option<Candidate> {
        if let Some(&binding) = self.bindings.get(name) {
            return Some(Candidate::Local(binding.into(), "compile-time binding"));
        }
        if let Some(&param) = self.params.get(name) {
            return Some(Candidate::Local(param.into(), "parameter"));
        }
        module_candidate(db, db.module_of_node(at), name)
    }

    /// The bindings and parameters in scope by name, a binding before a
    /// parameter of the same name.
    fn visible(&self) -> HashMap<String, Definition> {
        let mut visible: HashMap<String, Definition> = self
            .params
            .iter()
            .map(|(&name, &param)| (name.to_owned(), Definition::Param(param)))
            .collect();
        visible.extend(
            self.bindings
                .iter()
                .map(|(&name, &binding)| (name.to_owned(), Definition::Binding(binding))),
        );
        visible
    }
}

/// What `name` names among the names of the module `module`, for the first
/// segment of a path (decision 0025-modules-imports-and-the-scheduler, §7):
/// an import or a declaration of the module (an unresolved import
/// included), or a name of the prelude.
pub(crate) fn module_candidate(
    db: &Database,
    module: Option<ModuleId>,
    name: &str,
) -> Option<Candidate> {
    if let Some((import, _)) = module.and_then(|module| db.imports().name(module, name)) {
        return Some(Candidate::Import(import));
    }
    if let Some(decl) = module.and_then(|module| db.declaration_now(module, name)) {
        return Some(Candidate::Decl(decl));
    }
    // A prelude name is a built-in name of the first-segment rule (decision
    // 0033-core-library-and-prelude, §9).
    match db.prelude_now(module?, name)? {
        Definition::BuiltinType(_) => Some(Candidate::Builtin("type")),
        Definition::Intrinsic(_) => Some(Candidate::Builtin("intrinsic")),
        Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::Class(_)
        | Definition::Binding(_)
        | Definition::Param(_)
        | Definition::AnonymousSelf(_)
        | Definition::Group(_) => None,
    }
}

/// The parameters of `function` in `ast` by name; of two parameters with
/// the same name, the first one. A parameter without a name is left out.
fn params<'ast>(ast: &'ast Ast, function: &Function) -> HashMap<&'ast str, ParamId> {
    let mut params = HashMap::new();
    for &id in ast.params(function.params()) {
        if let Some(name) = ast.param(id).and_then(Param::name) {
            params.entry(name.text()).or_insert(id);
        }
    }
    params
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_diagnostics::Diagnostics;

    use super::*;

    #[test]
    fn the_scopes_find_the_module_of_each_name_once_per_parent_edge() {
        // `main(main(…main(0)…))`: the module of each name is found through
        // the memo of the database, which walks each parent edge at most once, instead of
        // walking all the calls around each name (#422).
        const DEPTH: usize = 100;
        let body = format!("{}0{}", "main(".repeat(DEPTH), ")".repeat(DEPTH));
        let text = format!("function main() ~> I32 {{ {body} }}");
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", &text).unwrap();
        let parse = backseat_syntax::parse(file, &text).unwrap();
        assert!(parse.diagnostics().is_empty());
        let ast = lower(&parse).unwrap();
        let (main, function) = ast.all_functions().next().unwrap();
        let mut call = ast.block(function.body()).unwrap().tail().unwrap();
        let mut callees = Vec::new();
        while let Some(Expr::Call { callee, args }) = ast.expr(call) {
            callees.push(*callee);
            call = *args.iter().next().unwrap();
        }
        assert_eq!(callees.len(), DEPTH);

        let db = Database::new(text.as_str(), ast, Diagnostics::new());
        let scopes = BodyScopes::build(&db);
        let modules = db.module_memo();
        for &callee in &callees {
            assert_eq!(scopes.name(callee), Some(&Definition::Function(main)));
            assert!(modules.knows(callee));
        }
        // The expressions, the body block, the function and its header,
        // after the nodes of `core`'s transformers, which an empty file has
        // as well.
        let empty = Database::new(
            "",
            lower(&backseat_syntax::parse(file, "").unwrap()).unwrap(),
            Diagnostics::new(),
        );
        BodyScopes::build(&empty);
        let nodes = 2 * DEPTH + 10 + empty.module_memo().steps();
        assert!(
            modules.steps() <= nodes,
            "{} steps for {nodes} nodes",
            modules.steps()
        );
    }
}
