//! The initializations of the modules (decision
//! 0026-initialization-hooks-and-edit-ownership, §2–§5): the static check
//! of their statements, the handlers they register and the hook table of
//! each module.
//!
//! # Order
//!
//! Before any module is constructed, the [scheduler](crate::scheduler)
//! checks every initialization once, in module-path order, each module's
//! in source order (§5). Nothing in an initialization is interpreted: it
//! needs no transaction, no budget and no cancellation. The names are
//! resolved in the program as written, among the module's declarations,
//! its imports and the built-in names, and module-qualified paths (§2); a
//! function that a block of the module injects does not exist yet
//! (`E0005`). Resolving a handler needs only the written exported names of
//! its module, so it is no request: no module is constructed for it (§4).
//!
//! # Statements
//!
//! Each statement of `init`, also its tail, is classified once (§2; owner
//! answers on #402):
//!
//! - a statement that contains calls of `inject` or of a capability
//!   intrinsic (`read_env`) gets `E0049` or `E0045` for each such call, also
//!   when the execution policy grants the capability, and nothing else;
//!   only names of callees are resolved to find them, and a callee that
//!   names nothing is ignored;
//! - a **registration**, a call whose callee names the intrinsic
//!   `on_class_complete`, gets `E0010` for a number of arguments other than
//!   one, or else the checks of its argument (§4): a name or a
//!   module-qualified path that names a declared function, by the ordinary
//!   rules (`E0005`, `E0066`, `E0067`, `E0068`, `E0023` for a path that
//!   ends at a module); a path on a declaration, such as a static function
//!   `Point::make`, is `E0023` (a path that is not called); an intrinsic, an
//!   extern function, a type or any other argument is `E0074`. The same
//!   function registered twice in one `init` is `E0004` at the later
//!   argument;
//! - any other statement is `E0072`, labeled on the whole statement. A
//!   statement with a syntax error of its own (an error expression, or a
//!   binding, which the parser rejects) is not classified.
//!
//! A statement with an error registers nothing; the other registrations
//! are recorded. A second `init` of a module (`E0004`, reported by the
//! parser) is checked but registers nothing.
//!
//! # The hook table
//!
//! Each module has a hook table, an ordered list of [`Registration`]s (§5):
//! those of its initialization first, in source order. Each has a
//! [`RegistrationId`], its module and its index in the table.

use std::collections::HashMap;

use backseat_ast::{
    Ast, Block, ComptimeBlockId, Expr, ExprId, FunctionId, InitId, ModuleId, Stmt, TokenSequence,
};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;
use backseat_syntax::SyntaxKind;

use crate::database::{Database, Definition};
use crate::intrinsics::{CAPABILITY_DENIED, INJECT_OUTSIDE_BLOCK, INJECT_OUTSIDE_BLOCK_MESSAGE};
use crate::qualified::{self, Qualified};
use crate::resolve::{DUPLICATE_DEFINITION, node_span, unresolved_name, with_primary};
use crate::scope::module_candidate;
use crate::typeck::wrong_argument_count;
use crate::walk::{ExprWalk, WalkEvent};

/// Code of the diagnostic for a statement of `init` that is not a
/// registration.
const NOT_A_REGISTRATION: &str = "E0072";
/// Code of the diagnostic for an argument of `on_class_complete` that is
/// not a hook handler.
pub(crate) const NOT_A_HANDLER: &str = "E0074";

/// The label of `E0074` on the argument.
pub(crate) const HANDLER_SIGNATURE: &str = "expected `(T: Type) ~> Unit`";
/// The label of `E0045` and `E0049` on a call in an initialization.
const CALLED_IN_INIT: &str = "called in an initialization";

/// The identity of a registration (decision
/// 0026-initialization-hooks-and-edit-ownership, §10): its module and its
/// index in the module's hook table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RegistrationId {
    /// The module whose hook table holds the registration.
    pub(crate) module: ModuleId,
    /// The index of the registration in the hook table.
    pub(crate) index: usize,
}

