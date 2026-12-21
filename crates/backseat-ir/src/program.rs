//! Programs, functions and local declarations.

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::BasicBlock;
use crate::ty::Type;

/// A table exceeded the number of entries its `u32` IDs can address.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum CapacityError {
    /// The program already has `u32::MAX` functions.
    #[error("a BIR program cannot have more than {} functions", u32::MAX)]
    TooManyFunctions,
    /// The function already has `u32::MAX` locals, or more parameters were
    /// requested than local IDs exist.
    #[error("a BIR function cannot have more than {} locals", u32::MAX)]
    TooManyLocals,
    /// The function already has `u32::MAX` basic blocks.
    #[error("a BIR function cannot have more than {} basic blocks", u32::MAX)]
    TooManyBlocks,
}

/// A BIR program: a table of functions referenced by [`FuncId`].
///
/// Functions are added with [`Program::add_function`], which returns the
/// new function's ID in insertion order. A body may refer to functions that
/// are added later, so callers that need forward references can add all
/// functions first and fill in their bodies through
/// [`Program::function_mut`].
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Program {
    /// All functions, indexed by their [`FuncId`].
    functions: Vec<Function>,
}

impl Program {
    /// Creates a program without functions.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            functions: Vec::new(),
        }
    }

    /// Adds `function` and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if all `u32` IDs are in
    /// use.
    pub fn add_function(&mut self, function: Function) -> Result<FuncId, CapacityError> {
        let id = next_id(self.functions.len()).ok_or(CapacityError::TooManyFunctions)?;
        self.functions.push(function);
        Ok(FuncId::new(id))
    }

    /// The function with ID `id`, or `None` if it does not exist.
    #[must_use]
    pub fn function(&self, id: FuncId) -> Option<&Function> {
        self.functions.get(position(id.index())?)
    }

    /// Mutable access to the function with ID `id`, or `None` if it does not
    /// exist.
    #[must_use]
    pub fn function_mut(&mut self, id: FuncId) -> Option<&mut Function> {
        self.functions.get_mut(position(id.index())?)
    }

    /// All functions with their IDs, in ID order.
    pub fn functions(&self) -> impl Iterator<Item = (FuncId, &Function)> {
        (0..).map(FuncId::new).zip(&self.functions)
    }
}

/// A function: name, typed locals and basic blocks.
///
/// The locals start with the return place [`LocalId::RETURN_PLACE`] (`%0`),
/// followed by one local per parameter (`%1` to `%n`), followed by all other
/// locals. The signature is given by these locals: the parameter types are
/// the types of `%1` to `%n`, the return type is the type of `%0`.
///
/// Execution starts at the entry block [`BlockId::ENTRY`] (`bb0`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Function {
    /// Display name, used by the dump and for later symbol generation.
    name: String,
    /// Number of parameters; the parameters are the locals `%1` to `%n`.
    param_count: u32,
    /// Declaration of the return place `%0`.
    return_place: LocalDecl,
    /// All other locals: local `%k` is at position `k - 1`, so the
    /// parameters come first.
    locals: Vec<LocalDecl>,
    /// All basic blocks, indexed by their [`BlockId`].
    blocks: Vec<BasicBlock>,
}

