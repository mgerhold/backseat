//! The scope of a file: the functions it declares.

use std::collections::HashMap;

use backseat_ast::{Ast, FunctionId};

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
