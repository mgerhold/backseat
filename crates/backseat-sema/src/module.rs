//! The declarations of every module of the program store.
//!
//! The AST is one store with one root per module (decision
//! 0025-modules-imports-and-the-scheduler, §11); a single source file is
//! the one module of the store, with the empty path. The analysis reads the
//! declarations of all modules through [`AllModules`], in module-path order
//! and, within a module, in the order of its root. [`ModuleOf`] finds the
//! module of many nodes of a program that does not change.

#[cfg(test)]
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;

use backseat_ast::{
    Ast, Class, ClassId, ComptimeBlock, ComptimeBlockId, DeclId, ExternFunction, ExternFunctionId,
    ModuleId, NodeId,
};

/// The declarations of all modules of a store, in module-path order (decision
/// 0025-modules-imports-and-the-scheduler, §13), each module's in the order
/// of its root.
///
/// Each method is the per-module accessor of [`Ast`] applied to every
/// module; a store without a module has no declarations.
pub(crate) trait AllModules {
    /// The declarations of every module, with their modules ([`Ast::decls`]).
    fn module_decls(&self) -> impl Iterator<Item = (ModuleId, DeclId)>;

    /// The declarations of every module ([`Ast::decls`]).
    fn all_decls(&self) -> impl Iterator<Item = DeclId>;

    /// The functions of every module ([`Ast::functions`]).
    #[cfg(test)]
    fn all_functions(
        &self,
    ) -> impl Iterator<Item = (backseat_ast::FunctionId, &backseat_ast::Function)>;

    /// The extern functions of every module ([`Ast::extern_functions`]).
    fn all_extern_functions(&self) -> impl Iterator<Item = (ExternFunctionId, &ExternFunction)>;

    /// The classes of every module ([`Ast::classes`]).
    fn all_classes(&self) -> impl Iterator<Item = (ClassId, &Class)>;

    /// The compile-time blocks of every module ([`Ast::comptime_blocks`]).
    fn all_comptime_blocks(&self) -> impl Iterator<Item = (ComptimeBlockId, &ComptimeBlock)>;
}

impl AllModules for Ast {
    fn module_decls(&self) -> impl Iterator<Item = (ModuleId, DeclId)> {
        self.modules()
            .flat_map(|module| self.decls(module).map(move |decl| (module, decl)))
    }

    fn all_decls(&self) -> impl Iterator<Item = DeclId> {
        self.modules().flat_map(|module| self.decls(module))
    }

    #[cfg(test)]
    fn all_functions(
        &self,
    ) -> impl Iterator<Item = (backseat_ast::FunctionId, &backseat_ast::Function)> {
        self.modules().flat_map(|module| self.functions(module))
    }

    fn all_extern_functions(&self) -> impl Iterator<Item = (ExternFunctionId, &ExternFunction)> {
        self.modules()
            .flat_map(|module| self.extern_functions(module))
    }

    fn all_classes(&self) -> impl Iterator<Item = (ClassId, &Class)> {
        self.modules().flat_map(|module| self.classes(module))
    }

    fn all_comptime_blocks(&self) -> impl Iterator<Item = (ComptimeBlockId, &ComptimeBlock)> {
        self.modules()
            .flat_map(|module| self.comptime_blocks(module))
    }
}

/// The module of each node asked for, and of each node on the way from it
/// to its module root, for one program that does not change while the memo
/// is in use.
///
/// [`Ast::module_of`] walks the parents of a node up to its module root, so
/// asking for every node of an expression nested `n` deep takes `n²` steps
/// (#422). The memo walks each parent edge at most once: a walk stops at
/// the first node whose module it already knows.
#[derive(Default, Debug)]
pub(crate) struct ModuleOf {
    /// The module of each node reached so far, `None` for a node of no
    /// module root ([`Ast::module_of`]).
    known: RefCell<HashMap<NodeId, Option<ModuleId>>>,
    /// The number of parent edges walked so far.
    #[cfg(test)]
    steps: Cell<usize>,
}

impl ModuleOf {
    /// The module of `node` in `ast`, the same as [`Ast::module_of`]: the
    /// module whose root `node` is attached to, directly or through its
    /// ancestors; `None` for a node that does not exist and for a node in a
    /// detached subtree. `ast` must be the same program on every call.
    pub(crate) fn module_of(&self, ast: &Ast, node: impl Into<NodeId>) -> Option<ModuleId> {
        let mut current = node.into();
        // The nodes passed on the way up, whose module is the one found.
        let mut passed = Vec::new();
        let module = loop {
            if let Some(&known) = self.known.borrow().get(&current) {
                break known;
            }
            if let NodeId::Module(module) = current {
                break ast.module_path(module).map(|_| module);
            }
            passed.push(current);
            // The root of an expansion has no parent: its nodes belong to
            // the module of the use, the insertion site (decision 0034, §4).
            let parent = ast
                .parent(current)
                .or_else(|| match ast.provenance(current) {
                    Some(backseat_ast::Provenance::Expanded { use_, .. }) => {
                        Some(NodeId::Expr(*use_))
                    }
                    _ => None,
                });
            let Some(parent) = parent else {
                break None;
            };
            #[cfg(test)]
            self.steps.set(self.steps.get().saturating_add(1));
            current = parent;
        };
        self.known
            .borrow_mut()
            .extend(passed.into_iter().map(|node| (node, module)));
        module
    }

    /// The number of parent edges walked so far.
    #[cfg(test)]
    pub(crate) const fn steps(&self) -> usize {
        self.steps.get()
    }

    /// Whether the memo knows the module of `node`.
    #[cfg(test)]
    pub(crate) fn knows(&self, node: impl Into<NodeId>) -> bool {
        self.known.borrow().contains_key(&node.into())
    }
}