impl Function {
    /// Creates a function with the given parameter and return types, no
    /// other locals and no basic blocks. The parameters have no names; see
    /// [`with_params`](Self::with_params).
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyLocals`] if the return place and the
    /// parameters do not fit into the `u32` local IDs.
    pub fn new(
        name: impl Into<String>,
        params: impl IntoIterator<Item = Type>,
        return_type: Type,
    ) -> Result<Self, CapacityError> {
        Self::with_params(name, params.into_iter().map(LocalDecl::new), return_type)
    }

    /// Creates a function with the given parameter locals and return type,
    /// no other locals and no basic blocks. A parameter local may carry the
    /// parameter's source name ([`LocalDecl::named`]), which the
    /// [dump](Program::dump) shows.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyLocals`] if the return place and the
    /// parameters do not fit into the `u32` local IDs.
    pub fn with_params(
        name: impl Into<String>,
        params: impl IntoIterator<Item = LocalDecl>,
        return_type: Type,
    ) -> Result<Self, CapacityError> {
        let locals: Vec<LocalDecl> = params.into_iter().collect();
        // The last parameter has the ID `param_count`.
        let param_count = next_id(locals.len()).ok_or(CapacityError::TooManyLocals)?;
        Ok(Self {
            name: name.into(),
            param_count,
            return_place: LocalDecl::new(return_type),
            locals,
            blocks: Vec::new(),
        })
    }

    /// Display name of the function.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return type: the type of the return place.
    #[must_use]
    pub const fn return_type(&self) -> Type {
        self.return_place.ty()
    }

    /// The parameter locals `%1` to `%n`, in order.
    pub fn params(&self) -> impl Iterator<Item = LocalId> {
        (1..=self.param_count).map(LocalId::new)
    }

    /// The parameter types, in order.
    pub fn param_types(&self) -> impl Iterator<Item = Type> {
        self.locals
            .iter()
            .zip(0..self.param_count)
            .map(|(local, _)| local.ty())
    }

    /// The signature: the parameter types and the return type.
    #[must_use]
    pub fn signature(&self) -> Signature {
        Signature::new(self.param_types(), self.return_type())
    }

    /// Adds a local that is neither the return place nor a parameter and
    /// returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyLocals`] if all `u32` IDs are in use.
    pub fn add_local(&mut self, ty: Type) -> Result<LocalId, CapacityError> {
        // The return place `%0` precedes the stored locals.
        let id = self
            .locals
            .len()
            .checked_add(1)
            .and_then(next_id)
            .ok_or(CapacityError::TooManyLocals)?;
        self.locals.push(LocalDecl::new(ty));
        Ok(LocalId::new(id))
    }

    /// The local with ID `id`, or `None` if it does not exist.
    #[must_use]
    pub fn local(&self, id: LocalId) -> Option<&LocalDecl> {
        match id.index().checked_sub(1) {
            None => Some(&self.return_place),
            Some(index) => self.locals.get(position(index)?),
        }
    }

    /// All locals with their IDs, in ID order, starting with the return
    /// place.
    pub fn locals(&self) -> impl Iterator<Item = (LocalId, &LocalDecl)> {
        (0..)
            .map(LocalId::new)
            .zip(std::iter::once(&self.return_place).chain(&self.locals))
    }

    /// Adds `block` and returns its ID. The first block added is the entry
    /// block.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyBlocks`] if all `u32` IDs are in use.
    pub fn add_block(&mut self, block: BasicBlock) -> Result<BlockId, CapacityError> {
        let id = next_id(self.blocks.len()).ok_or(CapacityError::TooManyBlocks)?;
        self.blocks.push(block);
        Ok(BlockId::new(id))
    }

    /// The block with ID `id`, or `None` if it does not exist.
    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&BasicBlock> {
        self.blocks.get(position(id.index())?)
    }

    /// Mutable access to the block with ID `id`, or `None` if it does not
    /// exist.
    #[must_use]
    pub fn block_mut(&mut self, id: BlockId) -> Option<&mut BasicBlock> {
        self.blocks.get_mut(position(id.index())?)
    }

    /// All basic blocks with their IDs, in ID order, starting with the entry
    /// block.
    pub fn blocks(&self) -> impl Iterator<Item = (BlockId, &BasicBlock)> {
        (0..).map(BlockId::new).zip(&self.blocks)
    }
}

/// The signature of a function: its parameter types and its return type.
///
/// A table of signatures, indexed by [`FuncId`], is what
/// [`Function::validate`] needs to know about the functions that a function
/// calls, without their bodies.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Signature {
    /// The parameter types, in order.
    params: Vec<Type>,
    /// The return type.
    return_type: Type,
}

impl Signature {
    /// The signature with the parameter types `params` and the return type
    /// `return_type`.
    #[must_use]
    pub fn new(params: impl IntoIterator<Item = Type>, return_type: Type) -> Self {
        Self {
            params: params.into_iter().collect(),
            return_type,
        }
    }

    /// The parameter types, in order.
    #[must_use]
    pub fn params(&self) -> &[Type] {
        &self.params
    }

    /// The return type.
    #[must_use]
    pub const fn return_type(&self) -> Type {
        self.return_type
    }
}

/// Declaration of a local: its type and, for a parameter, optionally the
/// name of the parameter in the source.
///
/// The name is debug information for the [dump](Program::dump) only: BIR
/// refers to locals by [`LocalId`], and no rule of the validator, the
/// interpreter or code generation depends on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LocalDecl {
    /// Type of the values the local holds.
    ty: Type,
    /// The source name of the local, if it has one.
    name: Option<String>,
}

impl LocalDecl {
    /// Declares a local of type `ty` without a name.
    #[must_use]
    pub const fn new(ty: Type) -> Self {
        Self { ty, name: None }
    }

