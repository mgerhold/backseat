//! The module of the single file that the database analyzes.
//!
//! The AST is one store with one root per module (decision 0025, §11); a
//! single source file is the one module of the store, with the empty path.
//! Until the database's input is a project (#389), the analysis reads the
//! declarations of that one module through [`SingleModule`].

use backseat_ast::{
    Ast, Class, ClassId, ComptimeBlock, ComptimeBlockId, DeclId, ExternFunction, ExternFunctionId,
    Function, FunctionId, ModuleId, Provenance,
};

/// The declarations of the one module of a single file's AST.
///
/// Each method is the per-module accessor of [`Ast`] applied to
/// [`SingleModule::file_module`]; a store without a module has no
/// declarations.
pub(crate) trait SingleModule {
    /// The module of the file: the first module of the store, `None` for a
    /// store without one.
    fn file_module(&self) -> Option<ModuleId>;

    /// The provenance of the file's module root, the whole file.
    fn file_provenance(&self) -> Option<&Provenance>;

    /// The declarations of the file ([`Ast::decls`]).
    fn file_decls(&self) -> impl Iterator<Item = DeclId>;

    /// The functions of the file ([`Ast::functions`]).
    fn file_functions(&self) -> impl Iterator<Item = (FunctionId, &Function)>;

    /// The extern functions of the file ([`Ast::extern_functions`]).
    fn file_extern_functions(&self) -> impl Iterator<Item = (ExternFunctionId, &ExternFunction)>;

    /// The classes of the file ([`Ast::classes`]).
    fn file_classes(&self) -> impl Iterator<Item = (ClassId, &Class)>;

    /// The compile-time blocks of the file ([`Ast::comptime_blocks`]).
    fn file_comptime_blocks(&self) -> impl Iterator<Item = (ComptimeBlockId, &ComptimeBlock)>;
}

impl SingleModule for Ast {
    fn file_module(&self) -> Option<ModuleId> {
        self.modules().next()
    }

    fn file_provenance(&self) -> Option<&Provenance> {
        self.provenance(self.file_module()?)
    }

    fn file_decls(&self) -> impl Iterator<Item = DeclId> {
        self.file_module()
            .into_iter()
            .flat_map(|module| self.decls(module))
    }

    fn file_functions(&self) -> impl Iterator<Item = (FunctionId, &Function)> {
        self.file_module()
            .into_iter()
            .flat_map(|module| self.functions(module))
    }

    fn file_extern_functions(&self) -> impl Iterator<Item = (ExternFunctionId, &ExternFunction)> {
        self.file_module()
            .into_iter()
            .flat_map(|module| self.extern_functions(module))
    }

    fn file_classes(&self) -> impl Iterator<Item = (ClassId, &Class)> {
        self.file_module()
            .into_iter()
            .flat_map(|module| self.classes(module))
    }

    fn file_comptime_blocks(&self) -> impl Iterator<Item = (ComptimeBlockId, &ComptimeBlock)> {
        self.file_module()
            .into_iter()
            .flat_map(|module| self.comptime_blocks(module))
    }
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;

    use super::*;

    #[test]
    fn the_file_module_is_the_one_module_of_a_lowered_file() {
        let text = "class P { }\nunsafe extern function f() ~> I32;\nfunction main() ~> I32 { 0 }\ncomptime { }";
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", text).unwrap();
        let ast = lower(&backseat_syntax::parse(file, text).unwrap()).unwrap();
        let module = ast.file_module().unwrap();
        assert!(ast.module_path(module).unwrap().is_empty());
        assert_eq!(ast.file_decls().count(), 4);
        assert_eq!(ast.file_functions().count(), 1);
        assert_eq!(ast.file_extern_functions().count(), 1);
        assert_eq!(ast.file_classes().count(), 1);
        assert_eq!(ast.file_comptime_blocks().count(), 1);
        assert_eq!(
            ast.file_provenance()
                .and_then(Provenance::span)
                .map(backseat_base::Span::file),
            Some(file)
        );
    }

    #[test]
    fn a_store_without_modules_has_no_declarations() {
        let ast = Ast::new();
        assert_eq!(ast.file_module(), None);
        assert_eq!(ast.file_provenance(), None);
        assert_eq!(ast.file_decls().count(), 0);
        assert_eq!(ast.file_functions().count(), 0);
        assert_eq!(ast.file_extern_functions().count(), 0);
        assert_eq!(ast.file_classes().count(), 0);
        assert_eq!(ast.file_comptime_blocks().count(), 0);
    }
}
