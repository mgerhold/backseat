//! Programs, functions and local declarations.

use std::collections::BTreeMap;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{BasicBlock, StatementKind, TerminatorKind};
use crate::ty::{Type, TypeHandle};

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
/// The table holds functions with a body ([`Function`]) and extern
/// functions ([`ExternFunction`]), which are declared with their signature
/// and defined outside the program (decision 0017-first-output-slice, §3,
/// §6). Both kinds share one ID space: an extern function is called like
/// every function, through a function constant.
///
/// Entries are added with [`Program::add_function`] and
/// [`Program::add_extern_function`], which return the new entry's ID in
/// insertion order, or at a given ID with [`Program::insert_function`] and
/// [`Program::insert_extern_function`]: the table may have **gaps**, IDs
/// without an entry, since semantic analysis lowers only the functions
/// reachable at runtime and keeps the IDs of its analysis (decision
/// 0033-core-library-and-prelude, §14). A body may refer to functions that are added later, so
/// callers that need forward references can add all functions first and
/// fill in their bodies through [`Program::function_mut`].
///
/// A program may record its **entry function** ([`Program::set_entry`]),
/// which semantic analysis determines: `main` of the module `main` in a
/// project, the file's `main` in a single file (decision
/// 0025-modules-imports-and-the-scheduler, §9). Native code generation
/// calls it from the C `main` wrapper; it is not found by its name. The
/// dump does not show it.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Program {
    /// All entries, indexed by their [`FuncId`]; `None` for a gap.
    entries: Vec<Option<Entry>>,
    /// The entry function, if the program records one
    /// ([`Program::set_entry`]).
    entry: Option<FuncId>,
    /// The names of the types that the program's type constants refer to,
    /// for the dump ([`Program::set_type_name`]).
    type_names: BTreeMap<TypeHandle, String>,
}

/// An entry of the function table of a [`Program`]: a function with a body
/// or an extern function ([`Program::entries`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Entry {
    /// A function with a body.
    Function(Function),
    /// An extern function, without a body.
    Extern(ExternFunction),
}

impl Entry {
    /// The signature of the entry's function.
    fn signature(&self) -> Signature {
        match self {
            Self::Function(function) => function.signature(),
            Self::Extern(function) => function.signature().clone(),
        }
    }
}