impl RegistrationId {
    /// The module whose hook table holds the registration.
    #[must_use]
    pub const fn module(self) -> ModuleId {
        self.module
    }

    /// The index of the registration in its module's hook table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.index
    }
}

/// Where a registration is written (decision
/// 0026-initialization-hooks-and-edit-ownership, §3): in an initialization
/// or in a module-level compile-time block.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Registrant {
    /// An initialization, whose registrations are checked statically.
    Init(InitId),
    /// A module-level compile-time block, whose run registers it.
    Block(ComptimeBlockId),
}

/// A registration of a hook of the event "class complete" (decision
/// 0026-initialization-hooks-and-edit-ownership, §3, §5): an entry of its
/// module's hook table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Registration {
    /// The identity of the registration.
    pub(crate) id: RegistrationId,
    /// The initialization or block whose statement registers it.
    pub(crate) registrant: Registrant,
    /// The registration's statement: the call of `on_class_complete`.
    pub(crate) call: ExprId,
    /// The argument of the call, which names the handler.
    pub(crate) argument: ExprId,
    /// The span of the argument.
    pub(crate) argument_span: Option<Span>,
    /// The handler: the function that the argument names.
    pub(crate) handler: FunctionId,
}

impl Registration {
    /// The identity of the registration.
    #[must_use]
    pub const fn id(&self) -> RegistrationId {
        self.id
    }

    /// The initialization whose statement registers it, or `None` if a
    /// module-level compile-time block registers it.
    #[must_use]
    pub const fn init(&self) -> Option<InitId> {
        match self.registrant {
            Registrant::Init(init) => Some(init),
            Registrant::Block(_) => None,
        }
    }

    /// The module-level compile-time block whose run registers it, or
    /// `None` if an initialization registers it.
    #[must_use]
    pub const fn block(&self) -> Option<ComptimeBlockId> {
        match self.registrant {
            Registrant::Block(block) => Some(block),
            Registrant::Init(_) => None,
        }
    }

    /// The registration's statement: the call of `on_class_complete`.
    #[must_use]
    pub const fn call(&self) -> ExprId {
        self.call
    }

    /// The argument of the call, which names the handler.
    #[must_use]
    pub const fn argument(&self) -> ExprId {
        self.argument
    }

    /// The span of the argument, if it has one.
    #[must_use]
    pub const fn argument_span(&self) -> Option<Span> {
        self.argument_span
    }

    /// The handler: the function that the argument names.
    #[must_use]
    pub const fn handler(&self) -> FunctionId {
        self.handler
    }
}

/// The result of checking every initialization: the hook table of each
/// module and the diagnostics of the checks.
#[derive(Clone, Default, Debug)]
pub(crate) struct Hooks {
    /// The hook table of each module with registrations.
    tables: HashMap<ModuleId, Vec<Registration>>,
    /// The diagnostics of the checks, in check order.
    diagnostics: Vec<Diagnostic>,
    /// The argument and the handler of every registration statement whose
    /// argument passed the checks, a second `init`'s included, whose
    /// handler's signature the analysis of the constructed program checks
    /// (§4, owner R5.R6).
    statements: Vec<(ExprId, FunctionId)>,
}

impl Hooks {
    /// The hook table of the module `module` that its initialization
    /// registered, in order; empty for a module without registrations.
    pub(crate) fn table(&self, module: ModuleId) -> &[Registration] {
        self.tables.get(&module).map_or(&[], Vec::as_slice)
    }

    /// The diagnostics of the checks of the initializations.
    pub(crate) fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The argument and the handler of every registration statement of the
    /// initializations whose argument passed the checks.
    pub(crate) fn statements(&self) -> &[(ExprId, FunctionId)] {
        &self.statements
    }
}

