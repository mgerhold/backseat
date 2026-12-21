//! Scopes: the functions a file declares, and the compile-time-only bindings
//! of function bodies with the names they resolve and the contexts of their
//! expressions.

use std::collections::HashMap;

use backseat_ast::{Ast, Binding, BindingId, Block, Expr, ExprId, FunctionId, Stmt};

use crate::database::{Database, Definition};
use crate::walk::{ExprWalk, WalkEvent};

/// The functions declared in one file, keyed by name.
///
/// Built in one pass over the file's declarations, so name resolution does
/// not depend on declaration order. There is no overloading: the first
/// declaration of a name in source order declares it, and every later
/// declaration with the same name is a duplicate. A function without a name
/// (from erroneous source) declares nothing.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct FileScope {
    /// The declaring function of each name.
    by_name: HashMap<String, FunctionId>,
    /// The declaring functions in source order.
    declared: Vec<FunctionId>,
}

impl FileScope {
    /// Collects the function declarations of `ast`.
    pub(crate) fn build(ast: &Ast) -> Self {
        let mut scope = Self::default();
        for (id, function) in ast.functions() {
            let Some(name) = function.name() else {
                continue;
            };
            if !scope.by_name.contains_key(name.text()) {
                scope.by_name.insert(name.text().to_owned(), id);
                scope.declared.push(id);
            }
        }
        scope
    }

    /// The function that declares `name`, if any.
    pub(crate) fn function(&self, name: &str) -> Option<FunctionId> {
        self.by_name.get(name).copied()
    }

    /// The declaring functions in source order.
    pub(crate) fn declared(&self) -> &[FunctionId] {
        &self.declared
    }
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
    /// initializer of a `comptime let` or the body of a compile-time block
    /// (decision 0013-compile-time-blocks, §1), with all their
    /// subexpressions.
    CompileTime,
}

/// The name resolution of all function bodies and compile-time blocks of a
/// file: what each name expression denotes, the context of each expression
/// and the initializer of each binding.
///
/// Built in one walk per body, in source order (decision
/// 0009-compile-time-expressions, §6): a `comptime let` introduces its
/// binding after its own initializer, for the following statements and the
/// tail expression. The expressions of expression statements and the tail
/// expression are runtime contexts. A name is looked up first among the bindings in scope,
/// the most recent first, then in the file's namespace
/// ([`Database::lookup`]). A binding without a name (from erroneous source)
/// introduces nothing, but its initializer is still resolved. The body of a
/// compile-time block is resolved the same way, but every expression of it
/// is in a compile-time context; it has no bindings, since the parser
/// rejects them there.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct BodyScopes {
    /// What each name expression with a declared name denotes, also a
    /// type. Undeclared names are not included.
    names: HashMap<ExprId, Definition>,
    /// The context of every expression of every body.
    contexts: HashMap<ExprId, Context>,
    /// The initializer of every binding of every body.
    initializers: HashMap<BindingId, ExprId>,
}

impl BodyScopes {
    /// Resolves the names of all function bodies and compile-time blocks of
    /// the database's input.
    pub(crate) fn build(db: &Database) -> Self {
        let ast = db.program_now();
        let mut scopes = Self::default();
        for (_, function) in ast.functions() {
            if let Some(block) = ast.block(function.body()) {
                scopes.body(db, block, Context::Runtime);
            }
        }
        for (_, comptime) in ast.comptime_blocks() {
            if let Some(block) = ast.block(comptime.body()) {
                scopes.body(db, block, Context::CompileTime);
            }
        }
        scopes
    }

    /// Resolves the names of the body `block`, whose expression statements
    /// and tail expression are in the context `context`: a runtime context
    /// in a function body (decision 0013-compile-time-blocks, §3), a
    /// compile-time context in a compile-time block (§1).
    fn body(&mut self, db: &Database, block: &Block, context: Context) {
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
                    self.walk(db, *initializer, Context::CompileTime, &bindings);
                    self.initializers.insert(*binding, *initializer);
                    if let Some(name) = ast.binding(*binding).and_then(Binding::name) {
                        bindings.insert(name.text(), *binding);
                    }
                }
                Some(Stmt::Expr { expr }) => self.walk(db, *expr, context, &bindings),
                None => {}
            }
        }
        if let Some(tail) = block.tail() {
            self.walk(db, tail, context, &bindings);
        }
    }

    /// Resolves the names of the expression `root` in the context `context`
    /// with the bindings `bindings` in scope, and records the context of it
    /// and its subexpressions.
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
        context: Context,
        bindings: &HashMap<&str, BindingId>,
    ) {
        let ast = db.program_now();
        // The outermost `comptime` expression that the walk is inside of.
        let mut outermost_comptime = None;
        for event in ExprWalk::new(ast, root) {
            let id = match event {
                WalkEvent::Enter(id) => id,
                WalkEvent::Exit(id) => {
                    if outermost_comptime == Some(id) {
                        outermost_comptime = None;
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
            match ast.expr(id) {
                Some(Expr::Name(name)) => {
                    let definition = bindings.get(name.as_str()).map_or_else(
                        || db.lookup_now(name),
                        |&binding| Some(Definition::Binding(binding)),
                    );
                    if let Some(definition) = definition {
                        self.names.insert(id, definition);
                    }
                }
                Some(Expr::Comptime { .. }) => {
                    outermost_comptime.get_or_insert(id);
                }
                Some(
                    Expr::Call { .. }
                    | Expr::Unsafe { .. }
                    | Expr::IntLiteral(_)
                    | Expr::Unit
                    | Expr::TokenSequence(_)
                    | Expr::Error,
                )
                | None => {}
            }
        }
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
}
