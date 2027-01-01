//! Lowering of BIR programs to verified LLVM modules.
//!
//! The lowering scheme is documented on [`lower_program`].

use std::collections::HashMap;
use std::fmt::Display;

use backseat_base::Target;
use backseat_ir::{
    BlockId, Constant, Entry, ExternFunction, FuncId, Function, LocalId, Operand, Place, Program,
    StatementKind, Terminator, TerminatorKind, Type, ValidationError,
};
use inkwell::basic_block::BasicBlock as LlvmBlock;
use inkwell::builder::Builder;
use inkwell::context::Context;
use inkwell::intrinsics::Intrinsic;
use inkwell::module::{Linkage, Module};
use inkwell::types::{BasicMetadataTypeEnum, FunctionType, IntType};
use inkwell::values::{BasicMetadataValueEnum, FunctionValue, IntValue, PointerValue};

use crate::target_machine::{TargetMachine, TargetMachineError};
use crate::{VerificationError, verify_module};

/// The LLVM name of the Backseat `main` function (decision 0006, §3).
const BACKSEAT_MAIN_SYMBOL: &str = "backseat.main";

/// The LLVM name of the generated C-ABI entry-point wrapper (decision 0006, §1).
const ENTRY_POINT_SYMBOL: &str = "main";

/// The LLVM intrinsic that the body of a function involving `TokenSequence` or `Type` calls
/// (decision 0016, §2; decision 0020, §6), and the overflowing path of an arithmetic intrinsic
/// (decision 0033, §5).
const TRAP_INTRINSIC: &str = "llvm.trap";

/// The LLVM intrinsic of a checked signed addition (decision 0033, §5).
const SIGNED_ADD_WITH_OVERFLOW: &str = "llvm.sadd.with.overflow";

/// The LLVM intrinsic of a checked signed subtraction, also of a negation `0 - x` (decision
/// 0033, §5).
const SIGNED_SUB_WITH_OVERFLOW: &str = "llvm.ssub.with.overflow";

/// The LLVM intrinsic of a checked signed multiplication (decision 0033, §5).
const SIGNED_MUL_WITH_OVERFLOW: &str = "llvm.smul.with.overflow";

/// Owns the LLVM state that lowered modules live in.
///
/// Create one context per compilation and pass it to [`lower_program`]; the returned
/// [`LlvmModule`] borrows it. A context is not thread-safe and cannot be sent to another thread.
#[derive(Debug)]
pub struct LlvmContext {
    /// The underlying LLVM context.
    context: Context,
}

impl LlvmContext {
    /// Creates a new, empty LLVM context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            context: Context::create(),
        }
    }
}

impl Default for LlvmContext {
    fn default() -> Self {
        Self::new()
    }
}

/// A verified LLVM module produced by [`lower_program`].
///
/// The module has passed the LLVM verifier; an unverified module is never returned. It keeps
/// the target machine that it was created for, which emits its object code (see
/// [`object_code`](Self::object_code) and [`write_object`](Self::write_object)).
#[derive(Debug)]
pub struct LlvmModule<'ctx> {
    /// The verified LLVM module.
    pub(crate) module: Module<'ctx>,
    /// The target machine whose triple and data layout the module carries.
    pub(crate) machine: TargetMachine,
}

impl LlvmModule<'_> {
    /// The textual LLVM IR of the module, e.g. for snapshot tests and `backseat dump llvm-ir`.
    ///
    /// The text is deterministic for the same program, target and module name. The target
    /// triple and data layout it contains come from the explicit target, never from the host.
    #[must_use]
    pub fn llvm_ir(&self) -> String {
        self.module.print_to_string().to_string()
    }
}

