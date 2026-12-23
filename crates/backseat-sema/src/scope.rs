//! Scopes: the functions and extern functions a file declares, and the
//! parameters and compile-time-only bindings of function bodies with the
//! names they resolve, the contexts of their expressions and the unsafe
//! contexts.

use std::collections::{HashMap, HashSet};

use backseat_ast::{
    Ast, Binding, BindingId, Block, ComptimeBlockId, DeclId, Expr, ExprId, Function, FunctionId,
    NodeId, Param, ParamId, Stmt, TypeExpr, TypeExprId,
};

use crate::database::{Database, Definition};
use crate::ty::Callable;
use crate::walk::{ExprWalk, WalkEvent};

/// The functions and extern functions declared in one file, keyed by name.
///
/// Built in one pass over the file's declarations, so name resolution does
/// not depend on declaration order. Functions and extern functions share
/// the namespace (decision 0017-first-output-slice, §6). There is no
/// overloading: the first declaration of a name in source order declares
/// it, a function or an extern function, and every later declaration with
/// the same name is a duplicate. A declaration without a name (from
/// erroneous source) declares nothing.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct FileScope {
    /// The declaring function or extern function of each name.
    by_name: HashMap<String, Definition>,
    /// The declaring functions in source order, without extern functions.
    declared: Vec<FunctionId>,
}

impl FileScope {
    /// Collects the function and extern declarations of `ast`.
    pub(crate) fn build(ast: &Ast) -> Self {
        let mut scope = Self::default();
        for decl in ast.decls() {
            let Some(name) = ast.decl_name(decl) else {
                continue;
            };
            let definition = match decl {
                DeclId::Function(id) => Definition::Function(id),
                DeclId::ExternFunction(id) => Definition::ExternFunction(id),
                // Classes join the namespace with #333.
                DeclId::Class(_) | DeclId::ComptimeBlock(_) => continue,
            };
            if !scope.by_name.contains_key(name.text()) {
                if let Definition::Function(id) = definition {
                    scope.declared.push(id);
                }
                scope.by_name.insert(name.text().to_owned(), definition);
            }
        }
        scope
    }

    /// The function or extern function that declares `name`, if any.
    pub(crate) fn declaration(&self, name: &str) -> Option<Definition> {
        self.by_name.get(name).cloned()
    }

    /// The declaring functions in source order.
    pub(crate) fn declared(&self) -> &[FunctionId] {
        &self.declared
    }
}

/// What an expression belongs to: the body of a function, the body of a
/// compile-time block, or a type position of a header (decision
/// 0020-classes-and-type-values, §7). Expressions are type-checked per
/// owner.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Owner {
    /// The body of a function.
    Function(FunctionId),
    /// The body of a compile-time block.
    Block(ComptimeBlockId),
    /// A type position of the header of a function or an extern function
    /// that is not a single name: a call, a path or an anonymous class
    /// expression ([`TypeExpr::Expr`]).
    TypePosition(TypeExprId),
}