/// Checks every initialization of the program as it stands, before any
/// module is constructed (see the [module documentation](self)), and
/// calls `checked` with each initialization when its check starts.
pub(crate) fn check_all(db: &Database, checked: &mut dyn FnMut(InitId)) -> Hooks {
    let mut hooks = Hooks::default();
    let ast = db.program_now();
    for module in ast.modules() {
        for (init, node) in ast.inits(module) {
            checked(init);
            let registrations = check_init(db, module, init, &mut hooks.diagnostics);
            hooks.statements.extend(
                registrations
                    .iter()
                    .map(|&(_, argument, handler)| (argument, handler)),
            );
            // A second `init` registers nothing (§1).
            if node.is_duplicate() {
                continue;
            }
            let table = hooks.tables.entry(module).or_default();
            for (call, argument, handler) in registrations {
                table.push(Registration {
                    id: RegistrationId {
                        module,
                        index: table.len(),
                    },
                    registrant: Registrant::Init(init),
                    call,
                    argument,
                    argument_span: node_span(db, argument.into()),
                    handler,
                });
            }
        }
    }
    hooks
}

/// Checks the statements of the initialization `init` of the module
/// `module`, reports their problems to `diagnostics` and returns its valid
/// registrations in source order: the call, its argument and the handler.
fn check_init(
    db: &Database,
    module: ModuleId,
    init: InitId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<(ExprId, ExprId, FunctionId)> {
    let ast = db.program_now();
    let body = ast.init(init).and_then(|init| ast.block(init.body()));
    // The statements and the tail, each with the span of the whole
    // statement, its `;` included. A binding is a syntax error (`E0023`).
    let statements = body
        .map_or(&[][..], Block::statements)
        .iter()
        .filter_map(|&statement| {
            let Some(Stmt::Expr { expr }) = ast.stmt(statement) else {
                return None;
            };
            Some((*expr, node_span(db, statement.into())))
        })
        .chain(
            body.and_then(Block::tail)
                .map(|tail| (tail, node_span(db, tail.into()))),
        );
    let mut registrations: Vec<(ExprId, ExprId, FunctionId)> = Vec::new();
    for (expr, span) in statements {
        let Some((argument, handler)) = check_statement(db, module, expr, span, diagnostics) else {
            continue;
        };
        if let Some(&(_, first, _)) = registrations
            .iter()
            .find(|&&(_, _, known)| known == handler)
        {
            diagnostics.push(registered_again(db, handler, first, argument));
            continue;
        }
        registrations.push((expr, argument, handler));
    }
    registrations
}

/// Classifies and checks the statement or tail `expr` of an initialization
/// of the module `module`, whose span with its `;` is `span`, reports its
/// problems to `diagnostics` and returns the argument and the handler if
/// it is a valid registration.
fn check_statement(
    db: &Database,
    module: ModuleId,
    expr: ExprId,
    span: Option<Span>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(ExprId, FunctionId)> {
    let ast = db.program_now();
    let effects = effect_calls(db, module, expr);
    if !effects.is_empty() {
        diagnostics.extend(effects);
        return None;
    }
    // A group is its contents (decision 0032-operator-syntax, §11).
    match ast.expr(ast.ungrouped(expr))? {
        Expr::Call { callee, args }
            if callee_intrinsic(db, module, *callee) == Some(Intrinsic::OnClassComplete) =>
        {
            if args.is_malformed() {
                return None;
            }
            let [argument] = args.as_slice() else {
                diagnostics.push(wrong_argument_count(
                    &format!("intrinsic `{}`", Intrinsic::OnClassComplete),
                    1,
                    args,
                ));
                return None;
            };
            match handler(db, module, *argument) {
                Ok(handler) => Some((*argument, handler)),
                Err(problems) => {
                    diagnostics.extend(problems);
                    None
                }
            }
        }
        // The parser has reported the error; an operator is not supported
        // yet (`E0023`, reported by type checking).
        Expr::Error | Expr::Operator { .. } => None,
        Expr::IntLiteral(_)
        | Expr::Name(_)
        | Expr::Call { .. }
        | Expr::Comptime { .. }
        | Expr::Unsafe { .. }
        | Expr::Unit
        | Expr::TokenSequence(_)
        | Expr::Path { .. }
        | Expr::Class(_)
        | Expr::Group { .. } => {
            diagnostics.push(
                with_primary(
                    Diagnostic::error("an initialization can only register hooks")
                        .with_code(NOT_A_REGISTRATION),
                    span,
                    "not a registration",
                )
                .with_note("each statement of `init` is `on_class_complete(<handler>);`"),
            );
            None
        }
    }
}

/// The intrinsic that the callee `callee` of a call in an initialization
/// of the module `module` names, if it is a name of one.
fn callee_intrinsic(db: &Database, module: ModuleId, callee: ExprId) -> Option<Intrinsic> {
    let Some(Expr::Name(name)) = db.program_now().expr(callee) else {
        return None;
    };
    match db.lookup_in_now(module, name)? {
        Definition::Intrinsic(intrinsic) => Some(intrinsic),
        Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::Binding(_)
        | Definition::Param(_)
        | Definition::AnonymousSelf(_)
        | Definition::Group(_) => None,
    }
}

/// The diagnostics `E0049` and `E0045` for the calls of `inject` and of
/// `read_env` in the expression `root` of an initialization of the module
/// `module`, in source order.
fn effect_calls(db: &Database, module: ModuleId, root: ExprId) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let mut diagnostics = Vec::new();
    for event in ExprWalk::new(ast, root) {
        let WalkEvent::Enter(id) = event else {
            continue;
        };
        let Some(Expr::Call { callee, args }) = ast.expr(id) else {
            continue;
        };
        let span = node_span(db, id.into());
        match callee_intrinsic(db, module, *callee) {
            Some(Intrinsic::Inject) => diagnostics.push(
                with_primary(
                    Diagnostic::error(INJECT_OUTSIDE_BLOCK_MESSAGE).with_code(INJECT_OUTSIDE_BLOCK),
                    span,
                    CALLED_IN_INIT,
                )
                .with_note("an initialization can only register hooks")
                .with_help("inject from a module-level `comptime { … }` block"),
            ),
            Some(Intrinsic::ReadEnv) => {
                let message = match args.as_slice() {
                    [argument] => literal_variable(ast, *argument),
                    _ => None,
                }
                .map_or_else(
                    || {
                        "reading an environment variable at compile time is not permitted"
                            .to_owned()
                    },
                    |name| {
                        format!(
                            "reading the environment variable `{name}` at compile time is not \
                             permitted"
                        )
                    },
                );
                diagnostics.push(
                    with_primary(
                        Diagnostic::error(message).with_code(CAPABILITY_DENIED),
                        span,
                        CALLED_IN_INIT,
                    )
                    .with_note("initializations are granted nothing"),
                );
            }
            _ => {}
        }
    }
    diagnostics
}

/// The name of the variable that the argument `argument` of `read_env`
/// names if it is a token-sequence literal that holds one identifier and
/// nothing else but trivia.
fn literal_variable(ast: &Ast, argument: ExprId) -> Option<&str> {
    let Some(Expr::TokenSequence(tokens)) = ast.expr(argument) else {
        return None;
    };
    single_identifier(tokens)
}

/// The only token of the literal `tokens` that is not trivia, if it is an
/// identifier and the literal has no splices.
fn single_identifier(tokens: &TokenSequence) -> Option<&str> {
    if !tokens.splices().is_empty() {
        return None;
    }
    let mut tokens = tokens
        .tokens()
        .iter()
        .filter(|token| !token.kind().is_trivia());
    match (tokens.next(), tokens.next()) {
        (Some(token), None) if token.kind() == SyntaxKind::Ident => Some(token.text()),
        _ => None,
    }
}

/// The function that the argument `argument` of a registration in the
/// module `module` names (decision
/// 0026-initialization-hooks-and-edit-ownership, §4).
///
/// # Errors
///
/// Returns the problems of an argument that names no declared function;
/// none for a name that an unresolved import adds, or a path after an
/// erroneous one.
pub(crate) fn handler(
    db: &Database,
    module: ModuleId,
    argument: ExprId,
) -> Result<FunctionId, Vec<Diagnostic>> {
    let span = node_span(db, argument.into());
    match db.program_now().expr(argument) {
        Some(Expr::Name(name)) => match db.lookup_in_now(module, name) {
            Some(definition) => handler_definition(db, &definition, span),
            // A name of an unresolved import causes no further diagnostic.
            None if db.is_unresolved_import(Some(module), name) => Err(Vec::new()),
            None => Err(vec![unresolved_name(db, argument, name, span)]),
        },
        Some(Expr::Path { .. }) => {
            let Some(chain) = qualified::resolve(db, argument, Some(module), &|name, _| {
                module_candidate(db, Some(module), name)
            }) else {
                // A path on a name of the file: a static function.
                return Err(vec![crate::path::not_called(db, argument)]);
            };
            // An erroneous path poisons the paths around it, the argument
            // among them, which has no diagnostic of its own.
            let errors: Vec<Diagnostic> = chain
                .iter()
                .filter_map(|(_, qualified)| match qualified {
                    Qualified::Error(diagnostic) => Some(diagnostic.clone()),
                    Qualified::Module(_) | Qualified::Decl(_) | Qualified::Poisoned => None,
                })
                .collect();
            match chain.into_iter().find(|&(path, _)| path == argument) {
                Some((_, Qualified::Decl(definition))) => handler_definition(db, &definition, span),
                Some((_, Qualified::Module(_))) => {
                    Err(vec![qualified::module_as_value(db, argument)])
                }
                Some((_, Qualified::Error(_) | Qualified::Poisoned)) => Err(errors),
                // A path on the declaration that the module part names: a
                // static function.
                None => Err(vec![crate::path::not_called(db, argument)]),
            }
        }
        _ => Err(vec![not_a_handler(
            "the argument of `on_class_complete` must name a function".to_owned(),
            span,
        )]),
    }
}

/// The function that `definition`, named by the argument at `span`, is.
///
/// # Errors
///
/// Returns `E0074` if it is no declared function.
fn handler_definition(
    db: &Database,
    definition: &Definition,
    span: Option<Span>,
) -> Result<FunctionId, Vec<Diagnostic>> {
    let message = match *definition {
        Definition::Function(function) => return Ok(function),
        Definition::Intrinsic(intrinsic) => {
            format!("the intrinsic `{intrinsic}` cannot be a hook handler")
        }
        Definition::ExternFunction(function) => format!(
            "the extern function `{}` cannot be a hook handler",
            db.decl_marker(function.into())
                .unwrap_or_else(|| "?".to_owned())
        ),
        Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::AnonymousSelf(_)
        | Definition::Binding(_)
        | Definition::Param(_)
        | Definition::Group(_) => {
            "the argument of `on_class_complete` must name a function".to_owned()
        }
    };
    Err(vec![not_a_handler(message, span)])
}

/// The diagnostic `E0074` with `message` for the argument at `span`.
fn not_a_handler(message: String, span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error(message).with_code(NOT_A_HANDLER),
        span,
        HANDLER_SIGNATURE,
    )
}