/// Lowering a BIR program to LLVM IR failed.
///
/// Lowering checked BIR fails only because of a compiler bug, so the caller reports every
/// variant as an internal compiler error. The messages describe the problem without the prefix
/// `internal compiler error: `; only the level that reports the error adds it, once (the
/// driver's `InternalError::Lowering`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoweringError {
    /// The program violates structural BIR rules; see [`Program::validate`].
    #[error("cannot lower an invalid BIR program: {}", join(.errors))]
    InvalidProgram {
        /// Every violation reported by the validator.
        errors: Vec<ValidationError>,
    },
    /// The program records no entry function ([`Program::entry`]), or its entry names no
    /// function with a body, so the entry-point wrapper cannot be generated.
    #[error("cannot lower a program without a `main` function")]
    MissingMain,
    /// The entry function does not have the signature `() ~> I32` that the entry-point wrapper
    /// calls.
    #[error("cannot lower `main` ({function}): its signature must be `() ~> I32`")]
    InvalidMainSignature {
        /// The entry function.
        function: FuncId,
    },
    /// A function has a parameter or return type that lowering does not support yet, or an
    /// extern function has a parameter or return type without a C counterpart.
    #[error("cannot lower {function}: parameters and return values of type {ty} are not supported")]
    UnsupportedSignature {
        /// The function with the unsupported signature.
        function: FuncId,
        /// The unsupported parameter or return type.
        ty: Type,
    },
    /// LLVM did not add a function under the requested name, e.g. because two functions have
    /// the same name or the name contains a NUL character. This is an internal error: name
    /// resolution rejects duplicate functions.
    #[error("LLVM renamed the function `{expected}` to `{actual}`")]
    SymbolRenamed {
        /// The requested LLVM name.
        expected: String,
        /// The name LLVM gave the function.
        actual: String,
    },
    /// The LLVM target machine for the target could not be created.
    #[error(transparent)]
    TargetMachine(#[from] TargetMachineError),
    /// The LLVM verifier rejected the generated module.
    #[error(transparent)]
    Verification(#[from] VerificationError),
    /// An internal invariant of the lowering was violated, e.g. an LLVM builder operation
    /// failed. This indicates a compiler bug.
    #[error("{message}")]
    Internal {
        /// Description of the violated invariant.
        message: String,
    },
}

/// Joins validation errors with `"; "` for [`LoweringError::InvalidProgram`].
fn join(errors: &[ValidationError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Creates a [`LoweringError::Internal`] from any error message.
fn internal(message: impl Display) -> LoweringError {
    LoweringError::Internal {
        message: message.to_string(),
    }
}

/// Lowers `program` to a verified LLVM module for `target`.
///
/// The module is created in `context` and named `module_name`, which LLVM also uses as the
/// source file name; pass the source file's name without directories (decision 0006, §5). The
/// module carries the target triple and data layout of `target`.
///
/// # Lowering scheme
///
/// - Each BIR function becomes an LLVM function with internal linkage, the C calling convention
///   and no function attributes, named after the BIR function. The entry function that the
///   program records ([`Program::entry`]) is named `backseat.main` instead, and a C-ABI wrapper
///   `define i32 @main()` with external linkage calls it and returns its result. The entry
///   function is never found by its name. This wrapper is the only externally visible symbol
///   that the module defines (`docs/decisions/0006-entry-point-and-linking.md`, §1 and §3, as
///   amended by `docs/decisions/0025-modules-imports-and-the-scheduler.md`, §9). Any renaming
///   by LLVM (e.g. `answer.1` for a second function named `answer`) is reported as
///   [`LoweringError::SymbolRenamed`]. A static function of a class is such a function, named
///   by its path, e.g. `define internal i32 @"Point::seen"()`; `::` cannot occur in the name
///   of any other function or extern function, so it collides with none of them, and
///   `Point::main` is not the Backseat `main`
///   (`docs/decisions/0020-classes-and-type-values.md`, §13). In a project, semantic analysis
///   puts the module path into every BIR name (`define internal i32 @"census::count"()`,
///   `@"main::helper"`), so no internal symbol is a plain C name there.
/// - Each extern function becomes an LLVM declaration (no body) with external linkage, default
///   visibility and the C calling convention of the target, under its verbatim name, e.g.
///   `declare i32 @putchar(i32)` (`docs/decisions/0017-first-output-slice.md`, §6). Semantic
///   analysis merges the declarations of one C function in several modules of a project into
///   one extern function, so two extern functions with one name are a renaming as well. `I32` is C
///   `int` (`i32`), and a `Unit` return type is `void`; any other parameter or return type has
///   no C counterpart and is reported as [`LoweringError::UnsupportedSignature`]. Extern
///   functions are declared whether or not the program calls them, and a call of one is an
///   ordinary call. The linker resolves them against the C library; a symbol that no linked
///   library defines is reported by the linker, not here.
/// - `I32` maps to `i32`. Values of a function reference type ([`Type::Function`]) carry no data,
///   so locals of such a type get no storage and assignments to them are dropped. Parameters and
///   return values of such a type are not supported yet.
/// - `Unit` is erased: a function that returns [`Type::Unit`] returns `void`, parameters of type
///   `Unit` are left out of the LLVM signature, and unit arguments are left out of calls. Unit
///   locals (the return place of such a function included) get no storage, assignments to them
///   are dropped, and the result of a call of a unit function is not stored (it has none).
/// - `TokenSequence` has no runtime representation (decision 0016, §2). A function that
///   *involves* it, because its return type, a parameter or another local has the type
///   [`Type::TokenSequence`] or an instruction uses a [`Constant::TokenSequence`], keeps its
///   place in the module but gets a body that only traps: a call of `llvm.trap` followed by
///   `unreachable`. So does a function that calls a compile-time-only intrinsic
///   ([`Intrinsic::is_compile_time_only`](backseat_ir::Intrinsic::is_compile_time_only);
///   decision 0015, §5, as amended by decision 0033, §5). A `TokenSequence` return type is lowered as `void`, and a `TokenSequence`
///   parameter is left out like a unit parameter. Semantic analysis guarantees that the native
///   program never executes such a function (`E0048`); a function that merely calls a function
///   returning another type is lowered normally.
/// - `Type`, the type of types, has no runtime representation either (decision 0020, §6). A
///   function whose return type, parameter or other local has the type [`Type::Type`], or one
///   of whose instructions uses a [`Constant::Type`], gets the same trapping body, and a `Type`
///   return type is lowered as `void` and a `Type` parameter left out, as for `TokenSequence`.
/// - Values known per call (decision 0029, §8) exist only in compile-time-only functions, which
///   never run natively (decision 0016, §2): a function with a local of type
///   [`Type::PerCall`] or [`Type::Spliceable`], a check ([`StatementKind::Check`]) or a
///   dependent path call ([`TerminatorKind::PathCall`]) gets the trapping body as well.
/// - Every local `%k` of type `I32` (the return place `%0`, the parameters and all other locals)
///   gets an `alloca` named `_k` in an extra entry block `start`, which also stores each incoming
///   parameter `argk` in its local and then branches to `bb0`. The extra block is needed because
///   LLVM's entry block must not have predecessors, while a BIR terminator may jump back to
///   `bb0`. LLVM can promote the allocas to SSA values later.
/// - The arithmetic intrinsics are not compile-time-only: native code implements them (decision
///   0033, §5). A call of `add_i32`, `sub_i32` or `mul_i32` calls
///   `llvm.sadd.with.overflow.i32`, `llvm.ssub.with.overflow.i32` or
///   `llvm.smul.with.overflow.i32` with its operands, and `neg_i32` calls
///   `llvm.ssub.with.overflow.i32` with `0` and its operand. The overflow flag branches to a block
///   `overflow`, which calls `llvm.trap` followed by `unreachable`; otherwise a block
///   `no_overflow` stores the result in the destination and branches to the call's target
///   block. Only the overflowing path traps, so on x86-64 Linux a process that overflows ends
///   by `SIGILL` (decision 0033, §6), and a function that calls only arithmetic intrinsics is
///   lowered normally.
/// - Each BIR block `bbk` becomes an LLVM block `bbk`. An assignment becomes a `store`, `return`
///   loads the return place and returns it (`ret void` in a unit function), and a call
///   terminator becomes an LLVM `call` whose result is stored in the destination, followed by a
///   branch to the call's target block. An operand that copies a place loads its local.
///
/// # Validation
///
/// The program does not have to be validated beforehand: this function runs
/// [`Program::validate`] first and reports violations as [`LoweringError::InvalidProgram`]. It
/// does not perform semantic checks such as initialization or entry-point validation beyond
/// what the wrapper needs: the program must record an entry function with a body and the
/// signature `() ~> I32`.
///
/// # Errors
///
/// - [`LoweringError::InvalidProgram`] if the program violates structural BIR rules.
/// - [`LoweringError::MissingMain`] or [`LoweringError::InvalidMainSignature`] if the entry-point
///   wrapper cannot be generated. These cases are normally reported earlier by the entry-point
///   check of semantic analysis.
/// - [`LoweringError::UnsupportedSignature`] if a function has a parameter or return value of a
///   function reference type, or an extern function has a parameter or return value without a C
///   counterpart (anything but `I32`, and `Unit` as the return type).
/// - [`LoweringError::SymbolRenamed`] if two functions get the same LLVM name.
/// - [`LoweringError::TargetMachine`] if the LLVM target machine cannot be created.
/// - [`LoweringError::Verification`] if the LLVM verifier rejects the module.
/// - [`LoweringError::Internal`] if an internal invariant is violated.
pub fn lower_program<'ctx>(
    context: &'ctx LlvmContext,
    program: &Program,
    target: Target,
    module_name: &str,
) -> Result<LlvmModule<'ctx>, LoweringError> {
    program
        .validate()
        .map_err(|errors| LoweringError::InvalidProgram { errors })?;
    let main = entry_function(program)?;
    let machine = TargetMachine::new(target)?;
    let module = machine.create_module(&context.context, module_name);
    Lowerer::new(&context.context, &module, program).lower(main)?;
    verify_module(&module)?;
    Ok(LlvmModule { module, machine })
}

/// The entry function that `program` records, checked that the entry-point wrapper can call it.
fn entry_function(program: &Program) -> Result<FuncId, LoweringError> {
    let id = program.entry().ok_or(LoweringError::MissingMain)?;
    let main = program.function(id).ok_or(LoweringError::MissingMain)?;
    if main.param_types().next().is_some() || main.return_type() != Type::I32 {
        return Err(LoweringError::InvalidMainSignature { function: id });
    }
    Ok(id)
}

/// Checks that LLVM gave `function` exactly the name `expected`.
fn check_name(function: FunctionValue<'_>, expected: &str) -> Result<(), LoweringError> {
    let actual = function.get_name().to_bytes();
    if actual == expected.as_bytes() {
        Ok(())
    } else {
        Err(LoweringError::SymbolRenamed {
            expected: expected.to_owned(),
            actual: String::from_utf8_lossy(actual).into_owned(),
        })
    }
}

/// The LLVM name of the storage of `local`.
fn local_name(local: LocalId) -> String {
    format!("_{}", local.index())
}

/// The state shared by the lowering of all functions of one program.
struct Lowerer<'a, 'ctx> {
    /// The LLVM context of the module.
    context: &'ctx Context,
    /// The module that receives the functions.
    module: &'a Module<'ctx>,
    /// The instruction builder.
    builder: Builder<'ctx>,
    /// The program being lowered.
    program: &'a Program,
    /// The LLVM function of each BIR function and extern function by its [`FuncId`], which
    /// may have gaps (decision 0033-core-library-and-prelude, §14); filled by
    /// [`declare_functions`](Self::declare_functions).
    functions: HashMap<FuncId, FunctionValue<'ctx>>,
}

impl<'a, 'ctx> Lowerer<'a, 'ctx> {
    /// Creates a lowerer that adds the functions of `program` to `module`.
    fn new(context: &'ctx Context, module: &'a Module<'ctx>, program: &'a Program) -> Self {
        Self {
            context,
            module,
            builder: context.create_builder(),
            program,
            functions: HashMap::new(),
        }
    }

    /// The LLVM type of `I32`.
    fn i32_type(&self) -> IntType<'ctx> {
        self.context.i32_type()
    }

    /// Lowers all functions of the program and adds the entry-point wrapper, which calls the
    /// Backseat `main` function `main`.
    fn lower(mut self, main: FuncId) -> Result<(), LoweringError> {
        self.declare_functions(main)?;
        for (id, function) in self.program.functions() {
            self.define_function(function, self.function(id)?)?;
        }
        self.define_entry_point(main)
    }

    /// Adds an LLVM function declaration for every BIR function and every extern function, in
    /// [`FuncId`] order.
    fn declare_functions(&mut self, main: FuncId) -> Result<(), LoweringError> {
        for (id, entry) in self.program.entries() {
            let value = match entry {
                Entry::Function(function) => self.declare_function(id, function, main)?,
                Entry::Extern(function) => self.declare_extern_function(id, function)?,
            };
            self.functions.insert(id, value);
        }
        Ok(())
    }

    /// Adds the LLVM function of the BIR function `function` with ID `id`, with internal
    /// linkage; `main` is the ID of the Backseat `main` function.
    fn declare_function(
        &self,
        id: FuncId,
        function: &Function,
        main: FuncId,
    ) -> Result<FunctionValue<'ctx>, LoweringError> {
        let mut param_types: Vec<BasicMetadataTypeEnum<'ctx>> = Vec::new();
        for ty in function.param_types() {
            // Unit parameters are erased.
            if let Some(ty) = self.signature_type(id, ty)? {
                param_types.push(ty.into());
            }
        }
        let return_type = self.signature_type(id, function.return_type())?;
        let fn_type: FunctionType<'ctx> = return_type.map_or_else(
            || self.context.void_type().fn_type(&param_types, false),
            |return_type| return_type.fn_type(&param_types, false),
        );
        let name = if id == main {
            BACKSEAT_MAIN_SYMBOL
        } else {
            function.name()
        };
        let value = self
            .module
            .add_function(name, fn_type, Some(Linkage::Internal));
        check_name(value, name)?;
        Ok(value)
    }

    /// Adds the LLVM declaration of the extern function `function` with ID `id`: external
    /// linkage, default visibility and the C calling convention, under its verbatim name
    /// (decision 0017-first-output-slice, §6).
    fn declare_extern_function(
        &self,
        id: FuncId,
        function: &ExternFunction,
    ) -> Result<FunctionValue<'ctx>, LoweringError> {
        let signature = function.signature();
        let unsupported = |ty| LoweringError::UnsupportedSignature { function: id, ty };
        let param_types = signature
            .params()
            .iter()
            .map(|&ty| match ty {
                Type::I32 => Ok(self.i32_type().into()),
                Type::Unit
                | Type::TokenSequence
                | Type::Type
                | Type::Function(_)
                | Type::Memoized(_)
                | Type::PerCall
                | Type::Spliceable => Err(unsupported(ty)),
            })
            .collect::<Result<Vec<BasicMetadataTypeEnum<'ctx>>, _>>()?;
        let fn_type = match signature.return_type() {
            Type::I32 => self.i32_type().fn_type(&param_types, false),
            Type::Unit => self.context.void_type().fn_type(&param_types, false),
            ty @ (Type::TokenSequence
            | Type::Type
            | Type::Function(_)
            | Type::Memoized(_)
            | Type::PerCall
            | Type::Spliceable) => {
                return Err(unsupported(ty));
            }
        };
        // A new LLVM function has the C calling convention and default visibility.
        let value = self
            .module
            .add_function(function.name(), fn_type, Some(Linkage::External));
        check_name(value, function.name())?;
        Ok(value)
    }

    /// The LLVM type of a parameter or the return value of `function`, or `None` for `Unit`,
    /// `TokenSequence` and `Type`, which are erased.
    fn signature_type(
        &self,
        function: FuncId,
        ty: Type,
    ) -> Result<Option<IntType<'ctx>>, LoweringError> {
        match ty {
            Type::I32 => Ok(Some(self.i32_type())),
            Type::Unit | Type::TokenSequence | Type::Type | Type::Memoized(_) => Ok(None),
            // The validator rejects the types of values known per call in signatures.
            Type::Function(_) | Type::PerCall | Type::Spliceable => {
                Err(LoweringError::UnsupportedSignature { function, ty })
            }
        }
    }

    /// Generates the body of `value` from the BIR function `function`.
    fn define_function(
        &self,
        function: &Function,
        value: FunctionValue<'ctx>,
    ) -> Result<(), LoweringError> {
        let start = self.context.append_basic_block(value, "start");
        if is_compile_time_only(function) {
            return self.define_trap(start);
        }
        let blocks: Vec<LlvmBlock<'ctx>> = function
            .blocks()
            .map(|(id, _)| self.context.append_basic_block(value, &id.to_string()))
            .collect();
        let body = FunctionBody {
            lowerer: self,
            function,
            slots: self.allocate_locals(function, start)?,
            blocks,
            return_type: function.return_type(),
        };
        body.store_params(function, value)?;
        body.branch(BlockId::ENTRY)?;
        for ((_, block), &llvm_block) in function.blocks().zip(&body.blocks) {
            self.builder.position_at_end(llvm_block);
            for statement in &block.statements {
                match statement.kind {
                    StatementKind::Assign { place, value } => body.assign(place, value)?,
                    // A function that checks a value known per call is lowered as a trap.
                    StatementKind::Check { check, .. } => {
                        return Err(internal(format!("the check {check} cannot be lowered")));
                    }
                }
            }
            let terminator = block
                .terminator
                .as_ref()
                .ok_or_else(|| internal("a basic block has no terminator"))?;
            body.terminator(terminator)?;
        }
        Ok(())
    }

    /// Fills the block `start`, the only block of a function involving `TokenSequence` or
    /// `Type`, with a call of `llvm.trap` followed by `unreachable`.
    fn define_trap(&self, start: LlvmBlock<'ctx>) -> Result<(), LoweringError> {
        self.builder.position_at_end(start);
        self.build_trap()
    }

    /// Adds a call of `llvm.trap` followed by `unreachable` at the position of the builder.
    fn build_trap(&self) -> Result<(), LoweringError> {
        let trap = Intrinsic::find(TRAP_INTRINSIC)
            .and_then(|trap| trap.get_declaration(self.module, &[]))
            .ok_or_else(|| internal(format!("the intrinsic `{TRAP_INTRINSIC}` is missing")))?;
        self.builder.build_call(trap, &[], "").map_err(internal)?;
        self.builder.build_unreachable().map_err(internal)?;
        Ok(())
    }

    /// Allocates storage for every local of `function` in the block `start` and leaves the
    /// builder positioned at its end.
    fn allocate_locals(
        &self,
        function: &Function,
        start: LlvmBlock<'ctx>,
    ) -> Result<Vec<Option<PointerValue<'ctx>>>, LoweringError> {
        self.builder.position_at_end(start);
        function
            .locals()
            .map(|(local, decl)| match decl.ty() {
                Type::I32 => self
                    .builder
                    .build_alloca(self.i32_type(), &local_name(local))
                    .map(Some)
                    .map_err(internal),
                Type::Unit
                | Type::TokenSequence
                | Type::Type
                | Type::Function(_)
                | Type::Memoized(_)
                | Type::PerCall
                | Type::Spliceable => Ok(None),
            })
            .collect()
    }

    /// Adds the C-ABI wrapper `i32 main()`, which calls the Backseat `main` function `main` and
    /// returns its result (decision 0006, §1).
    fn define_entry_point(&self, main: FuncId) -> Result<(), LoweringError> {
        let callee = self.function(main)?;
        let wrapper = self.module.add_function(
            ENTRY_POINT_SYMBOL,
            self.i32_type().fn_type(&[], false),
            Some(Linkage::External),
        );
        check_name(wrapper, ENTRY_POINT_SYMBOL)?;
        self.builder
            .position_at_end(self.context.append_basic_block(wrapper, "start"));
        let result = self
            .builder
            .build_call(callee, &[], "result")
            .map_err(internal)?
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| internal("the Backseat `main` returns no value"))?;
        self.builder.build_return(Some(&result)).map_err(internal)?;
        Ok(())
    }

    /// The LLVM function of the BIR function `id`.
    fn function(&self, id: FuncId) -> Result<FunctionValue<'ctx>, LoweringError> {
        self.functions
            .get(&id)
            .copied()
            .ok_or_else(|| internal(format!("unknown function {id}")))
    }
}