    /// Declares a local of type `ty` with the source name `name`, such as
    /// the parameter `c` of `function f(c: I32) ~> I32`.
    #[must_use]
    pub fn named(ty: Type, name: impl Into<String>) -> Self {
        Self {
            ty,
            name: Some(name.into()),
        }
    }

    /// Type of the values the local holds.
    #[must_use]
    pub const fn ty(&self) -> Type {
        self.ty
    }

    /// The source name of the local, or `None` if it has none.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

/// The `u32` ID of the next entry of a table with `len` entries, or `None` if
/// the table is full.
fn next_id(len: usize) -> Option<u32> {
    u32::try_from(len).ok()
}

/// The vector position of the entry with the `u32` ID `index`.
pub(crate) fn position(index: u32) -> Option<usize> {
    usize::try_from(index).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::Terminator;

    #[test]
    fn functions_get_ids_in_insertion_order() {
        let mut program = Program::new();
        let first = program
            .add_function(Function::new("first", [], Type::I32).unwrap())
            .unwrap();
        let second = program
            .add_function(Function::new("second", [], Type::I32).unwrap())
            .unwrap();
        assert_eq!((first.index(), second.index()), (0, 1));
        let names: Vec<_> = program
            .functions()
            .map(|(id, function)| (id, function.name()))
            .collect();
        assert_eq!(names, [(first, "first"), (second, "second")]);
        assert!(program.function(FuncId::new(2)).is_none());
    }

    #[test]
    fn function_bodies_can_be_filled_in_later() {
        let mut program = Program::new();
        let id = program
            .add_function(Function::new("f", [], Type::I32).unwrap())
            .unwrap();
        let function = program.function_mut(id).unwrap();
        let entry = function.add_block(BasicBlock::new()).unwrap();
        function.block_mut(entry).unwrap().terminator = Some(Terminator::return_());
        assert_eq!(entry, BlockId::ENTRY);
        let block = program.function(id).unwrap().block(entry).unwrap();
        assert_eq!(block.terminator, Some(Terminator::return_()));
        assert!(program.function_mut(FuncId::new(1)).is_none());
    }

    #[test]
    fn signature_locals_come_first() {
        let mut function = Function::new("f", [Type::I32, Type::I32], Type::I32).unwrap();
        let other = function.add_local(Type::I32).unwrap();
        assert_eq!(function.return_type(), Type::I32);
        assert_eq!(
            function.params().collect::<Vec<_>>(),
            [LocalId::new(1), LocalId::new(2)]
        );
        assert_eq!(function.param_types().collect::<Vec<_>>(), [Type::I32; 2]);
        let signature = function.signature();
        assert_eq!(signature, Signature::new([Type::I32; 2], Type::I32));
        assert_eq!(signature.params(), [Type::I32; 2]);
        assert_eq!(signature.return_type(), Type::I32);
        assert_eq!(other, LocalId::new(3));
        assert_eq!(function.locals().count(), 4);
        assert_eq!(function.local(other).map(LocalDecl::ty), Some(Type::I32));
        assert!(function.local(LocalId::new(4)).is_none());
    }

    #[test]
    fn parameters_can_carry_their_source_names() {
        let function = Function::with_params(
            "f",
            [LocalDecl::named(Type::I32, "c"), LocalDecl::new(Type::Unit)],
            Type::I32,
        )
        .unwrap();
        let names: Vec<_> = function
            .params()
            .map(|param| function.local(param).and_then(LocalDecl::name))
            .collect();
        assert_eq!(names, [Some("c"), None]);
        assert_eq!(
            function.signature(),
            Signature::new([Type::I32, Type::Unit], Type::I32)
        );
    }

    #[test]
    fn blocks_get_ids_in_insertion_order() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        let entry = function.add_block(BasicBlock::new()).unwrap();
        let next = function.add_block(BasicBlock::new()).unwrap();
        assert_eq!((entry, next), (BlockId::ENTRY, BlockId::new(1)));
        assert_eq!(function.blocks().count(), 2);
        assert!(function.block(BlockId::new(2)).is_none());
        assert!(function.block_mut(BlockId::new(2)).is_none());
    }

    #[test]
    fn capacity_errors_name_the_table() {
        assert_eq!(
            CapacityError::TooManyBlocks.to_string(),
            "a BIR function cannot have more than 4294967295 basic blocks"
        );
    }
}
