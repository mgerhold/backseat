//! Tests of lowering hand-built BIR programs to LLVM IR through the public API.
//!
//! The programs are built by hand, independent of BIR construction by semantic analysis. The
//! textual LLVM IR is compared with reviewed `insta` snapshots in `tests/snapshots/`. Every
//! successfully lowered module has passed the LLVM verifier.
#![cfg(test)]

use backseat_base::Target;
use backseat_codegen_llvm::{LlvmContext, LoweringError, lower_program};
use backseat_ir::{
    BasicBlock, BlockId, CheckPoint, ClassLiteral, ClassStep, Constant, ExternFunction, FuncId,
    Function, Intrinsic, LocalId, Operand, Program, Signature, SpliceLiteral, Statement,
    Terminator, TokenSequenceHandle, Type, TypeHandle,
};

/// Lowers `program` for `x86_64-unknown-linux-gnu` into a module named `test.bs` and returns
/// its textual LLVM IR.
fn lower(program: &Program) -> Result<String, LoweringError> {
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        program,
        Target::x86_64_unknown_linux_gnu(),
        "test.bs",
    )?;
    Ok(module.llvm_ir())
}

/// Lowers `program` and returns the error, failing if lowering succeeds.
fn lowering_error(program: &Program) -> LoweringError {
    lower(program).expect_err("lowering should fail")
}

/// Adds `function` to `program` and records it as the program's entry function.
fn add_entry(program: &mut Program, function: Function) -> FuncId {
    let id = program.add_function(function).unwrap();
    program.set_entry(id);
    id
}

/// A function `name() ~> I32` whose body returns `value`.
fn constant_function(name: &str, value: i32) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(value).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// A function `name() ~> I32` whose body returns the result of calling `callee()`.
fn forwarding_function(name: &str, callee: FuncId) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                callee,
                Vec::new(),
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// The BIR of the Milestone 1 reference program `examples/answer.bs`:
///
/// ```text
/// function answer() ~> I32 {
///     42
/// }
///
/// function main() ~> I32 {
///     answer()
/// }
/// ```
fn reference_program() -> Program {
    let mut program = Program::new();
    let answer = program
        .add_function(constant_function("answer", 42))
        .unwrap();
    add_entry(&mut program, forwarding_function("main", answer));
    program
}

#[test]
fn reference_program_llvm_ir() {
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &reference_program(),
        Target::x86_64_unknown_linux_gnu(),
        "answer.bs",
    )
    .unwrap();

    insta::assert_snapshot!(module.llvm_ir());
}

/// The BIR of the Milestone 3a.1 reference program `examples/hi.bs`, with an unused extern
/// function `exit` after `main`:
///
/// ```text
/// unsafe extern function putchar(c: I32) ~> I32;
///
/// function main() ~> I32 {
///     unsafe {
///         putchar(72);
///         putchar(105);
///         putchar(10);
///         0
///     }
/// }
///
/// unsafe extern function exit(status: I32) ~> Unit;
/// ```
fn first_output_program() -> Program {
    let mut program = Program::new();
    let putchar = program
        .add_extern_function(ExternFunction::new(
            "putchar",
            Signature::new([Type::I32], Type::I32),
        ))
        .unwrap();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let result = main.add_local(Type::I32).unwrap();
    for (index, character) in [72, 105, 10].into_iter().enumerate() {
        main.add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                putchar,
                vec![Constant::I32(character).into()],
                result.into(),
                BlockId::new(u32::try_from(index).unwrap() + 1),
            ),
        ))
        .unwrap();
    }
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(0).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    add_entry(&mut program, main);
    program
        .add_extern_function(ExternFunction::new(
            "exit",
            Signature::new([Type::I32], Type::Unit),
        ))
        .unwrap();
    program
}

