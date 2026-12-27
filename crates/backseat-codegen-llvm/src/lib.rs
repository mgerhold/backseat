//! LLVM backend of the Backseat compiler.
//!
//! This is the only crate that depends on LLVM bindings (Inkwell); LLVM-specific types must not
//! leak into the shared compiler interfaces, so the public API of this crate contains no Inkwell
//! or `llvm-sys` types. So far the crate provides:
//!
//! - lowering a BIR program ([`backseat_ir::Program`]) to a verified LLVM module for a
//!   compiler-owned target configuration ([`backseat_base::Target`]) and printing its textual
//!   LLVM IR (see [`lower_program`]); the symbol names, linkage and entry-point wrapper follow
//!   `docs/decisions/0006-entry-point-and-linking.md`, and extern functions become declarations
//!   of C functions under their verbatim names (`docs/decisions/0017-first-output-slice.md`,
//!   §6); static functions of classes are ordinary internal functions under the name that
//!   semantic analysis gives them, their path `Point::seen`, which LLVM quotes
//!   (`define internal i32 @"Point::seen"()`) and which collides with no function, extern
//!   symbol or the C `main` wrapper, also as `P::main`
//!   (`docs/decisions/0020-classes-and-type-values.md`, §13); nothing else of a class reaches
//!   LLVM;
//! - projects (`docs/decisions/0025-modules-imports-and-the-scheduler.md`, §9): a project is
//!   lowered into one LLVM module. Every function is named after its BIR function, into which
//!   semantic analysis has put the module path (`@"census::count"`, `@"shapes::Point::seen"`,
//!   `@"main::helper"`); in a single file the names stay plain. The **entry function** is the
//!   one that the BIR program records ([`backseat_ir::Program::entry`]), `main` of the module
//!   `main` or the file's `main`; it is named `backseat.main` and called by the C `main`
//!   wrapper, and no function is found by the name `main`. Semantic analysis merges the extern
//!   declarations of one C function in several modules into one extern function, so the module
//!   gets one declaration (`declare i32 @putchar(i32)`). The **module name** and
//!   `source_filename` are the project's name (`shapes_demo`) or, for a single file, the file's
//!   name without directories (decision 0006, §5, as amended by decision 0025, §9); the caller
//!   passes it;
//! - **libcalls** (decision 0006, §3, "Known limitation"): LLVM may emit calls of C library
//!   functions such as `memcpy` on its own and binds them to a function of the module with that
//!   name. In a single file, a Backseat function named like such a C function is an internal
//!   symbol with that plain name and could capture the call; in a project no internal symbol is
//!   a plain C name, since every one carries its module path, so the capture cannot happen
//!   there;
//! - emitting a lowered module as a relocatable object file, to memory or to a file, with the
//!   object settings of decision 0006 (see [`LlvmModule::object_code`] and
//!   [`LlvmModule::write_object`]);
//! - the LLVM target machine for a target, which checks LLVM's data layout against the
//!   compiler's target facts (see [`TargetMachine`]);
//! - reporting the linked LLVM version ([`linked_llvm_version`]).
//!
//! # Linking LLVM
//!
//! Two Cargo features select how LLVM 23 is linked; exactly one of them must be enabled, and
//! the build script fails with a clear message otherwise
//! (`docs/decisions/0030-distributable-compiler.md`, §2):
//!
//! - `llvm-dynamic` (the default) links the shared `libLLVM` of the Nix dev shell (Inkwell's
//!   `llvm23-1-force-dynamic`, `docs/decisions/0001-toolchain-versions.md`). Every development
//!   build, CI job and test uses it.
//! - `llvm-static` links a static LLVM (Inkwell's `llvm23-1-force-static`). Only the release
//!   build uses it: the flake output `backseat-dist` builds `backseat-cli` with
//!   `--no-default-features --features llvm-static` against the static musl LLVM of `pkgsStatic`.
//!
//! `backseat-driver` and `backseat-cli` forward both features.
//!
//! # Example
//!
//! Lowering the BIR of the reference program
//! `function answer() ~> I32 { 42 }` / `function main() ~> I32 { answer() }`:
//!
//! ```
//! use backseat_base::Target;
//! use backseat_codegen_llvm::{LlvmContext, lower_program};
//! use backseat_ir::{BasicBlock, BlockId, Constant, Function, LocalId, Program, Statement, Terminator, Type};
//!
//! let mut program = Program::new();
//! let mut answer = Function::new("answer", [], Type::I32)?;
//! answer.add_block(BasicBlock::with_terminator(
//!     vec![Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(42).into())],
//!     Terminator::return_(),
//! ))?;
//! let answer = program.add_function(answer)?;
//! let mut main = Function::new("main", [], Type::I32)?;
//! main.add_block(BasicBlock::with_terminator(
//!     Vec::new(),
//!     Terminator::call(answer, Vec::new(), LocalId::RETURN_PLACE.into(), BlockId::new(1)),
//! ))?;
//! main.add_block(BasicBlock::with_terminator(Vec::new(), Terminator::return_()))?;
//! let main = program.add_function(main)?;
//! program.set_entry(main);
//!
//! let context = LlvmContext::new();
//! let module = lower_program(&context, &program, Target::x86_64_unknown_linux_gnu(), "answer.bs")?;
//! let ir = module.llvm_ir();
//! assert!(ir.contains("define internal i32 @answer()"));
//! assert!(ir.contains("define internal i32 @backseat.main()"));
//! assert!(ir.contains("define i32 @main()"));
//!
//! let object = module.object_code()?;
//! assert!(object.starts_with(b"\x7fELF"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod lower;
mod object;
mod target_machine;

