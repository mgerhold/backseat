//! LLVM target machine and data layout derived from the compiler-owned target configuration.
//!
//! The compiler-owned [`Target`] is the single source of target facts. This module maps it to an
//! LLVM target machine, configures modules with the machine's target triple and data layout, and
//! checks that LLVM's view of the target agrees with the compiler's (see
//! [`check_data_layout`]).
//!
//! The settings of the target machine are documented on [`TargetMachine`].
//!
//! Only the LLVM x86 target is initialized, and only the components needed to create a target
//! machine and emit object code (target, target info, machine code layer and asm printer).

use std::sync::Once;

use backseat_base::{Endianness, Target};

use crate::ObjectEmissionError;
use inkwell::OptimizationLevel;
use inkwell::context::Context;
use inkwell::module::Module;
use inkwell::targets::{
    ByteOrdering, CodeModel, FileType, InitializationConfig, RelocMode, Target as LlvmTarget,
    TargetData, TargetMachine as LlvmTargetMachine, TargetTriple,
};

/// The generic CPU baseline used for code generation
/// (`docs/decisions/0006-entry-point-and-linking.md`, §5).
pub const CPU: &str = "x86-64";

/// The target features enabled on top of [`CPU`]: none
/// (`docs/decisions/0006-entry-point-and-linking.md`, §5).
pub const FEATURES: &str = "";

/// Ensures that the LLVM x86 target is initialized at most once per process.
static INITIALIZE_X86: Once = Once::new();

/// Initializes the LLVM x86 target, which is the only target the compiler supports.
///
/// Only the components needed to create a target machine and emit object code are initialized;
/// other targets are never initialized. Object emission needs the asm printer: without it, LLVM
/// reports ``TargetMachine can't emit a file of this type`` (decision 0006, §5).
fn initialize_x86() {
    INITIALIZE_X86.call_once(|| {
        LlvmTarget::initialize_x86(&InitializationConfig {
            asm_parser: false,
            asm_printer: true,
            base: true,
            disassembler: false,
            info: true,
            machine_code: true,
        });
    });
}

/// An LLVM target machine configured from a compiler-owned [`Target`].
///
/// Creating it checks that the pointer size and endianness of the machine's data layout match
/// the compiler target. [`lower_program`](crate::lower_program) uses it to create modules that
/// carry the machine's target triple and data layout, and [`LlvmModule`](crate::LlvmModule)
/// uses it to emit object code.
///
/// # Settings
///
/// The target machine is created with the object settings of
/// `docs/decisions/0006-entry-point-and-linking.md` (§5), which hold for both supported targets,
/// `x86_64-unknown-linux-musl` and `x86_64-unknown-linux-gnu` (decision
/// 0023-portable-executables); the targets differ only in their triple:
///
/// - CPU: the generic baseline [`CPU`] (`x86-64`), with no extra target features
///   ([`FEATURES`] is empty). Nothing is derived from the host CPU.
/// - Relocation model: position-independent code ([`RelocMode::PIC`]), suitable for Linux PIE
///   executables.
/// - Code model: LLVM's default for the target ([`CodeModel::Default`]).
/// - Optimization level: none ([`OptimizationLevel::None`]); optimization levels are not a user
///   option yet.
#[derive(Debug)]
pub struct TargetMachine {
    /// The compiler target that this machine was configured from.
    target: Target,
    /// The configured LLVM target machine.
    machine: LlvmTargetMachine,
}

impl TargetMachine {
    /// Creates the LLVM target machine for `target`, using the [settings](Self#settings) of
    /// decision 0006.
    ///
    /// # Errors
    ///
    /// Returns a [`TargetMachineError`] if LLVM does not know the target triple, if LLVM fails to
    /// create the target machine, or if the machine's data layout does not match the pointer size
    /// or endianness of `target` (an internal invariant violation).
    pub fn new(target: Target) -> Result<Self, TargetMachineError> {
        let machine = create_llvm_target_machine(
            target.triple(),
            target.pointer_size(),
            target.endianness(),
        )?;
        Ok(Self { target, machine })
    }