/// The type positions of the header of `callable` in `ast`, in source
/// order: the parameter types, then the return type.
pub(crate) fn header_types(ast: &Ast, callable: Callable) -> Vec<TypeExprId> {
    let (params, return_type) = match callable {
        Callable::Function(function) => match ast.function(function) {
            Some(function) => (function.params(), function.return_type()),
            None => return Vec::new(),
        },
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
/// (decision 0020-classes-and-type-values, §7). A path that is not called
/// and an anonymous class expression contain none.
pub(crate) fn site_expr(ast: &Ast, type_expr: TypeExprId) -> Option<ExprId> {
    let expr = type_position_expr(ast, type_expr)?;
    ExprWalk::new(ast, expr)
        .any(|event| {
            matches!(event, WalkEvent::Enter(id) if matches!(ast.expr(id), Some(Expr::Call { .. })))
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
/// contexts. A name is looked up first among the bindings in scope, the most
/// recent first, then among the parameters, then in the file's namespace
/// ([`Database::lookup`]). A binding or parameter without a name (from
/// erroneous source) introduces nothing, but its initializer is still
/// resolved; of two parameters with the same name (`E0004`), the first one
/// is found. The body of a compile-time block is resolved the same way, but
/// every expression of it is in a compile-time context; it has neither
/// parameters nor bindings, since the parser rejects bindings there.
///
/// The contents of an unsafe block, the expressions of its statements and
/// its tail with all their subexpressions, are in an unsafe context
/// (decision 0017-first-output-slice, §4). The rule is lexical: the context
/// does not extend into called functions, and a compile-time block is
/// none. An unsafe block inherits the context of its position and the names
/// in scope there; it introduces no names.
///
/// The expressions of the type positions of the headers of functions and
/// extern functions that are not single names are resolved too, in a
/// compile-time context and with nothing but the file's namespace in scope:
/// the parameters of a function are not visible in its own header (decision
/// 0019-milestone-3b-plan, §4).
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct BodyScopes {
    /// The owner of every expression of every body and header type
    /// position.
    owners: HashMap<ExprId, Owner>,
    /// Every owner with expressions, in the order they were resolved: the
    /// functions in declaration order, each with its header type positions
    /// before its body, then the extern functions, then the compile-time
    /// blocks.
    owner_list: Vec<Owner>,
    /// What each name expression with a declared name denotes, also a
    /// type. Undeclared names are not included.
    names: HashMap<ExprId, Definition>,
    /// The context of every expression of every body.
    contexts: HashMap<ExprId, Context>,
    /// The initializer of every binding of every body.
    initializers: HashMap<BindingId, ExprId>,
    /// For each name that denotes a parameter in a compile-time context
    /// (`E0054`), the node whose `comptime` starts the context: the
    /// `comptime let` statement whose initializer contains it, or else the
    /// outermost `comptime` expression around it. A `comptime` nested in
    /// the initializer (`E0037`) does not start the context.
    compile_time_starts: HashMap<ExprId, NodeId>,
    /// The expressions in an unsafe context (decision
    /// 0017-first-output-slice, §4): those inside an unsafe block, nested
    /// ones included.
    unsafe_exprs: HashSet<ExprId>,
}

impl BodyScopes {
    /// Resolves the names of all function bodies and compile-time blocks of
    /// the database's input.
    pub(crate) fn build(db: &Database) -> Self {
        let ast = db.program_now();
        let mut scopes = Self::default();
        for (id, function) in ast.functions() {
            scopes.header(db, Callable::Function(id));
            if let Some(block) = ast.block(function.body()) {
                let params = params(ast, function);
                scopes.owner_list.push(Owner::Function(id));
                scopes.body(db, block, Owner::Function(id), Context::Runtime, &params);
            }
        }
        for (id, _) in ast.extern_functions() {
            scopes.header(db, Callable::Extern(id));
        }
        for (id, comptime) in ast.comptime_blocks() {
            if let Some(block) = ast.block(comptime.body()) {
                scopes.owner_list.push(Owner::Block(id));
                scopes.body(
                    db,
                    block,
                    Owner::Block(id),
                    Context::CompileTime,
                    &HashMap::new(),
                );
            }
        }
        scopes
    }

    /// Resolves the names of the type positions of the header of
    /// `callable` that are not single names, each in a compile-time context
    /// with nothing but the file's namespace in scope.
    fn header(&mut self, db: &Database, callable: Callable) {
        let ast = db.program_now();
        let bindings = HashMap::new();
        let params = HashMap::new();
        let scope = Scope {
            bindings: &bindings,
            params: &params,
        };
        for type_expr in header_types(ast, callable) {
            if let Some(expr) = type_position_expr(ast, type_expr) {
                let owner = Owner::TypePosition(type_expr);
                self.owner_list.push(owner);
                self.walk(db, expr, owner, (Context::CompileTime, None), &scope);
            }
        }
    }

    /// Resolves the names of the body `block`, whose expression statements
    /// and tail expression are in the context `context`: a runtime context
    /// in a function body (decision 0013-compile-time-blocks, §3), a
    /// compile-time context in a compile-time block (§1). `params` are the
    /// parameters of the function, by name.
    fn body(
        &mut self,
        db: &Database,
        block: &Block,
        owner: Owner,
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
                        bindings: &bindings,
                        params,
                    };
                    self.walk(
                        db,
                        *initializer,
                        owner,
                        (Context::CompileTime, Some(statement.into())),
                        &scope,
                    );
                    self.initializers.insert(*binding, *initializer);
                    if let Some(name) = ast.binding(*binding).and_then(Binding::name) {
                        bindings.insert(name.text(), *binding);
                    }
                }
                Some(Stmt::Expr { expr }) => {
                    let scope = Scope {
                        bindings: &bindings,
                        params,
                    };
                    self.walk(db, *expr, owner, (context, None), &scope);
                }
                None => {}
            }
        }
        if let Some(tail) = block.tail() {
            let scope = Scope {
                bindings: &bindings,
                params,
            };
            self.walk(db, tail, owner, (context, None), &scope);
        }
    }

    /// Resolves the names of the expression `root` of `owner` in the context
    /// `context` with the names of `scope` in scope, and records the owner
    /// and the context of it and its subexpressions. `start` is the node whose `comptime` starts
    /// the context if it is a compile-time context of a function body: the
    /// `comptime let` statement of an initializer, which also starts the
    /// context of every `comptime` nested in it.
    ///
    /// The operand of a `comptime` expression is a compile-time context, so
    /// the walk tracks the outermost `comptime` expression it is inside of
    /// from its `Enter` to its `Exit` event; a nested `comptime` (reported
    /// by the parser) stays in the compile-time context. The [`ExprWalk`]
    /// does not recurse, so deeply nested expressions cannot overflow the
    /// call stack.
    fn walk(
        &mut self,
        db: &Database,
        root: ExprId,
        owner: Owner,
        (context, start): (Context, Option<NodeId>),
        scope: &Scope<'_, '_>,
    ) {
        let ast = db.program_now();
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
            if unsafe_depth > 0 {
                self.unsafe_exprs.insert(id);
            }
            match ast.expr(id) {
                Some(Expr::Name(name)) => {
                    let definition = scope.lookup(name).or_else(|| db.lookup_now(name));
                    if let Some(definition) = definition {
                        if let Definition::Param(_) = definition
                            && let Some(start) =
                                start.or_else(|| outermost_comptime.map(NodeId::from))
                        {
                            self.compile_time_starts.insert(id, start);
                        }
                        self.names.insert(id, definition);
                    }
                }
                Some(Expr::Comptime { .. }) => {
                    outermost_comptime.get_or_insert(id);
                }
                Some(Expr::Unsafe { .. }) => unsafe_depth = unsafe_depth.saturating_add(1),
                Some(
                    Expr::Call { .. }
                    | Expr::IntLiteral(_)
                    | Expr::Unit
                    | Expr::TokenSequence(_)
                    | Expr::Path { .. }
                    | Expr::Class(_)
                    | Expr::Error,
                )
                | None => {}
            }
        }
    }

    /// The owner of the expression `expr`, or `None` if it is not part of a
    /// body or a header type position.
    pub(crate) fn owner(&self, expr: ExprId) -> Option<Owner> {
        self.owners.get(&expr).copied()
    }

    /// Every owner with expressions, in the order they were resolved.
    pub(crate) fn owners(&self) -> &[Owner] {
        &self.owner_list
    }

    /// What the name expression `expr` of a body denotes, or `None` if the
    /// name is not declared or `expr` is not a name expression of a body.
    pub(crate) fn name(&self, expr: ExprId) -> Option<&Definition> {
        self.names.get(&expr)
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

    /// The node whose `comptime` starts the compile-time context of the
    /// name expression `expr`, which denotes a parameter: a `comptime`
    /// expression or a `comptime let` statement. `None` if `expr` is not a
    /// name of a parameter in a compile-time context.
    pub(crate) fn compile_time_start(&self, expr: ExprId) -> Option<NodeId> {
        self.compile_time_starts.get(&expr).copied()
    }
}

/// The names in scope at an expression of a function body, before the
/// file's namespace: the bindings and the parameters.
struct Scope<'names, 'ast> {
    /// The bindings in scope, by name; a later binding replaces an earlier
    /// one of the same name.
    bindings: &'names HashMap<&'ast str, BindingId>,
    /// The parameters of the function, by name.
    params: &'names HashMap<&'ast str, ParamId>,
}

impl Scope<'_, '_> {
    /// What `name` denotes among the bindings, then the parameters, or
    /// `None` if neither declares it.
    fn lookup(&self, name: &str) -> Option<Definition> {
        self.bindings
            .get(name)
            .map(|&binding| Definition::Binding(binding))
            .or_else(|| self.params.get(name).map(|&param| Definition::Param(param)))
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