#[cfg(test)]
mod tests {
    use backseat_ast::{
        ArgumentList, Block, Expr, ExprId, Function, Ident, ParamList, Provenance, TypeExpr, lower,
        lower_project,
    };
    use backseat_base::{ModulePath, SourceMap, Span, TextRange, TextSize};

    use super::*;

    /// A store with one module and the function `main` whose body is the
    /// call `f(f(…f(x)…))` nested `depth` deep, and an expression that is
    /// not attached; the nested expressions from the outermost in, then the
    /// detached one.
    fn nested(depth: usize) -> (Ast, Vec<ExprId>, ExprId) {
        let mut sources = SourceMap::new();
        let file = sources.add("deep.bs", "").unwrap();
        let source = Provenance::Source(Span::new(file, TextRange::empty(TextSize::new(0))));
        let mut ast = Ast::new();
        let module = ast.add_module(ModulePath::empty(), source.clone()).unwrap();
        let mut exprs = vec![
            ast.alloc_expr(Expr::Name("x".into()), source.clone())
                .unwrap(),
        ];
        for _ in 0..depth {
            let callee = ast
                .alloc_expr(Expr::Name("f".into()), source.clone())
                .unwrap();
            let arg = *exprs.last().unwrap();
            let call = Expr::Call {
                callee,
                args: ArgumentList::new(vec![arg], source.clone()),
            };
            exprs.push(callee);
            exprs.push(ast.alloc_expr(call, source.clone()).unwrap());
        }
        let tail = *exprs.last().unwrap();
        let body = ast
            .alloc_block(Block::new(Some(tail)), source.clone())
            .unwrap();
        let params = ast
            .alloc_param_list(ParamList::new(), source.clone())
            .unwrap();
        let return_type = ast
            .alloc_type_expr(TypeExpr::Name("I32".into()), source.clone())
            .unwrap();
        let name = Ident::new("main", source.clone());
        ast.add_function(
            module,
            Function::new(Some(name), params, return_type, body),
            source.clone(),
        )
        .unwrap();
        let detached = ast.alloc_expr(Expr::Unit, source).unwrap();
        exprs.reverse();
        (ast, exprs, detached)
    }

    #[test]
    fn the_memo_finds_the_module_that_the_ast_finds() {
        let (ast, exprs, detached) = nested(50);
        let modules = ModuleOf::default();
        let module = ast.modules().next().unwrap();
        for &expr in exprs.iter().rev() {
            assert_eq!(modules.module_of(&ast, expr), Some(module));
            assert_eq!(modules.module_of(&ast, expr), ast.module_of(expr));
        }
        assert_eq!(modules.module_of(&ast, module), Some(module));
        assert_eq!(modules.module_of(&ast, detached), None);
        assert_eq!(ast.module_of(detached), None);
        // A node in a detached subtree, asked for again from the memo.
        assert_eq!(modules.module_of(&ast, detached), None);
    }

    #[test]
    fn the_memo_walks_each_parent_edge_once() {
        // Asked for every node of a deeply nested expression, from the
        // outermost or from the innermost in, the memo walks each edge from
        // a node to its parent at most once (#422), not once per node below
        // it.
        const DEPTH: usize = 2_000;
        for outermost_first in [true, false] {
            let (ast, mut exprs, _) = nested(DEPTH);
            if !outermost_first {
                exprs.reverse();
            }
            let modules = ModuleOf::default();
            for &expr in &exprs {
                assert!(modules.module_of(&ast, expr).is_some());
            }
            // The expressions, the body block and the function.
            let edges = exprs.len() + 2;
            assert!(
                modules.steps() <= edges,
                "{} steps for {edges} edges",
                modules.steps()
            );
        }
    }

    #[test]
    fn the_declarations_of_a_lowered_file_are_those_of_its_one_module() {
        let text = "class P { }\nunsafe extern function f() ~> I32;\nfunction main() ~> I32 { 0 }\ncomptime { }";
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", text).unwrap();
        let ast = lower(&backseat_syntax::parse(file, text).unwrap()).unwrap();
        assert_eq!(ast.all_decls().count(), 4);
        assert_eq!(ast.module_decls().count(), 4);
        assert_eq!(ast.all_functions().count(), 1);
        assert_eq!(ast.all_extern_functions().count(), 1);
        assert_eq!(ast.all_classes().count(), 1);
        assert_eq!(ast.all_comptime_blocks().count(), 1);
    }

    #[test]
    fn the_declarations_of_a_project_follow_the_module_path_order() {
        let mut sources = SourceMap::new();
        let b = sources
            .add("src/b.bs", "function g() ~> I32 { 0 }")
            .unwrap();
        let a = sources
            .add("src/a.bs", "function f() ~> I32 { 0 }")
            .unwrap();
        let b = backseat_syntax::parse(b, "function g() ~> I32 { 0 }").unwrap();
        let a = backseat_syntax::parse(a, "function f() ~> I32 { 0 }").unwrap();
        let ast =
            lower_project([(ModulePath::new(["b"]), &b), (ModulePath::new(["a"]), &a)]).unwrap();
        let names: Vec<&str> = ast
            .all_functions()
            .filter_map(|(_, function)| Some(function.name()?.text()))
            .collect();
        assert_eq!(names, ["f", "g"]);
    }

    #[test]
    fn a_store_without_modules_has_no_declarations() {
        let ast = Ast::new();
        assert_eq!(ast.all_decls().count(), 0);
        assert_eq!(ast.all_functions().count(), 0);
        assert_eq!(ast.all_extern_functions().count(), 0);
        assert_eq!(ast.all_classes().count(), 0);
        assert_eq!(ast.all_comptime_blocks().count(), 0);
    }
}