    /// The compiler target that this machine was configured from.
    #[must_use]
    pub const fn target(&self) -> Target {
        self.target
    }

    /// Creates an empty module named `name` in `context` whose target triple and data layout are
    /// taken from this target machine.
    #[must_use]
    pub(crate) fn create_module<'ctx>(&self, context: &'ctx Context, name: &str) -> Module<'ctx> {
        let module = context.create_module(name);
        module.set_triple(&self.machine.get_triple());
        module.set_data_layout(&self.machine.get_target_data().get_data_layout());
        module
    }

    /// Emits `module` as an object file to a memory buffer and returns its bytes.
    ///
    /// `module` must have been created by [`create_module`](Self::create_module) of this
    /// machine and must have passed the LLVM verifier.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectEmissionError::Emission`] with LLVM's message if LLVM fails to emit the
    /// object.
    pub(crate) fn emit_object(&self, module: &Module<'_>) -> Result<Vec<u8>, ObjectEmissionError> {
        self.machine
            .write_to_memory_buffer(module, FileType::Object)
            .map(|buffer| buffer.as_slice().to_vec())
            .map_err(|message| ObjectEmissionError::Emission {
                message: message.to_string(),
            })
    }
}

/// Looks up the LLVM target for `triple`, creates its target machine and checks its data layout
/// against the expected pointer size (in bytes) and endianness.
fn create_llvm_target_machine(
    triple: &str,
    expected_pointer_size: u64,
    expected_endianness: Endianness,
) -> Result<LlvmTargetMachine, TargetMachineError> {
    initialize_x86();

    let llvm_triple = TargetTriple::create(triple);
    let llvm_target = LlvmTarget::from_triple(&llvm_triple).map_err(|message| {
        TargetMachineError::TargetLookup {
            triple: triple.to_owned(),
            message: message.to_string(),
        }
    })?;
    let machine = llvm_target
        .create_target_machine(
            &llvm_triple,
            CPU,
            FEATURES,
            OptimizationLevel::None,
            RelocMode::PIC,
            CodeModel::Default,
        )
        .ok_or_else(|| TargetMachineError::MachineCreation {
            triple: triple.to_owned(),
        })?;
    check_data_layout(
        &machine.get_target_data(),
        expected_pointer_size,
        expected_endianness,
    )?;
    Ok(machine)
}

/// Checks that the pointer size and endianness of an LLVM data layout match the expected
/// compiler target facts.
///
/// The expected facts are passed as parameters, usually from the accessors
/// [`Target::pointer_size`] and [`Target::endianness`]. Only the default address space is
/// checked.
///
/// # Errors
///
/// Returns a [`DataLayoutMismatchError`] describing both views if the pointer size or the
/// endianness differs. A mismatch is an internal invariant violation, not a user error.
pub(crate) fn check_data_layout(
    target_data: &TargetData,
    expected_pointer_size: u64,
    expected_endianness: Endianness,
) -> Result<(), DataLayoutMismatchError> {
    let actual_pointer_size = u64::from(target_data.get_pointer_byte_size(None));
    let actual_endianness = match target_data.get_byte_ordering() {
        ByteOrdering::LittleEndian => Endianness::Little,
        ByteOrdering::BigEndian => Endianness::Big,
    };
    if actual_pointer_size == expected_pointer_size && actual_endianness == expected_endianness {
        Ok(())
    } else {
        Err(DataLayoutMismatchError {
            expected_pointer_size,
            actual_pointer_size,
            expected_endianness,
            actual_endianness,
        })
    }
}

