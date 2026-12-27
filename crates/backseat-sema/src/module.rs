//! The declarations of every module of the program store.
//!
//! The AST is one store with one root per module (decision
//! 0025-modules-imports-and-the-scheduler, §11); a single source file is
//! the one module of the store, with the empty path. The analysis reads the
//! declarations of all modules through [`AllModules`], in module-path order
//! and, within a module, in the order of its root.

use backseat_ast::{
    Ast, Class, ClassId, ComptimeBlock, ComptimeBlockId, DeclId, ExternFunction, ExternFunctionId,
    ModuleId,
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

#[cfg(test)]
mod tests {
    use backseat_ast::{lower, lower_project};
    use backseat_base::{ModulePath, SourceMap};

    use super::*;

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