/// The diagnostic `E0004` for the handler `handler`, registered by the
/// argument `first` and again by the argument `again` of one `init`.
pub(crate) fn registered_again(
    db: &Database,
    handler: FunctionId,
    first: ExprId,
    again: ExprId,
) -> Diagnostic {
    let name = db
        .function_name_now(handler)
        .unwrap_or_else(|| "?".to_owned());
    let mut diagnostic = with_primary(
        Diagnostic::error(format!("the handler `{name}` is registered more than once"))
            .with_code(DUPLICATE_DEFINITION),
        node_span(db, again.into()),
        "registered again here",
    );
    if let Some(span) = node_span(db, first.into()) {
        diagnostic = diagnostic.with_secondary_label(span, "first registered here");
    }
    diagnostic
}

#[cfg(test)]
mod tests {
    use backseat_ast::NodeId;
    use backseat_base::{ModulePath, SourceMap};

    use crate::{Project, ProjectModule};

    use super::*;

    /// A database of the project with the modules `modules`, each a module
    /// path written as `a::b` and its text, passed in the given order.
    fn project(modules: &[(&str, &str)]) -> Database {
        let mut sources = SourceMap::new();
        let mut parses = Vec::new();
        for &(path, text) in modules {
            let path = ModulePath::new(path.split("::"));
            let file = sources
                .add(format!("src/{}.bs", path.segments().join("/")), text)
                .unwrap();
            let parse = backseat_syntax::parse(file, text).unwrap();
            assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
            parses.push((path, text, parse));
        }
        let ast = backseat_ast::lower_project(
            parses.iter().map(|(path, _, parse)| (path.clone(), parse)),
        )
        .unwrap();
        let mut project = Project::new(ast);
        for (path, text, parse) in &parses {
            project = project.with_module(ProjectModule::new(
                path.clone(),
                parse.file(),
                *text,
                parse.diagnostics().clone(),
            ));
        }
        Database::from_project(project)
    }