/// The LLVM data layout disagrees with the compiler target configuration.
///
/// This indicates an internal invariant violation: the compiler-owned target facts and LLVM's
/// target machine must describe the same target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "LLVM data layout does not match the target configuration: expected {expected_pointer_size}-byte \
     pointers and {expected_endianness:?} endianness, LLVM uses {actual_pointer_size}-byte pointers \
     and {actual_endianness:?} endianness"
)]
pub struct DataLayoutMismatchError {
    /// The pointer size in bytes according to the compiler target.
    expected_pointer_size: u64,
    /// The pointer size in bytes according to the LLVM data layout.
    actual_pointer_size: u64,
    /// The endianness according to the compiler target.
    expected_endianness: Endianness,
    /// The endianness according to the LLVM data layout.
    actual_endianness: Endianness,
}

impl DataLayoutMismatchError {
    /// The pointer size in bytes according to the compiler target.
    #[must_use]
    pub const fn expected_pointer_size(&self) -> u64 {
        self.expected_pointer_size
    }

    /// The pointer size in bytes according to the LLVM data layout.
    #[must_use]
    pub const fn actual_pointer_size(&self) -> u64 {
        self.actual_pointer_size
    }

    /// The endianness according to the compiler target.
    #[must_use]
    pub const fn expected_endianness(&self) -> Endianness {
        self.expected_endianness
    }

    /// The endianness according to the LLVM data layout.
    #[must_use]
    pub const fn actual_endianness(&self) -> Endianness {
        self.actual_endianness
    }
}