/// Whether `function` involves a compile-time-only type, `TokenSequence` (decision 0016, §2),
/// `Type` (decision 0020, §6) or a memoized factory (decision 0022, §8): its return type, a
/// parameter or another local has the type, or a
/// statement or terminator uses a constant of it; or whether it calls a compile-time-only
/// intrinsic (decision 0015, §5), or splices (decision 0021, §5); or whether it checks
/// a value known per call or calls a dependent path (decision 0029, §8). Such a function is
/// lowered with a body that traps. A call of an arithmetic intrinsic, which is not
/// compile-time-only (decision 0033, §5), does not make a function compile-time-only.
fn is_compile_time_only(function: &Function) -> bool {
    let is_tokens = |operand: &Operand| {
        matches!(
            operand,
            Operand::Constant(
                Constant::TokenSequence(_) | Constant::Type(_) | Constant::Memoized(_)
            )
        )
    };
    function
        .locals()
        .any(|(_, decl)| decl.ty().is_compile_time_only())
        || function.blocks().any(|(_, block)| {
            block
                .statements
                .iter()
                .any(|statement| match &statement.kind {
                    StatementKind::Assign { value, .. } => is_tokens(value),
                    StatementKind::Check { .. } => true,
                })
                || block
                    .terminator
                    .as_ref()
                    .is_some_and(|terminator| match &terminator.kind {
                        TerminatorKind::Return => false,
                        TerminatorKind::Call { callee, args, .. } => {
                            is_tokens(callee) || args.iter().any(is_tokens)
                        }
                        TerminatorKind::Intrinsic { intrinsic, .. } => {
                            intrinsic.is_compile_time_only()
                        }
                        TerminatorKind::Splice { .. }
                        | TerminatorKind::Class { .. }
                        | TerminatorKind::PathCall { .. } => true,
                    })
        })
}