    /// The path of the module of the initialization, block or hook run's
    /// class `node`, written as `a::b`, with `init`, `block` or `hook` after
    /// it.
    fn traced(db: &Database, node: NodeId) -> String {
        let ast = db.ast();
        let path = ast
            .module_of(node)
            .and_then(|module| ast.module_path(module))
            .map_or_else(|| "?".to_owned(), |path| path.segments().join("::"));
        let kind = if matches!(node, NodeId::Init(_)) {
            "init"
        } else if matches!(node, NodeId::Class(_)) {
            "hook"
        } else {
            "block"
        };
        format!("{path} {kind}")
    }

    /// The trace of the construction of `db`: the initializations in the
    /// order of their checks, and the blocks and hook runs in the order of
    /// their runs.
    fn trace(db: &Database) -> Vec<String> {
        db.diagnostics().unwrap();
        db.construction()
            .trace()
            .into_iter()
            .map(|node| traced(db, node))
            .collect()
    }

    #[test]
    fn initializations_are_checked_once_in_module_path_order_before_any_construction() {
        // Decision 0026, Examples, "The initialization order": the modules
        // are passed in the order `d`, `a`, `b::c`. Each has a class before
        // its block, so its hook runs before the block does.
        let module = |path, handler: &'static str| {
            (
                path,
                format!(
                    "init {{\n    on_class_complete({handler});\n}}\n\n\
                     class C {{\n}}\n\n\
                     comptime {{\n}}\n\nfunction {handler}(T: Type) ~> Unit {{\n}}\n"
                ),
            )
        };
        let modules = [
            module("d", "on_d"),
            module("a", "on_a"),
            module("b::c", "on_c"),
            ("main", "function main() ~> I32 {\n    0\n}\n".to_owned()),
        ];
        let modules: Vec<(&str, &str)> = modules
            .iter()
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        let db = project(&modules);
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(
            trace(&db),
            [
                "a init",
                "b::c init",
                "d init",
                "a hook",
                "a block",
                "b::c hook",
                "b::c block",
                "d hook",
                "d block"
            ]
        );
        // A second analysis of the revision checks nothing again.
        db.semantic_diagnostics().unwrap();
        assert_eq!(db.construction().trace().len(), 9);
        for (path, name) in [("a", "on_a"), ("b::c", "on_c"), ("d", "on_d")] {
            let module = db
                .ast()
                .module_by_path(&ModulePath::new(path.split("::")))
                .unwrap();
            let handlers: Vec<Option<Definition>> = db
                .hook_table(module)
                .unwrap()
                .iter()
                .map(|registration| Some(Definition::Function(registration.handler())))
                .collect();
            assert_eq!(handlers, [db.lookup_in(module, name).unwrap()]);
        }
    }

    #[test]
    fn registering_a_handler_of_another_module_does_not_construct_it() {
        // `a` registers a handler of `b`, whose block would run first if the
        // registration requested `b`.
        let db = project(&[
            (
                "a",
                "init {\n    on_class_complete(b::on_b);\n}\n\ncomptime {\n}\n",
            ),
            (
                "b",
                "comptime {\n}\n\nexport function on_b(T: Type) ~> Unit {\n}\n",
            ),
            ("main", "function main() ~> I32 {\n    0\n}\n"),
        ]);
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(trace(&db), ["a init", "a block", "b block"]);
    }
}