impl Program {
    /// Creates a program without functions.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            entry: None,
            type_names: BTreeMap::new(),
        }
    }

    /// Records `id` as the entry function of the program, the function that
    /// a native executable runs (decision
    /// 0025-modules-imports-and-the-scheduler, §9). Nothing is checked
    /// here: native code generation rejects an entry that names no function
    /// with a body or does not have the signature `() ~> I32`.
    pub const fn set_entry(&mut self, id: FuncId) {
        self.entry = Some(id);
    }

    /// The entry function of the program, or `None` if it records none
    /// ([`set_entry`](Self::set_entry)).
    #[must_use]
    pub const fn entry(&self) -> Option<FuncId> {
        self.entry
    }

    /// Names the type that `handle` refers to `name`, for the dump: a type
    /// constant with this handle is dumped as `const <name>: Type`, e.g.
    /// `const I32: Type`, instead of `const type0: Type` (decision
    /// 0020-classes-and-type-values, §13). BIR never looks into a handle;
    /// the names are only shown.
    pub fn set_type_name(&mut self, handle: TypeHandle, name: impl Into<String>) {
        self.type_names.insert(handle, name.into());
    }

    /// The name of the type that `handle` refers to, if
    /// [`set_type_name`](Self::set_type_name) gave it one.
    #[must_use]
    pub fn type_name(&self, handle: TypeHandle) -> Option<&str> {
        self.type_names.get(&handle).map(String::as_str)
    }

    /// Adds `function` and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if all `u32` IDs are in
    /// use.
    pub fn add_function(&mut self, function: Function) -> Result<FuncId, CapacityError> {
        self.add(Entry::Function(function))
    }

    /// Adds the extern function `function` and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if all `u32` IDs are in
    /// use.
    pub fn add_extern_function(
        &mut self,
        function: ExternFunction,
    ) -> Result<FuncId, CapacityError> {
        self.add(Entry::Extern(function))
    }

    /// Adds `entry` and returns its ID.
    fn add(&mut self, entry: Entry) -> Result<FuncId, CapacityError> {
        let id = next_id(self.entries.len()).ok_or(CapacityError::TooManyFunctions)?;
        self.entries.push(Some(entry));
        Ok(FuncId::new(id))
    }

    /// Inserts `function` with the ID `id`, replacing an entry with that ID;
    /// the IDs below it without an entry are gaps.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if the ID cannot be
    /// addressed.
    pub fn insert_function(&mut self, id: FuncId, function: Function) -> Result<(), CapacityError> {
        self.insert(id, Entry::Function(function))
    }

    /// Inserts the extern function `function` with the ID `id`, as
    /// [`insert_function`](Self::insert_function) inserts a function.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if the ID cannot be
    /// addressed.
    pub fn insert_extern_function(
        &mut self,
        id: FuncId,
        function: ExternFunction,
    ) -> Result<(), CapacityError> {
        self.insert(id, Entry::Extern(function))
    }

    /// Inserts `entry` with the ID `id`.
    fn insert(&mut self, id: FuncId, entry: Entry) -> Result<(), CapacityError> {
        let index = position(id.index()).ok_or(CapacityError::TooManyFunctions)?;
        if self.entries.len() <= index {
            self.entries.resize(index.saturating_add(1), None);
        }
        let slot = self
            .entries
            .get_mut(index)
            .ok_or(CapacityError::TooManyFunctions)?;
        *slot = Some(entry);
        Ok(())
    }

    /// The function with a body with ID `id`, or `None` if it does not
    /// exist or is an extern function.
    #[must_use]
    pub fn function(&self, id: FuncId) -> Option<&Function> {
        match self.entries.get(position(id.index())?)?.as_ref()? {
            Entry::Function(function) => Some(function),
            Entry::Extern(_) => None,
        }
    }

    /// Mutable access to the function with a body with ID `id`, or `None`
    /// if it does not exist or is an extern function.
    #[must_use]
    pub fn function_mut(&mut self, id: FuncId) -> Option<&mut Function> {
        match self.entries.get_mut(position(id.index())?)?.as_mut()? {
            Entry::Function(function) => Some(function),
            Entry::Extern(_) => None,
        }
    }

    /// All functions with a body with their IDs, in ID order. Extern
    /// functions are left out ([`extern_functions`](Self::extern_functions)).
    pub fn functions(&self) -> impl Iterator<Item = (FuncId, &Function)> {
        self.entries().filter_map(|(id, entry)| match entry {
            Entry::Function(function) => Some((id, function)),
            Entry::Extern(_) => None,
        })
    }

    /// The extern function with ID `id`, or `None` if it does not exist or
    /// is a function with a body.
    #[must_use]
    pub fn extern_function(&self, id: FuncId) -> Option<&ExternFunction> {
        match self.entries.get(position(id.index())?)?.as_ref()? {
            Entry::Extern(function) => Some(function),
            Entry::Function(_) => None,
        }
    }

    /// All extern functions with their IDs, in ID order.
    pub fn extern_functions(&self) -> impl Iterator<Item = (FuncId, &ExternFunction)> {
        self.entries().filter_map(|(id, entry)| match entry {
            Entry::Extern(function) => Some((id, function)),
            Entry::Function(_) => None,
        })
    }

    /// The signature of the function with ID `id`, a function with a body
    /// or an extern function, or `None` if it does not exist.
    #[must_use]
    pub fn signature(&self, id: FuncId) -> Option<Signature> {
        Some(
            self.entries
                .get(position(id.index())?)?
                .as_ref()?
                .signature(),
        )
    }

    /// All entries with their IDs, in ID order: the functions with a body
    /// and the extern functions together, without the gaps.
    pub fn entries(&self) -> impl Iterator<Item = (FuncId, &Entry)> {
        (0..)
            .map(FuncId::new)
            .zip(&self.entries)
            .filter_map(|(id, entry)| Some((id, entry.as_ref()?)))
    }
}