#[test]
fn extern_functions_are_declared_and_called_with_the_c_calling_convention() {
    // Extern functions are declarations with external linkage under their verbatim names, used
    // or not; a `Unit` return type is `void` (decision 0017 §6).
    let ir = lower(&first_output_program()).unwrap();

    assert!(ir.contains("declare i32 @putchar(i32)"), "{ir}");
    assert!(ir.contains("declare void @exit(i32)"), "{ir}");
    assert!(ir.contains("call i32 @putchar(i32 72)"), "{ir}");
    insta::assert_snapshot!(ir);
}

#[test]
fn calls_of_void_extern_functions_store_no_result() {
    // `main` calls `exit(3)`, whose result is unit, into a unit local without storage.
    let mut program = Program::new();
    let exit = program
        .add_extern_function(ExternFunction::new(
            "exit",
            Signature::new([Type::I32], Type::Unit),
        ))
        .unwrap();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let discarded = main.add_local(Type::Unit).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            exit,
            vec![Constant::I32(3).into()],
            discarded.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(0).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    add_entry(&mut program, main);

    let ir = lower(&program).unwrap();

    assert!(ir.contains("declare void @exit(i32)"), "{ir}");
    assert!(ir.contains("  call void @exit(i32 3)\n"), "{ir}");
}

#[test]
fn extern_signatures_without_a_c_counterpart_are_unsupported() {
    // Semantic analysis rejects these signatures (`E0053`); lowering does not erase them.
    for (params, return_type, ty) in [
        (vec![Type::Unit], Type::I32, Type::Unit),
        (vec![Type::TokenSequence], Type::I32, Type::TokenSequence),
        (vec![Type::I32], Type::TokenSequence, Type::TokenSequence),
        (vec![Type::Type], Type::I32, Type::Type),
        (Vec::new(), Type::Type, Type::Type),
        (
            vec![Type::Function(FuncId::new(1))],
            Type::I32,
            Type::Function(FuncId::new(1)),
        ),
        (
            Vec::new(),
            Type::Function(FuncId::new(1)),
            Type::Function(FuncId::new(1)),
        ),
    ] {
        let mut program = Program::new();
        let function = program
            .add_extern_function(ExternFunction::new(
                "f",
                Signature::new(params, return_type),
            ))
            .unwrap();
        add_entry(&mut program, constant_function("main", 0));

        assert_eq!(
            lowering_error(&program),
            LoweringError::UnsupportedSignature { function, ty }
        );
    }
}

#[test]
fn extern_function_with_the_name_of_a_function_is_rejected() {
    // Name resolution rejects both (`E0004`, `E0053`); LLVM would rename the later symbol.
    for (name, actual) in [("answer", "answer.1"), ("main", "main.1")] {
        let mut program = reference_program();
        program
            .add_extern_function(ExternFunction::new(name, Signature::new([], Type::I32)))
            .unwrap();

        assert_eq!(
            lowering_error(&program),
            LoweringError::SymbolRenamed {
                expected: name.to_owned(),
                actual: actual.to_owned(),
            },
            "{name}"
        );
    }
}

#[test]
fn lowering_is_deterministic() {
    let program = reference_program();

    assert_eq!(lower(&program).unwrap(), lower(&program).unwrap());
}

