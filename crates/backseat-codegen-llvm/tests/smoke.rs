//! Smoke tests that check that the pinned LLVM is linked and usable through Inkwell.
#![cfg(test)]

use backseat_base::{Endianness, Target};
use backseat_codegen_llvm::{
    LLVM_MAJOR_VERSION, TargetMachine, check_data_layout, linked_llvm_version, verify_module,
};
use inkwell::context::Context;
use inkwell::module::Module;
use inkwell::targets::{ByteOrdering, TargetData};

/// Builds a module equivalent to the Milestone 1 reference program:
///
/// ```text
/// function answer() ~> I32 { 42 }
/// function main() ~> I32 { answer() }
/// ```
fn build_reference_module(context: &Context) -> Module<'_> {
    let module = context.create_module("answer");
    add_reference_functions(context, &module);
    module
}

/// Adds the functions of the Milestone 1 reference program (see [`build_reference_module`]) to
/// `module`.
fn add_reference_functions<'ctx>(context: &'ctx Context, module: &Module<'ctx>) {
    let builder = context.create_builder();
    let i32_type = context.i32_type();
    let function_type = i32_type.fn_type(&[], false);

    let answer = module.add_function("answer", function_type, None);
    builder.position_at_end(context.append_basic_block(answer, "entry"));
    builder
        .build_return(Some(&i32_type.const_int(42, false)))
        .expect("the builder should be positioned");

    let main = module.add_function("main", function_type, None);
    builder.position_at_end(context.append_basic_block(main, "entry"));
    let result = builder
        .build_call(answer, &[], "result")
        .expect("the builder should be positioned")
        .try_as_basic_value()
        .expect_basic("`answer` should return a value");
    builder
        .build_return(Some(&result))
        .expect("the builder should be positioned");
}

/// Creates the target machine for `x86_64-unknown-linux-gnu`.
fn x86_64_linux_machine() -> TargetMachine {
    TargetMachine::new(Target::x86_64_unknown_linux_gnu())
        .expect("the x86-64 Linux target machine should be created")
}

#[test]
fn reference_module_passes_verification() {
    let context = Context::create();
    let module = build_reference_module(&context);

    println!("{}", module.print_to_string().to_string());
    if let Err(error) = verify_module(&module) {
        panic!("the reference module should verify: {error}");
    }
}

#[test]
fn block_without_terminator_is_rejected() {
    let context = Context::create();
    let module = context.create_module("malformed");
    let function_type = context.i32_type().fn_type(&[], false);
    let function = module.add_function("malformed", function_type, None);
    context.append_basic_block(function, "entry");

    let error = verify_module(&module).expect_err("a block without terminator should be rejected");

    println!("{error}");
    assert!(
        error.message().contains("does not have terminator"),
        "unexpected verifier message: {}",
        error.message()
    );
}

#[test]
fn linked_llvm_has_decided_major_version() {
    let version = linked_llvm_version();

    println!("linked LLVM version: {version}");
    assert_eq!(version.major, LLVM_MAJOR_VERSION);
}

#[test]
fn target_machine_matches_compiler_target() {
    let target = Target::x86_64_unknown_linux_gnu();
    let machine = x86_64_linux_machine();
    let llvm_machine = machine.llvm_target_machine();

    assert_eq!(machine.target(), target);
    assert_eq!(
        llvm_machine.get_triple().as_str().to_str(),
        Ok("x86_64-unknown-linux-gnu")
    );
    assert_eq!(llvm_machine.get_cpu().to_str(), Ok("x86-64"));
    assert_eq!(llvm_machine.get_feature_string().to_str(), Ok(""));
}

#[test]
fn configured_reference_module_has_target_triple_and_data_layout() {
    let context = Context::create();
    let machine = x86_64_linux_machine();
    let module = machine.create_module(&context, "answer");
    add_reference_functions(&context, &module);

    println!("{}", module.print_to_string().to_string());
    assert_eq!(
        module.get_triple().as_str().to_str(),
        Ok("x86_64-unknown-linux-gnu")
    );
    let data_layout = module.get_data_layout();
    let data_layout = data_layout
        .as_str()
        .to_str()
        .expect("the data layout should be UTF-8");
    assert_eq!(
        data_layout,
        machine
            .llvm_target_machine()
            .get_target_data()
            .get_data_layout()
            .as_str()
            .to_str()
            .expect("the data layout should be UTF-8")
    );
    let layout = TargetData::create(data_layout);
    assert_eq!(layout.get_pointer_byte_size(None) * 8, 64);
    assert_eq!(layout.get_byte_ordering(), ByteOrdering::LittleEndian);

    if let Err(error) = verify_module(&module) {
        panic!("the configured reference module should verify: {error}");
    }
}

#[test]
fn consistent_data_layout_passes_check() {
    let target = Target::x86_64_unknown_linux_gnu();
    let target_data = x86_64_linux_machine()
        .llvm_target_machine()
        .get_target_data();

    assert_eq!(
        check_data_layout(&target_data, target.pointer_size(), target.endianness()),
        Ok(())
    );
}

#[test]
fn inconsistent_pointer_size_is_reported_as_error() {
    let target_data = x86_64_linux_machine()
        .llvm_target_machine()
        .get_target_data();

    let error = check_data_layout(&target_data, 4, Endianness::Little)
        .expect_err("x86-64 has 8-byte pointers");

    println!("{error}");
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
    let target_data = x86_64_linux_machine()
        .llvm_target_machine()
        .get_target_data();

    let error =
        check_data_layout(&target_data, 8, Endianness::Big).expect_err("x86-64 is little endian");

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