use std::fmt;

use inkwell::module::Module;

pub use lower::{LlvmContext, LlvmModule, LoweringError, lower_program};
pub use object::ObjectEmissionError;
pub use target_machine::{
    CPU, DataLayoutMismatchError, FEATURES, TargetMachine, TargetMachineError,
};

/// The LLVM major version that this crate is built against, as decided in
/// `docs/decisions/0001-toolchain-versions.md`.
///
/// Inkwell's feature `llvm23-1-force-dynamic` or, for the release build, `llvm23-1-force-static`
/// selects it; see [the crate docs](crate#linking-llvm).
pub const LLVM_MAJOR_VERSION: u32 = 23;

/// A version of LLVM, as reported by the linked LLVM library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlvmVersion {
    /// The major version.
    pub major: u32,
    /// The minor version.
    pub minor: u32,
    /// The patch version.
    pub patch: u32,
}

impl fmt::Display for LlvmVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Returns the version of the LLVM library that is linked at runtime.
#[must_use]
pub fn linked_llvm_version() -> LlvmVersion {
    let (major, minor, patch) = inkwell::support::get_llvm_version();
    LlvmVersion {
        major,
        minor,
        patch,
    }
}

/// The LLVM verifier rejected a module.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("LLVM module verification failed: {message}")]
pub struct VerificationError {
    /// The diagnostic text produced by the LLVM verifier.
    message: String,
}

impl VerificationError {
    /// The diagnostic text produced by the LLVM verifier.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Runs the LLVM verifier on `module`.
///
/// An invalid module is reported as an error value; the verifier does not abort the process.
///
/// # Errors
///
/// Returns a [`VerificationError`] with the verifier's diagnostic text if the module is invalid.
pub(crate) fn verify_module(module: &Module<'_>) -> Result<(), VerificationError> {
    module.verify().map_err(|message| VerificationError {
        message: message.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use inkwell::context::Context;

    use super::*;

    #[test]
    fn hand_built_reference_module_passes_verification() {
        let context = Context::create();
        let module = context.create_module("answer");
        let builder = context.create_builder();
        let i32_type = context.i32_type();
        let function_type = i32_type.fn_type(&[], false);

        let answer = module.add_function("answer", function_type, None);
        builder.position_at_end(context.append_basic_block(answer, "entry"));
        builder
            .build_return(Some(&i32_type.const_int(42, false)))
            .unwrap();
        let main = module.add_function("main", function_type, None);
        builder.position_at_end(context.append_basic_block(main, "entry"));
        let result = builder
            .build_call(answer, &[], "result")
            .unwrap()
            .try_as_basic_value()
            .expect_basic("`answer` should return a value");
        builder.build_return(Some(&result)).unwrap();

        assert_eq!(verify_module(&module), Ok(()));
    }

    #[test]
    fn block_without_terminator_is_rejected() {
        let context = Context::create();
        let module = context.create_module("malformed");
        let function_type = context.i32_type().fn_type(&[], false);
        let function = module.add_function("malformed", function_type, None);
        context.append_basic_block(function, "entry");

        let error =
            verify_module(&module).expect_err("a block without terminator should be rejected");

        assert!(
            error.message().contains("does not have terminator"),
            "unexpected verifier message: {}",
            error.message()
        );
        assert!(
            error
                .to_string()
                .starts_with("LLVM module verification failed: "),
            "{error}"
        );
    }
}
