//! Smoke tests that check that the pinned LLVM is linked and usable through Inkwell.
#![cfg(test)]

use backseat_codegen_llvm::{LLVM_MAJOR_VERSION, linked_llvm_version, verify_module};
use inkwell::context::Context;
use inkwell::module::Module;

/// Builds a module equivalent to the Milestone 1 reference program:
///
/// ```text
/// function answer() ~> I32 { 42 }
/// function main() ~> I32 { answer() }
/// ```
fn build_reference_module(context: &Context) -> Module<'_> {
    let module = context.create_module("answer");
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

    module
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