/// Creating the LLVM target machine for a compiler target failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TargetMachineError {
    /// LLVM does not know a target for the triple, e.g. because it is not initialized.
    #[error("LLVM target lookup for {triple:?} failed: {message}")]
    TargetLookup {
        /// The target triple that was looked up.
        triple: String,
        /// The error message reported by LLVM.
        message: String,
    },
    /// LLVM failed to create the target machine.
    #[error("LLVM failed to create a target machine for {triple:?}")]
    MachineCreation {
        /// The target triple of the requested machine.
        triple: String,
    },
    /// The data layout of the created machine disagrees with the compiler target.
    #[error(transparent)]
    DataLayoutMismatch(#[from] DataLayoutMismatchError),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates the target machine for `x86_64-unknown-linux-gnu`.
    fn x86_64_linux_machine() -> TargetMachine {
        TargetMachine::new(Target::x86_64_unknown_linux_gnu()).unwrap()
    }

    #[test]
    fn target_machine_matches_compiler_target() {
        let machine = x86_64_linux_machine();

        assert_eq!(machine.target(), Target::x86_64_unknown_linux_gnu());
        assert_eq!(
            machine.machine.get_triple().as_str().to_str(),
            Ok("x86_64-unknown-linux-gnu")
        );
        assert_eq!(machine.machine.get_cpu().to_str(), Ok("x86-64"));
        assert_eq!(machine.machine.get_feature_string().to_str(), Ok(""));
    }

    #[test]
    fn musl_machine_has_musl_triple_and_the_same_data_layout() {
        let musl = TargetMachine::new(Target::x86_64_unknown_linux_musl()).unwrap();
        let gnu = x86_64_linux_machine();

        assert_eq!(musl.target(), Target::x86_64_unknown_linux_musl());
        assert_eq!(
            musl.machine.get_triple().as_str().to_str(),
            Ok("x86_64-unknown-linux-musl")
        );
        assert_eq!(musl.machine.get_cpu().to_str(), Ok("x86-64"));
        assert_eq!(
            musl.machine.get_target_data().get_data_layout().as_str(),
            gnu.machine.get_target_data().get_data_layout().as_str()
        );
    }

    #[test]
    fn created_module_has_target_triple_and_data_layout() {
        let context = Context::create();
        let machine = x86_64_linux_machine();
        let module = machine.create_module(&context, "answer");

        assert_eq!(
            module.get_triple().as_str().to_str(),
            Ok("x86_64-unknown-linux-gnu")
        );
        let data_layout = module.get_data_layout();
        let data_layout = data_layout.as_str().to_str().unwrap();
        assert_eq!(
            data_layout,
            machine
                .machine
                .get_target_data()
                .get_data_layout()
                .as_str()
                .to_str()
                .unwrap()
        );
        let layout = TargetData::create(data_layout);
        assert_eq!(layout.get_pointer_byte_size(None) * 8, 64);
        assert_eq!(layout.get_byte_ordering(), ByteOrdering::LittleEndian);
    }

    #[test]
    fn consistent_data_layout_passes_check() {
        let target = Target::x86_64_unknown_linux_gnu();
        let target_data = x86_64_linux_machine().machine.get_target_data();

        assert_eq!(
            check_data_layout(&target_data, target.pointer_size(), target.endianness()),
            Ok(())
        );
    }

    #[test]
    fn inconsistent_pointer_size_is_reported_as_error() {
        let target_data = x86_64_linux_machine().machine.get_target_data();

        let error = check_data_layout(&target_data, 4, Endianness::Little)
            .expect_err("x86-64 has 8-byte pointers");

        assert_eq!(error.expected_pointer_size(), 4);
        assert_eq!(error.actual_pointer_size(), 8);
        assert_eq!(error.expected_endianness(), Endianness::Little);
        assert_eq!(error.actual_endianness(), Endianness::Little);
        assert_eq!(
            error.to_string(),
            "LLVM data layout does not match the target configuration: expected 4-byte pointers and \
             Little endianness, LLVM uses 8-byte pointers and Little endianness"
        );
    }

    #[test]
    fn inconsistent_endianness_is_reported_as_error() {
        let target_data = x86_64_linux_machine().machine.get_target_data();

        let error = check_data_layout(&target_data, 8, Endianness::Big)
            .expect_err("x86-64 is little endian");

        assert_eq!(error.expected_endianness(), Endianness::Big);
        assert_eq!(error.actual_endianness(), Endianness::Little);
        assert_eq!(error.expected_pointer_size(), error.actual_pointer_size());
    }

    #[test]
    fn big_endian_data_layout_is_mapped_to_big_endianness() {
        let target = Target::x86_64_unknown_linux_gnu();
        let target_data = TargetData::create("E-p:32:32");

        let error = check_data_layout(&target_data, target.pointer_size(), target.endianness())
            .expect_err("a big-endian 32-bit layout does not match x86-64");

        assert_eq!(error.actual_pointer_size(), 4);
        assert_eq!(error.actual_endianness(), Endianness::Big);
    }

    #[test]
    fn uninitialized_target_lookup_is_reported_as_error() {
        let error = create_llvm_target_machine("aarch64-unknown-linux-gnu", 8, Endianness::Little)
            .expect_err("the AArch64 target is never initialized");

        let TargetMachineError::TargetLookup { triple, message } = &error else {
            panic!("unexpected error: {error}");
        };
        assert_eq!(triple, "aarch64-unknown-linux-gnu");
        assert_ne!(message, "");
        assert!(
            error
                .to_string()
                .starts_with("LLVM target lookup for \"aarch64-unknown-linux-gnu\" failed: "),
            "{error}"
        );
    }

    #[test]
    fn mismatching_expectation_fails_machine_creation() {
        let error = create_llvm_target_machine("x86_64-unknown-linux-gnu", 4, Endianness::Little)
            .expect_err("x86-64 has 8-byte pointers");

        let TargetMachineError::DataLayoutMismatch(mismatch) = error else {
            panic!("unexpected error: {error}");
        };
        assert_eq!(mismatch.expected_pointer_size(), 4);
        assert_eq!(mismatch.actual_pointer_size(), 8);
    }

    #[test]
    fn machine_creation_error_names_triple() {
        let error = TargetMachineError::MachineCreation {
            triple: "x86_64-unknown-linux-gnu".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "LLVM failed to create a target machine for \"x86_64-unknown-linux-gnu\""
        );
    }
}