/// The state of lowering the body of one function.
struct FunctionBody<'l, 'a, 'ctx> {
    /// The program-wide lowering state.
    lowerer: &'l Lowerer<'a, 'ctx>,
    /// The lowered BIR function.
    function: &'l Function,
    /// The storage of each local, indexed by [`LocalId`]; `None` for locals without data.
    slots: Vec<Option<PointerValue<'ctx>>>,
    /// The LLVM block of each BIR block, indexed by [`BlockId`].
    blocks: Vec<LlvmBlock<'ctx>>,
    /// The return type of the function.
    return_type: Type,
}

impl<'ctx> FunctionBody<'_, '_, 'ctx> {
    /// The instruction builder.
    const fn builder(&self) -> &Builder<'ctx> {
        &self.lowerer.builder
    }

    /// The storage of `local`, or `None` if the local carries no data.
    fn slot(&self, local: LocalId) -> Result<Option<PointerValue<'ctx>>, LoweringError> {
        usize::try_from(local.index())
            .ok()
            .and_then(|index| self.slots.get(index))
            .copied()
            .ok_or_else(|| internal(format!("unknown local {local}")))
    }

    /// The storage of `local`, which must carry data.
    fn data_slot(&self, local: LocalId) -> Result<PointerValue<'ctx>, LoweringError> {
        self.slot(local)?
            .ok_or_else(|| internal(format!("local {local} has no storage")))
    }

    /// Stores the incoming parameters of `value` in the storage of the parameter locals. Unit
    /// parameters have neither an LLVM parameter nor storage.
    fn store_params(
        &self,
        function: &Function,
        value: FunctionValue<'ctx>,
    ) -> Result<(), LoweringError> {
        let params = function
            .params()
            .zip(function.param_types())
            .filter(|&(_, ty)| ty != Type::Unit)
            .map(|(local, _)| local);
        for (local, param) in params.zip(value.get_param_iter()) {
            param.set_name(&format!("arg{}", local.index()));
            self.builder()
                .build_store(self.data_slot(local)?, param)
                .map_err(internal)?;
        }
        Ok(())
    }

    /// Lowers the assignment `place = value`.
    fn assign(&self, place: Place, value: Operand) -> Result<(), LoweringError> {
        match (self.slot(place.local())?, value) {
            (Some(slot), Operand::Constant(Constant::I32(_)) | Operand::Copy(_)) => {
                self.builder()
                    .build_store(slot, self.i32_operand(value)?)
                    .map_err(internal)?;
                Ok(())
            }
            // Function references and the unit value carry no data.
            (None, Operand::Constant(Constant::Function(_) | Constant::Unit)) => Ok(()),
            (None, Operand::Copy(source)) if self.slot(source.local())?.is_none() => Ok(()),
            _ => Err(internal(format!(
                "cannot store {value} in {place}: types differ"
            ))),
        }
    }

    /// The LLVM value of the `I32` operand `operand`.
    fn i32_operand(&self, operand: Operand) -> Result<IntValue<'ctx>, LoweringError> {
        match operand {
            Operand::Constant(Constant::I32(value)) => Ok(self
                .lowerer
                .i32_type()
                .const_int(u64::from(value.cast_unsigned()), false)),
            Operand::Copy(place) => Ok(self
                .builder()
                .build_load(
                    self.lowerer.i32_type(),
                    self.data_slot(place.local())?,
                    "copy",
                )
                .map_err(internal)?
                .into_int_value()),
            Operand::Constant(
                Constant::Unit
                | Constant::TokenSequence(_)
                | Constant::Type(_)
                | Constant::Function(_)
                | Constant::Memoized(_),
            ) => Err(internal(format!("{operand} is not an I32 value"))),
        }
    }

    /// Lowers `terminator`.
    fn terminator(&self, terminator: &Terminator) -> Result<(), LoweringError> {
        match &terminator.kind {
            TerminatorKind::Return if self.return_type == Type::Unit => {
                self.builder().build_return(None).map_err(internal)?;
            }
            TerminatorKind::Return => {
                let value = self
                    .builder()
                    .build_load(
                        self.lowerer.i32_type(),
                        self.data_slot(LocalId::RETURN_PLACE)?,
                        "result",
                    )
                    .map_err(internal)?;
                self.builder()
                    .build_return(Some(&value))
                    .map_err(internal)?;
            }
            TerminatorKind::Call {
                callee,
                args,
                destination,
                target,
            } => {
                let Operand::Constant(Constant::Function(callee)) = *callee else {
                    return Err(internal(format!("cannot call {callee}")));
                };
                // Unit arguments are erased.
                let args = args
                    .iter()
                    .filter(|arg| arg.ty(self.function) != Some(Type::Unit))
                    .map(|&arg| self.i32_operand(arg).map(Into::into))
                    .collect::<Result<Vec<BasicMetadataValueEnum<'ctx>>, _>>()?;
                let function = self.lowerer.function(callee)?;
                // A `void` call cannot be named.
                let returns_void = function.get_type().get_return_type().is_none();
                let name = if returns_void { "" } else { "call" };
                let call = self
                    .builder()
                    .build_call(function, &args, name)
                    .map_err(internal)?;
                // The result of a unit function is erased, and so is its destination.
                if let Some(slot) = self.slot(destination.local())? {
                    let result = call
                        .try_as_basic_value()
                        .basic()
                        .ok_or_else(|| internal(format!("{callee} returns no value")))?;
                    self.builder().build_store(slot, result).map_err(internal)?;
                }
                self.branch(*target)?;
            }
            TerminatorKind::Intrinsic {
                intrinsic,
                args,
                destination,
                target,
            } => self.checked_arithmetic(*intrinsic, args, *destination, *target)?,
            // A function that splices creates a token sequence and is lowered
            // as a trap.
            TerminatorKind::Splice { literal, .. } => {
                return Err(internal(format!(
                    "the splice of {literal} cannot be lowered"
                )));
            }
            // A function that creates a type is lowered as a trap.
            TerminatorKind::Class { literal, .. } => {
                return Err(internal(format!(
                    "the creation of a type by {literal} cannot be lowered"
                )));
            }
            // A function with a dependent path call is compile-time-only (decision 0029, §8)
            // and lowered as a trap.
            TerminatorKind::PathCall { name, .. } => {
                return Err(internal(format!(
                    "the path call of `{name}` cannot be lowered"
                )));
            }
        }
        Ok(())
    }

    /// Lowers a call of the arithmetic intrinsic `intrinsic` with `args` (see
    /// [`lower_program`]): the LLVM overflow intrinsic, a branch on its overflow flag to a
    /// trapping block, and otherwise the store of the result in `destination` and a branch to
    /// `target`. A function that calls a compile-time-only intrinsic is lowered as a trap, so
    /// such a call is an internal error here.
    fn checked_arithmetic(
        &self,
        intrinsic: backseat_ir::Intrinsic,
        args: &[Operand],
        destination: Place,
        target: BlockId,
    ) -> Result<(), LoweringError> {
        use backseat_ir::Intrinsic as Bir;
        let (name, lhs, rhs) = match (intrinsic, args) {
            (Bir::AddI32, &[lhs, rhs]) => (SIGNED_ADD_WITH_OVERFLOW, Some(lhs), rhs),
            (Bir::SubI32, &[lhs, rhs]) => (SIGNED_SUB_WITH_OVERFLOW, Some(lhs), rhs),
            (Bir::MulI32, &[lhs, rhs]) => (SIGNED_MUL_WITH_OVERFLOW, Some(lhs), rhs),
            // `-x` is `0 - x`.
            (Bir::NegI32, &[operand]) => (SIGNED_SUB_WITH_OVERFLOW, None, operand),
            _ => {
                return Err(internal(format!(
                    "the call of the intrinsic {intrinsic} cannot be lowered"
                )));
            }
        };
        let i32_type = self.lowerer.i32_type();
        let lhs = match lhs {
            Some(lhs) => self.i32_operand(lhs)?,
            None => i32_type.const_zero(),
        };
        let rhs = self.i32_operand(rhs)?;
        let checked = Intrinsic::find(name)
            .and_then(|checked| checked.get_declaration(self.lowerer.module, &[i32_type.into()]))
            .ok_or_else(|| internal(format!("the intrinsic `{name}` is missing")))?;
        let pair = self
            .builder()
            .build_call(checked, &[lhs.into(), rhs.into()], "checked")
            .map_err(internal)?
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| internal(format!("`{name}` returns no value")))?
            .into_struct_value();
        let result = self
            .builder()
            .build_extract_value(pair, 0, "result")
            .map_err(internal)?;
        let overflowed = self
            .builder()
            .build_extract_value(pair, 1, "overflowed")
            .map_err(internal)?
            .into_int_value();
        let current = self
            .builder()
            .get_insert_block()
            .ok_or_else(|| internal("the builder has no block"))?;
        let context = self.lowerer.context;
        let no_overflow = context.insert_basic_block_after(current, "no_overflow");
        let overflow = context.insert_basic_block_after(current, "overflow");
        self.builder()
            .build_conditional_branch(overflowed, overflow, no_overflow)
            .map_err(internal)?;
        self.builder().position_at_end(overflow);
        self.lowerer.build_trap()?;
        self.builder().position_at_end(no_overflow);
        self.builder()
            .build_store(self.data_slot(destination.local())?, result)
            .map_err(internal)?;
        self.branch(target)
    }

    /// Branches to the LLVM block of the BIR block `target`.
    fn branch(&self, target: BlockId) -> Result<(), LoweringError> {
        let block = usize::try_from(target.index())
            .ok()
            .and_then(|index| self.blocks.get(index))
            .copied()
            .ok_or_else(|| internal(format!("unknown block {target}")))?;
        self.builder()
            .build_unconditional_branch(block)
            .map_err(internal)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use backseat_ir::{BasicBlock, Statement};

    use super::*;

    /// Lowers `program` without validating it first and returns the error.
    ///
    /// [`lower_program`] always validates, so this checks that lowering reports internal errors
    /// instead of panicking if it is ever given invalid BIR.
    fn lower_unvalidated(program: &Program) -> LoweringError {
        let context = LlvmContext::default();
        let machine = TargetMachine::new(Target::x86_64_unknown_linux_gnu()).unwrap();
        let module = machine.create_module(&context.context, "test.bs");
        let main = entry_function(program).unwrap();
        Lowerer::new(&context.context, &module, program)
            .lower(main)
            .expect_err("lowering invalid BIR should fail")
    }

    /// A program with a single function `main() ~> I32` whose entry block is `block`, followed
    /// by a block `bb1` that returns.
    fn main_with_block(block: BasicBlock) -> Program {
        let mut main = Function::new("main", [], Type::I32).unwrap();
        main.add_block(block).unwrap();
        main.add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
        let mut program = Program::new();
        let main = program.add_function(main).unwrap();
        program.set_entry(main);
        program
    }

    /// Asserts that `error` is an internal error with the message `expected`.
    fn assert_internal(error: &LoweringError, expected: &str) {
        assert_eq!(
            error,
            &LoweringError::Internal {
                message: expected.to_owned(),
            }
        );
        assert_eq!(error.to_string(), expected);
    }

    #[test]
    fn mistyped_assignment_is_an_internal_error() {
        let program = main_with_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Function(FuncId::new(0)).into(),
            )],
            Terminator::return_(),
        ));

        assert_internal(
            &lower_unvalidated(&program),
            "cannot store const fn0 in %0: types differ",
        );
    }

    #[test]
    fn mistyped_argument_is_an_internal_error() {
        let program = main_with_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                FuncId::new(0),
                vec![Constant::Function(FuncId::new(0)).into()],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ));

        assert_internal(
            &lower_unvalidated(&program),
            "const fn0 is not an I32 value",
        );
    }

    #[test]
    fn calling_an_integer_is_an_internal_error() {
        let program = main_with_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::new(TerminatorKind::Call {
                callee: Constant::I32(1).into(),
                args: Vec::new(),
                destination: LocalId::RETURN_PLACE.into(),
                target: BlockId::new(1),
            }),
        ));

        assert_internal(&lower_unvalidated(&program), "cannot call const 1: I32");
    }

    #[test]
    fn unknown_callee_and_block_are_internal_errors() {
        let call = |callee, target| {
            main_with_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::call(callee, Vec::new(), LocalId::RETURN_PLACE.into(), target),
            ))
        };

        assert_internal(
            &lower_unvalidated(&call(FuncId::new(5), BlockId::new(1))),
            "unknown function fn5",
        );
        assert_internal(
            &lower_unvalidated(&call(FuncId::new(0), BlockId::new(9))),
            "unknown block bb9",
        );
    }
}