/// An extern function: a function declared with its name and signature,
/// without a body, and defined outside the program, for example in the C
/// library (decision 0017-first-output-slice, §3, §6).
///
/// Its name is the symbol it refers to, verbatim. Calls of it are ordinary
/// call terminators whose callee is its function constant.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExternFunction {
    /// The name, the symbol of the function.
    name: String,
    /// The parameter types and the return type.
    signature: Signature,
}

impl ExternFunction {
    /// The extern function `name` with the signature `signature`.
    #[must_use]
    pub fn new(name: impl Into<String>, signature: Signature) -> Self {
        Self {
            name: name.into(),
            signature,
        }
    }

    /// The name, the symbol of the function.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The parameter types and the return type.
    #[must_use]
    pub const fn signature(&self) -> &Signature {
        &self.signature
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

    /// Replaces the display name of the function, for a name that is only
    /// known after the function was built.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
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

    /// Replaces every function ID that the function refers to by `map` of
    /// it: those of the function constants, memoized factories and function
    /// types of its operands, locals and checks. The function then refers
    /// to the same functions in a program that numbers them differently.
    pub fn map_func_ids(&mut self, map: impl Fn(FuncId) -> FuncId) {
        let map = &map;
        for local in std::iter::once(&mut self.return_place).chain(&mut self.locals) {
            local.ty = local.ty.map_func_id(map);
        }
        for block in &mut self.blocks {
            for statement in &mut block.statements {
                match &mut statement.kind {
                    StatementKind::Assign { value, .. } => *value = value.map_func_id(map),
                    StatementKind::Check {
                        value, expected, ..
                    } => {
                        *value = value.map_func_id(map);
                        *expected = expected.map_func_id(map);
                    }
                }
            }
            let Some(terminator) = &mut block.terminator else {
                continue;
            };
            let operands = match &mut terminator.kind {
                TerminatorKind::Return => continue,
                TerminatorKind::Call { callee, args, .. } => {
                    *callee = callee.map_func_id(map);
                    args
                }
                TerminatorKind::PathCall { left, args, .. } => {
                    *left = left.map_func_id(map);
                    args
                }
                TerminatorKind::Intrinsic { args, .. }
                | TerminatorKind::Splice { args, .. }
                | TerminatorKind::Class { args, .. } => args,
            };
            for operand in operands {
                *operand = operand.map_func_id(map);
            }
        }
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
    fn inserted_entries_keep_their_ids_with_gaps_between() {
        let mut program = Program::new();
        let main = Function::new("main", [], Type::I32).unwrap();
        let putchar = ExternFunction::new("putchar", Signature::new(vec![Type::I32], Type::I32));
        program.insert_function(FuncId::new(3), main).unwrap();
        program
            .insert_extern_function(FuncId::new(1), putchar)
            .unwrap();
        let ids: Vec<FuncId> = program.entries().map(|(id, _)| id).collect();
        assert_eq!(ids, [FuncId::new(1), FuncId::new(3)]);
        assert!(program.function(FuncId::new(3)).is_some());
        assert!(program.extern_function(FuncId::new(1)).is_some());
        assert!(program.function(FuncId::new(0)).is_none());
        assert!(program.signature(FuncId::new(2)).is_none());
        assert!(program.signature(FuncId::new(7)).is_none());
        // The next added entry follows the highest ID.
        let id = program
            .add_function(Function::new("f", [], Type::I32).unwrap())
            .unwrap();
        assert_eq!(id, FuncId::new(4));
    }

    /// A function that refers to `function` and to the memoized factory
    /// `factory` in every place that can hold a function ID.
    fn referring_to(function: FuncId, factory: FuncId) -> Function {
        use crate::instruction::{Operand, Place, Statement, TerminatorKind};
        use crate::intrinsic::Intrinsic;
        use crate::ty::{CheckPoint, ClassLiteral, ClassStep, Constant, SpliceLiteral};

        let mut unit = Function::with_params(
            "unit",
            [LocalDecl::new(Type::Memoized(factory))],
            Type::Function(function),
        )
        .unwrap();
        let value = Place::new(unit.add_local(Type::Function(function)).unwrap());
        let checked = Place::new(unit.add_local(Type::PerCall).unwrap());
        let result = Place::new(LocalId::RETURN_PLACE);
        let callee = Operand::Constant(Constant::Function(function));
        let memoized = Operand::Constant(Constant::Memoized(factory));
        let kinds = [
            TerminatorKind::Call {
                callee,
                args: vec![memoized, Constant::I32(1).into()],
                destination: result,
                target: BlockId::new(1),
            },
            TerminatorKind::Intrinsic {
                intrinsic: Intrinsic::Inject,
                args: vec![callee],
                destination: result,
                target: BlockId::new(2),
            },
            TerminatorKind::Splice {
                literal: SpliceLiteral::new(0),
                args: vec![memoized],
                destination: result,
                target: BlockId::new(3),
            },
            TerminatorKind::Class {
                literal: ClassLiteral::new(0),
                step: ClassStep::Begin,
                args: vec![callee],
                destination: result,
                target: BlockId::new(4),
            },
            TerminatorKind::PathCall {
                left: callee,
                name: "f".to_owned(),
                name_span: None,
                args: vec![memoized],
                destination: checked,
                target: BlockId::new(5),
            },
            TerminatorKind::Return,
        ];
        for (index, kind) in kinds.into_iter().enumerate() {
            let statements = if index == 0 {
                vec![
                    Statement::assign(value, callee),
                    Statement::check(
                        CheckPoint::new(0),
                        checked,
                        memoized,
                        Type::Function(function),
                    ),
                ]
            } else {
                Vec::new()
            };
            unit.add_block(BasicBlock::with_terminator(
                statements,
                Terminator::new(kind),
            ))
            .unwrap();
        }
        unit
    }

    #[test]
    fn function_ids_are_mapped_everywhere_in_a_function() {
        let mut unit = referring_to(FuncId::new(1), FuncId::new(2));
        unit.map_func_ids(|id| FuncId::new(id.index() + 10));
        assert_eq!(unit, referring_to(FuncId::new(11), FuncId::new(12)));
    }

    #[test]
    fn a_function_can_be_renamed() {
        let mut function = Function::new("unit", [], Type::I32).unwrap();
        function.set_name("comptime@1:1");
        assert_eq!(function.name(), "comptime@1:1");
    }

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
    fn extern_functions_share_the_id_space_with_functions() {
        let mut program = Program::new();
        let putchar = program
            .add_extern_function(ExternFunction::new(
                "putchar",
                Signature::new([Type::I32], Type::I32),
            ))
            .unwrap();
        let main = program
            .add_function(Function::new("main", [], Type::I32).unwrap())
            .unwrap();
        assert_eq!((putchar.index(), main.index()), (0, 1));
        let extern_function = program.extern_function(putchar).unwrap();
        assert_eq!(extern_function.name(), "putchar");
        assert_eq!(
            extern_function.signature(),
            &Signature::new([Type::I32], Type::I32)
        );
        // Each kind is found only by its own accessors.
        assert!(program.function(putchar).is_none());
        assert!(program.function_mut(putchar).is_none());
        assert!(program.extern_function(main).is_none());
        assert_eq!(
            program.functions().map(|(id, _)| id).collect::<Vec<_>>(),
            [main]
        );
        assert_eq!(
            program
                .extern_functions()
                .map(|(id, _)| id)
                .collect::<Vec<_>>(),
            [putchar]
        );
        // Both have a signature.
        assert_eq!(
            program.signature(putchar),
            Some(Signature::new([Type::I32], Type::I32))
        );
        assert_eq!(program.signature(main), Some(Signature::new([], Type::I32)));
        assert_eq!(program.signature(FuncId::new(2)), None);
        assert!(program.extern_function(FuncId::new(2)).is_none());
    }

    #[test]
    fn the_entry_function_is_recorded() {
        let mut program = Program::new();
        assert_eq!(program.entry(), None);
        program
            .add_function(Function::new("helper", [], Type::I32).unwrap())
            .unwrap();
        let main = program
            .add_function(Function::new("main::main", [], Type::I32).unwrap())
            .unwrap();
        program.set_entry(main);
        assert_eq!(program.entry(), Some(main));
        // The dump does not show it.
        let mut without = program.clone();
        without.entry = None;
        assert_eq!(program.dump(), without.dump());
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