#[test]
fn nested_calls() {
    // `main` calls `three`, which calls `two`, which calls `one`.
    let mut program = Program::new();
    let one = program.add_function(constant_function("one", 1)).unwrap();
    let two = program
        .add_function(forwarding_function("two", one))
        .unwrap();
    let three = program
        .add_function(forwarding_function("three", two))
        .unwrap();
    add_entry(&mut program, forwarding_function("main", three));

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn main_may_be_called_and_defined_before_its_callers() {
    // `main` is fn0 and also called by `other`, so calls to it use `backseat.main`.
    let mut program = Program::new();
    let main = add_entry(&mut program, constant_function("main", 7));
    program
        .add_function(forwarding_function("other", main))
        .unwrap();

    let ir = lower(&program).unwrap();

    assert!(ir.contains("define internal i32 @backseat.main()"), "{ir}");
    assert!(ir.contains("call i32 @backseat.main()"), "{ir}");
    assert!(ir.contains("define i32 @main()"), "{ir}");
}

#[test]
fn static_functions_are_internal_functions_named_by_their_path() {
    // Semantic analysis names static functions `Point::seen` (decision
    // 0020-classes-and-type-values, §13): they are internal functions under that symbol, and
    // `Point::main` collides neither with `backseat.main` nor with the C `main` wrapper. No
    // class type reaches LLVM.
    let mut program = Program::new();
    let seen = program
        .add_function(constant_function("Point::seen", 41))
        .unwrap();
    program
        .add_function(constant_function("Point::main", 1))
        .unwrap();
    add_entry(&mut program, forwarding_function("main", seen));

    let ir = lower(&program).unwrap();

    for expected in [
        "define internal i32 @\"Point::seen\"()",
        "define internal i32 @\"Point::main\"()",
        "call i32 @\"Point::seen\"()",
        "define internal i32 @backseat.main()",
        "define i32 @main()",
    ] {
        assert!(ir.contains(expected), "{expected}:\n{ir}");
    }
    assert!(!ir.contains("type"), "{ir}");
    insta::assert_snapshot!(ir);
}

#[test]
fn parameters_locals_and_arguments() {
    let mut program = Program::new();
    let mut add = Function::new("add", [Type::I32, Type::I32], Type::I32).unwrap();
    add.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(-1).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let add = program.add_function(add).unwrap();

    // A local of a function reference type carries no data and gets no storage.
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let reference = main.add_local(Type::Function(add)).unwrap();
    let result = main.add_local(Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            reference.into(),
            Constant::Function(add).into(),
        )],
        Terminator::call(
            add,
            vec![Constant::I32(1).into(), Constant::I32(i32::MIN).into()],
            result.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(3).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    add_entry(&mut program, main);

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn unit_is_erased() {
    // `nothing(%1: Unit, %2: I32) ~> Unit` returns `void` and takes only the `I32`.
    let mut program = Program::new();
    let mut nothing = Function::new("nothing", [Type::Unit, Type::I32], Type::Unit).unwrap();
    nothing
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Unit.into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let nothing = program.add_function(nothing).unwrap();

    // `forward() ~> Unit` calls `nothing` into its own return place, which has no storage.
    let mut forward = Function::new("forward", [], Type::Unit).unwrap();
    forward
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                nothing,
                vec![Constant::Unit.into(), Constant::I32(1).into()],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    forward
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    let forward = program.add_function(forward).unwrap();

    // `main` discards the result of `forward()` in a unit local, like an expression
    // statement, and assigns the unit value to another one.
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let discarded = main.add_local(Type::Unit).unwrap();
    let assigned = main.add_local(Type::Unit).unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(assigned.into(), Constant::Unit.into())],
        Terminator::call(forward, Vec::new(), discarded.into(), BlockId::new(1)),
    ))
    .unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(42).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    add_entry(&mut program, main);

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn functions_involving_token_sequences_trap() {
    let tokens = |index| Constant::TokenSequence(TokenSequenceHandle::new(index));
    let mut program = Program::new();
    // `make() ~> TokenSequence` returns a literal: its return type becomes `void`.
    let mut make = Function::new("make", [], Type::TokenSequence).unwrap();
    make.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            tokens(0).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let make = program.add_function(make).unwrap();

    // `take(%1: TokenSequence) ~> I32` involves the type through its parameter, which is left
    // out of the LLVM signature.
    let mut take = Function::new("take", [Type::TokenSequence], Type::I32).unwrap();
    take.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(7).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let take = program.add_function(take).unwrap();

    // `emit() ~> Unit` discards the result of `make()` in a local of the type.
    let mut emit = Function::new("emit", [], Type::Unit).unwrap();
    let discarded = emit.add_local(Type::TokenSequence).unwrap();
    emit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(make, Vec::new(), discarded.into(), BlockId::new(1)),
    ))
    .unwrap();
    emit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Unit.into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let emit = program.add_function(emit).unwrap();

    // `pass() ~> I32` involves the type only through the constant of its argument.
    let mut pass = Function::new("pass", [], Type::I32).unwrap();
    pass.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            take,
            vec![tokens(1).into()],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    pass.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let pass = program.add_function(pass).unwrap();

    // `port() ~> I32` calls `emit` and `pass` without involving the type itself, so it is
    // lowered normally.
    let mut port = Function::new("port", [], Type::I32).unwrap();
    let unit = port.add_local(Type::Unit).unwrap();
    port.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(emit, Vec::new(), unit.into(), BlockId::new(1)),
    ))
    .unwrap();
    port.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            pass,
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(2),
        ),
    ))
    .unwrap();
    port.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(port).unwrap();
    add_entry(&mut program, constant_function("main", 42));

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn functions_involving_types_trap() {
    let i32_type = Constant::Type(TypeHandle::new(0));
    let mut program = Program::new();
    // `Pick() ~> Type { I32 }`: its return type becomes `void`.
    let mut pick = Function::new("Pick", [], Type::Type).unwrap();
    pick.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            i32_type.into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(pick).unwrap();

    // `size(%1: Type) ~> I32` involves the type through its parameter, which is left out of
    // the LLVM signature.
    let mut size = Function::new("size", [Type::Type], Type::I32).unwrap();
    size.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(4).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let size = program.add_function(size).unwrap();

    // `unused() ~> I32 { I32; 0 }` discards a type value in a local of the type.
    let mut unused = Function::new("unused", [], Type::I32).unwrap();
    let discarded = unused.add_local(Type::Type).unwrap();
    unused
        .add_block(BasicBlock::with_terminator(
            vec![
                Statement::assign(discarded.into(), i32_type.into()),
                Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(0).into()),
            ],
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(unused).unwrap();

    // `measure() ~> I32` involves the type only through the constant of its argument.
    let mut measure = Function::new("measure", [], Type::I32).unwrap();
    measure
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                size,
                vec![i32_type.into()],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    measure
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(measure).unwrap();
    add_entry(&mut program, constant_function("main", 42));

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn copies_load_locals_and_intrinsic_calls_trap() {
    let mut program = Program::new();
    // `port() ~> I32` reads `PORT`: an intrinsic call is compile-time only, so the function is
    // lowered as a trap.
    let mut port = Function::new("port", [], Type::I32).unwrap();
    port.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::intrinsic(
            Intrinsic::ReadEnv,
            vec![Constant::TokenSequence(TokenSequenceHandle::new(0)).into()],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    port.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(port).unwrap();

    // `first(%1: I32, %2: Unit) ~> I32` returns a copy of its first parameter.
    let mut first = Function::new("first", [Type::I32, Type::Unit], Type::I32).unwrap();
    first
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(LocalId::new(1).into()),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let first = program.add_function(first).unwrap();

    // `main` passes copies of an `I32` local and a unit local, which is left out of the call.
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let value = main.add_local(Type::I32).unwrap();
    let unit = main.add_local(Type::Unit).unwrap();
    let copied = main.add_local(Type::Unit).unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![
            Statement::assign(value.into(), Constant::I32(42).into()),
            Statement::assign(unit.into(), Constant::Unit.into()),
            Statement::assign(copied.into(), Operand::Copy(unit.into())),
        ],
        Terminator::call(
            first,
            vec![Operand::Copy(value.into()), Operand::Copy(unit.into())],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    add_entry(&mut program, main);

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn a_function_that_splices_is_lowered_as_a_trap() {
    // `count() ~> I32` creates `{ $(1) }` before it returns 1: a splice creates a token
    // sequence, which only exists at compile time.
    let mut program = Program::new();
    let mut count = Function::new("count", [], Type::I32).unwrap();
    let tokens = count.add_local(Type::TokenSequence).unwrap();
    count
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::splice(
                SpliceLiteral::new(0),
                vec![Constant::I32(1).into()],
                tokens.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    count
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(1).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(count).unwrap();
    add_entry(&mut program, constant_function("main", 42));

    let module = lower(&program).unwrap();
    assert!(
        module.contains(
            "define internal i32 @count() {\nstart:\n  call void @llvm.trap()\n  unreachable\n}"
        ),
        "{module}"
    );
}

#[test]
fn a_function_that_creates_a_type_is_lowered_as_a_trap() {
    // `count() ~> I32` creates `class { }` before it returns 1: a created type only exists at
    // compile time (decision 0022-factories-and-identity, §2).
    let mut program = Program::new();
    let mut count = Function::new("count", [], Type::I32).unwrap();
    let this = count.add_local(Type::Type).unwrap();
    count
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::class(
                ClassLiteral::new(0),
                ClassStep::Begin,
                Vec::new(),
                this.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    count
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(1).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(count).unwrap();
    add_entry(&mut program, constant_function("main", 42));

    let module = lower(&program).unwrap();
    assert!(
        module.contains(
            "define internal i32 @count() {\nstart:\n  call void @llvm.trap()\n  unreachable\n}"
        ),
        "{module}"
    );
}

#[test]
fn path_calls_and_checks_of_per_call_values_are_lowered_as_traps() {
    // `size() ~> I32` returns `Point::size()` through a path call and a check of its result as
    // `I32`; `spliced() ~> I32` checks a per-call value as "can be spliced" before it returns 1.
    // Values known per call exist only in compile-time-only functions (decision 0029, §8).
    let mut program = Program::new();
    let mut size = Function::new("size", [], Type::I32).unwrap();
    let result = size.add_local(Type::PerCall).unwrap();
    size.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::path_call(
            Constant::Type(TypeHandle::new(0)).into(),
            "size",
            Vec::new(),
            result.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    size.add_block(BasicBlock::with_terminator(
        vec![Statement::check(
            CheckPoint::new(0),
            LocalId::RETURN_PLACE.into(),
            Operand::Copy(result.into()),
            Type::I32,
        )],
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(size).unwrap();
    let mut spliced = Function::new("spliced", [], Type::I32).unwrap();
    let value = spliced.add_local(Type::PerCall).unwrap();
    let checked = spliced.add_local(Type::Spliceable).unwrap();
    spliced
        .add_block(BasicBlock::with_terminator(
            vec![
                Statement::check(
                    CheckPoint::new(1),
                    checked.into(),
                    Operand::Copy(value.into()),
                    Type::Spliceable,
                ),
                Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(1).into()),
            ],
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(spliced).unwrap();
    add_entry(&mut program, constant_function("main", 42));

    insta::assert_snapshot!(lower(&program).unwrap());
}

#[test]
fn main_returning_unit_is_rejected() {
    let mut program = Program::new();
    let mut main = Function::new("main", [], Type::Unit).unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Unit.into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let main = add_entry(&mut program, main);

    assert_eq!(
        lowering_error(&program),
        LoweringError::InvalidMainSignature { function: main }
    );
}

#[test]
fn call_may_return_to_the_entry_block() {
    // `bb0: %0 = call main() on_return bb0`: LLVM's entry block must not have predecessors, so
    // lowering adds a separate `start` block.
    let mut program = Program::new();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(0),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::ENTRY,
        ),
    ))
    .unwrap();
    add_entry(&mut program, main);

    let ir = lower(&program).unwrap();

    assert!(ir.contains("br label %bb0"), "{ir}");
}

#[test]
fn invalid_program_is_rejected_with_validation_errors() {
    let mut program = reference_program();
    program
        .add_function(Function::new("empty", [], Type::I32).unwrap())
        .unwrap();

    let error = lowering_error(&program);

    let LoweringError::InvalidProgram { errors } = &error else {
        panic!("unexpected error: {error}");
    };
    assert_eq!(Err(errors.clone()), program.validate());
    assert_eq!(
        error.to_string(),
        "cannot lower an invalid BIR program: fn2 has no entry block"
    );
}

#[test]
fn all_validation_errors_are_reported() {
    let mut program = reference_program();
    program
        .add_function(Function::new("empty", [], Type::I32).unwrap())
        .unwrap();
    program
        .add_function(Function::new("other", [], Type::I32).unwrap())
        .unwrap();

    assert_eq!(
        lowering_error(&program).to_string(),
        "cannot lower an invalid BIR program: fn2 has no entry block; fn3 has no entry block"
    );
}

#[test]
fn program_without_main_is_rejected() {
    let mut program = Program::new();
    program
        .add_function(constant_function("answer", 42))
        .unwrap();

    let error = lowering_error(&program);

    assert_eq!(error, LoweringError::MissingMain);
    assert_eq!(
        error.to_string(),
        "cannot lower a program without a `main` function"
    );
    assert_eq!(lowering_error(&Program::new()), LoweringError::MissingMain);
}

#[test]
fn a_function_named_main_is_not_the_entry_function_by_its_name() {
    // The entry is the function that the program records, never the one named `main`.
    let mut program = Program::new();
    program.add_function(constant_function("main", 1)).unwrap();
    assert_eq!(lowering_error(&program), LoweringError::MissingMain);

    let mut program = Program::new();
    program
        .add_function(constant_function("helper", 1))
        .unwrap();
    add_entry(&mut program, constant_function("start", 2));
    let ir = lower(&program).unwrap();
    assert!(ir.contains("define internal i32 @helper()"), "{ir}");
    assert!(ir.contains("define internal i32 @backseat.main()"), "{ir}");
    assert!(!ir.contains("@start"), "{ir}");
}

#[test]
fn an_entry_that_names_an_extern_function_is_rejected() {
    let mut program = Program::new();
    let putchar = program
        .add_extern_function(ExternFunction::new(
            "putchar",
            Signature::new([Type::I32], Type::I32),
        ))
        .unwrap();
    program.set_entry(putchar);

    assert_eq!(lowering_error(&program), LoweringError::MissingMain);
}

/// The BIR of a project (decision 0025-modules-imports-and-the-scheduler, §9), as semantic
/// analysis builds it: every function is named with its module path, the extern function
/// `helper` keeps its C name beside the function `main::helper`, `shapes::main` is an ordinary
/// function, and the program records `main::main` as its entry function:
///
/// ```text
/// // src/c.bs
/// export unsafe extern function helper(x: I32) ~> I32;
///
/// // src/main.bs
/// function helper() ~> I32 { unsafe { c::helper(1) } }
/// function main() ~> I32 { helper() }
///
/// // src/shapes.bs
/// export function main() ~> I32 { 2 }
/// ```
fn project_program() -> Program {
    let mut program = Program::new();
    let extern_helper = program
        .add_extern_function(ExternFunction::new(
            "helper",
            Signature::new([Type::I32], Type::I32),
        ))
        .unwrap();
    let mut helper = Function::new("main::helper", [], Type::I32).unwrap();
    helper
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                extern_helper,
                vec![Constant::I32(1).into()],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    helper
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    let helper = program.add_function(helper).unwrap();
    add_entry(&mut program, forwarding_function("main::main", helper));
    program
        .add_function(constant_function("shapes::main", 2))
        .unwrap();
    program
}

#[test]
fn project_program_llvm_ir() {
    let context = LlvmContext::new();
    let module = lower_program(
        &context,
        &project_program(),
        Target::x86_64_unknown_linux_gnu(),
        "shapes_demo",
    )
    .unwrap();

    insta::assert_snapshot!(module.llvm_ir());
}

#[test]
fn main_with_parameters_is_rejected() {
    let mut program = Program::new();
    let mut main = Function::new("main", [Type::I32], Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let main = add_entry(&mut program, main);

    let error = lowering_error(&program);

    assert_eq!(
        error,
        LoweringError::InvalidMainSignature { function: main }
    );
    assert_eq!(
        error.to_string(),
        "cannot lower `main` (fn0): its signature must be `() ~> I32`"
    );
}

#[test]
fn main_with_function_reference_result_is_rejected() {
    let mut program = Program::new();
    let mut main = Function::new("main", [], Type::Function(FuncId::new(0))).unwrap();
    main.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Function(FuncId::new(0)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let main = add_entry(&mut program, main);

    assert_eq!(
        lowering_error(&program),
        LoweringError::InvalidMainSignature { function: main }
    );
}

#[test]
fn function_reference_parameter_is_unsupported() {
    let mut program = reference_program();
    let mut takes_function =
        Function::new("f", [Type::Function(FuncId::new(0))], Type::I32).unwrap();
    takes_function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(0).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let takes_function = program.add_function(takes_function).unwrap();

    let error = lowering_error(&program);

    assert_eq!(
        error,
        LoweringError::UnsupportedSignature {
            function: takes_function,
            ty: Type::Function(FuncId::new(0)),
        }
    );
    assert_eq!(
        error.to_string(),
        "cannot lower fn2: parameters and return values of type function fn0 are not supported"
    );
}

#[test]
fn duplicate_function_names_are_rejected() {
    let mut program = reference_program();
    program
        .add_function(constant_function("answer", 0))
        .unwrap();

    let error = lowering_error(&program);

    assert_eq!(
        error,
        LoweringError::SymbolRenamed {
            expected: "answer".to_owned(),
            actual: "answer.1".to_owned(),
        }
    );
    assert_eq!(
        error.to_string(),
        "LLVM renamed the function `answer` to `answer.1`"
    );
}

#[test]
fn duplicate_main_functions_are_rejected() {
    let mut program = reference_program();
    program.add_function(constant_function("main", 0)).unwrap();

    assert_eq!(
        lowering_error(&program),
        LoweringError::SymbolRenamed {
            expected: "main".to_owned(),
            actual: "main.1".to_owned(),
        }
    );
}

#[test]
fn function_named_like_the_renamed_main_is_rejected() {
    let mut program = reference_program();
    program
        .add_function(constant_function("backseat.main", 0))
        .unwrap();

    assert_eq!(
        lowering_error(&program),
        LoweringError::SymbolRenamed {
            expected: "backseat.main".to_owned(),
            actual: "backseat.main.1".to_owned(),
        }
    );
}

#[test]
fn name_with_nul_character_is_rejected() {
    let mut program = reference_program();
    program.add_function(constant_function("a\0b", 0)).unwrap();

    assert_eq!(
        lowering_error(&program),
        LoweringError::SymbolRenamed {
            expected: "a\0b".to_owned(),
            actual: "a".to_owned(),
        }
    );
}

#[test]
fn verifier_failure_is_reported_instead_of_the_module() {
    // Names starting with `llvm.` are reserved for intrinsics, which must not be defined.
    let mut program = reference_program();
    program
        .add_function(constant_function("llvm.backseat.test", 0))
        .unwrap();

    let error = lowering_error(&program);

    let LoweringError::Verification(verification) = &error else {
        panic!("unexpected error: {error}");
    };
    assert!(
        verification
            .message()
            .contains("llvm intrinsics cannot be defined"),
        "unexpected verifier message: {}",
        verification.message()
    );
    assert!(
        error
            .to_string()
            .starts_with("LLVM module verification failed: "),
        "{error}"
    );
}
