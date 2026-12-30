//! Snapshot tests of the BIR dump: hand-built programs are dumped and
//! compared with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_ir::{
    BasicBlock, BlockId, CheckPoint, ClassLiteral, ClassStep, Constant, ExternFunction, FuncId,
    Function, Intrinsic, LocalDecl, LocalId, Operand, Program, Signature, SpliceLiteral, Statement,
    Terminator, TokenSequenceHandle, Type, TypeHandle,
};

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
///
/// Statements and terminators carry spans into that source, as BIR built by
/// semantic analysis does.
fn reference_program() -> Program {
    let source = include_str!("../../../examples/answer.bs");
    let mut sources = SourceMap::new();
    let file = sources.add("answer.bs", source).unwrap();
    let span_of = |needle: &str| {
        let start = u32::try_from(source.find(needle).unwrap()).unwrap();
        let end = start + u32::try_from(needle.len()).unwrap();
        Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    };

    let mut program = Program::new();
    // Add both functions first, so bodies can refer to any function.
    let answer = program
        .add_function(Function::new("answer", [], Type::I32).unwrap())
        .unwrap();
    let main = program
        .add_function(Function::new("main", [], Type::I32).unwrap())
        .unwrap();

    let body = program.function_mut(answer).unwrap();
    body.add_block(BasicBlock::with_terminator(
        vec![
            Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(42).into())
                .with_span(span_of("42")),
        ],
        Terminator::return_().with_span(span_of("42")),
    ))
    .unwrap();

    let body = program.function_mut(main).unwrap();
    let entry = body.add_block(BasicBlock::new()).unwrap();
    let exit = body
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_().with_span(span_of("answer()")),
        ))
        .unwrap();
    body.block_mut(entry).unwrap().terminator = Some(
        Terminator::call(answer, Vec::new(), LocalId::RETURN_PLACE.into(), exit)
            .with_span(span_of("answer()")),
    );
    program
}

#[test]
fn reference_program_passes_the_validator() {
    assert_eq!(reference_program().validate(), Ok(()));
}

#[test]
fn reference_program_dump() {
    insta::assert_snapshot!(reference_program().dump());
}

#[test]
fn parameters_locals_and_arguments() {
    let mut program = Program::new();
    // Parameters show their source names, if they have them.
    let mut add = Function::with_params(
        "add",
        [
            LocalDecl::named(Type::I32, "a"),
            LocalDecl::named(Type::I32, "b"),
        ],
        Type::I32,
    )
    .unwrap();
    add.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::I32(-1).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let add = program.add_function(add).unwrap();

    let mut caller = Function::new("caller", [Type::I32], Type::I32).unwrap();
    let reference = caller.add_local(Type::Function(add)).unwrap();
    let result = caller.add_local(Type::I32).unwrap();
    caller
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                reference.into(),
                Constant::Function(add).into(),
            )],
            Terminator::call(
                add,
                vec![Constant::I32(1).into(), Constant::I32(2).into()],
                result.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    caller
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(3).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(caller).unwrap();

    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}

#[test]
fn unit_type_and_value() {
    // `function nothing(%1: Unit) ~> Unit { unit }` and a caller that
    // discards the result of a call of it in a temporary local.
    let mut program = Program::new();
    let mut nothing = Function::new("nothing", [Type::Unit], Type::Unit).unwrap();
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

    let mut main = Function::new("main", [], Type::I32).unwrap();
    let discarded = main.add_local(Type::Unit).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            nothing,
            vec![Constant::Unit.into()],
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
    program.add_function(main).unwrap();

    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}

#[test]
fn token_sequence_type_and_value() {
    // `function make() ~> TokenSequence { `{ x }` }` and a caller that
    // discards the result of a call of it in a temporary local.
    let mut program = Program::new();
    let mut make = Function::new("make", [], Type::TokenSequence).unwrap();
    make.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::TokenSequence(TokenSequenceHandle::new(0)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let make = program.add_function(make).unwrap();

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
    program.add_function(emit).unwrap();

    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}

/// `function Pick() ~> Type { I32 }`, `function Wrap(T: Type) ~> Type { T }`
/// and `function Make() ~> Type { Wrap(Unit) }`, with the handles `type0`
/// for `I32` and `type1` for `Unit`.
fn type_program() -> Program {
    let mut program = Program::new();
    let mut pick = Function::new("Pick", [], Type::Type).unwrap();
    pick.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Type(TypeHandle::new(0)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(pick).unwrap();

    let mut wrap =
        Function::with_params("Wrap", [LocalDecl::named(Type::Type, "T")], Type::Type).unwrap();
    wrap.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Operand::Copy(LocalId::new(1).into()),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let wrap = program.add_function(wrap).unwrap();

    let mut make = Function::new("Make", [], Type::Type).unwrap();
    make.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            wrap,
            vec![Constant::Type(TypeHandle::new(1)).into()],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    make.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    program.add_function(make).unwrap();
    program
}

#[test]
fn type_constants_are_dumped_by_their_names() {
    let mut program = type_program();
    assert_eq!(program.validate(), Ok(()));
    program.set_type_name(TypeHandle::new(0), "I32");
    program.set_type_name(TypeHandle::new(1), "Unit");
    assert_eq!(program.type_name(TypeHandle::new(1)), Some("Unit"));
    assert_eq!(program.type_name(TypeHandle::new(2)), None);
    insta::assert_snapshot!(program.dump());
}

#[test]
fn type_constants_without_names_show_their_handles() {
    let program = type_program();
    let pick = program.function(FuncId::new(0)).unwrap();
    assert_eq!(
        pick.dump(),
        "\
function Pick() ~> Type {
    local %0: Type // return place
    bb0:
        %0 = const type0: Type
        return
}
"
    );
    // A function outside a program gets its names from the caller.
    let make = program.function(FuncId::new(2)).unwrap();
    assert_eq!(
        make.dump_with_type_names(
            |handle| (handle == TypeHandle::new(1)).then(|| "Unit".to_owned())
        ),
        "\
function Make() ~> Type {
    local %0: Type // return place
    bb0:
        %0 = call const fn1(const Unit: Type) on_return bb1
    bb1:
        return
}
"
    );
    assert!(program.dump().contains("%0 = const type0: Type"));
}

#[test]
fn intrinsic_calls_and_copies() {
    // `function port() ~> I32 { read_env(`{ PORT }`) }` with the argument
    // as a constant, and `read_env(make())` with the argument copied from
    // the local that receives the result of `make`.
    let mut program = Program::new();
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

    let mut make = Function::new("make", [], Type::TokenSequence).unwrap();
    make.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::TokenSequence(TokenSequenceHandle::new(1)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let make = program.add_function(make).unwrap();

    let mut indirect = Function::new("indirect", [], Type::I32).unwrap();
    let tokens = indirect.add_local(Type::TokenSequence).unwrap();
    indirect
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(make, Vec::new(), tokens.into(), BlockId::new(1)),
        ))
        .unwrap();
    indirect
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                Intrinsic::ReadEnv,
                vec![Operand::Copy(tokens.into())],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(2),
            ),
        ))
        .unwrap();
    indirect
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(indirect).unwrap();

    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}

#[test]
fn arithmetic_intrinsic_calls() {
    // `function f(a: I32, b: I32) ~> I32 { let sum = add_i32(a, b); neg_i32(sum) }`
    // as semantic analysis would lower it, if a program could name the intrinsics.
    let mut program = Program::new();
    let mut function = Function::new("f", [Type::I32, Type::I32], Type::I32).unwrap();
    let sum = function.add_local(Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                Intrinsic::AddI32,
                vec![
                    Operand::Copy(LocalId::new(1).into()),
                    Operand::Copy(LocalId::new(2).into()),
                ],
                sum.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                Intrinsic::NegI32,
                vec![Operand::Copy(sum.into())],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(2),
            ),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    program.add_function(function).unwrap();
    assert_eq!(program.validate(), Ok(()));
    let dump = program.dump();
    assert!(
        dump.contains("%3 = intrinsic add_i32(copy %1, copy %2) on_return bb1"),
        "{dump}"
    );
    insta::assert_snapshot!(dump);
}

#[test]
fn invalid_program() {
    let mut program = Program::new();
    program
        .add_function(Function::new("empty", [], Type::I32).unwrap())
        .unwrap();
    let mut broken = Function::new("broken", [], Type::I32).unwrap();
    broken
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::new(7).into(),
                Constant::I32(0).into(),
            )],
            Terminator::call(
                FuncId::new(9),
                Vec::new(),
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    broken.add_block(BasicBlock::new()).unwrap();
    program.add_function(broken).unwrap();

    assert!(program.validate().is_err());
    insta::assert_snapshot!(program.dump());
}

#[test]
fn function_outside_a_program_is_dumped_with_its_name_alone() {
    // A compile-time evaluation unit `comptime answer()` calling `fn0`.
    let mut unit = Function::new("comptime@6:5", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(0),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        unit.dump(),
        "\
function comptime@6:5() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = call const fn0() on_return bb1
    bb1:
        return
}
"
    );

    // Parameters, other locals and a missing terminator use the program
    // dump's format.
    let mut function = Function::new("f", [Type::I32], Type::I32).unwrap();
    function.add_local(Type::I32).unwrap();
    function.add_block(BasicBlock::new()).unwrap();
    assert_eq!(
        function.dump(),
        "\
function f(%1: I32) ~> I32 {
    local %0: I32 // return place
    local %1: I32 // parameter
    local %2: I32
    bb0:
        <missing terminator>
}
"
    );
}

#[test]
fn empty_program() {
    assert_eq!(Program::new().dump(), "");
}

#[test]
fn header_notes_end_the_header_lines_as_comments() {
    let program = reference_program();
    let dump = program.dump_with_header_notes(|id| {
        (id == FuncId::new(0)).then(|| "injected by comptime@5:1 at 6:5".to_owned())
    });
    // Only the header of `answer` changes.
    assert_eq!(
        dump,
        program.dump().replace(
            "function fn0 answer() ~> I32 {\n",
            "function fn0 answer() ~> I32 { // injected by comptime@5:1 at 6:5\n"
        )
    );
    assert_ne!(dump, program.dump());
    // Without notes, the dump is the plain one.
    assert_eq!(program.dump_with_header_notes(|_| None), program.dump());
}

/// The BIR of the reference program of decision 0017 (`examples/hi.bs`), shortened to one
/// call, with a second extern function of several parameters that returns `Unit`:
///
/// ```text
/// unsafe extern function putchar(c: I32) ~> I32;
///
/// unsafe extern function pair(a: I32, b: I32) ~> Unit;
///
/// function main() ~> I32 {
///     unsafe {
///         putchar(72);
///         0
///     }
/// }
/// ```
fn extern_program() -> Program {
    let mut program = Program::new();
    let putchar = program
        .add_extern_function(ExternFunction::new(
            "putchar",
            Signature::new([Type::I32], Type::I32),
        ))
        .unwrap();
    program
        .add_extern_function(ExternFunction::new(
            "pair",
            Signature::new([Type::I32, Type::I32], Type::Unit),
        ))
        .unwrap();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    let result = main.add_local(Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            putchar,
            vec![Constant::I32(72).into()],
            result.into(),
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
    program.add_function(main).unwrap();
    program
}

#[test]
fn extern_functions_and_their_calls() {
    // Extern functions are single lines in the function table (decision 0017, §3, §6).
    let program = extern_program();
    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}

#[test]
fn header_notes_end_the_lines_of_extern_functions() {
    let program = extern_program();
    let dump = program.dump_with_header_notes(|id| {
        (id == FuncId::new(0)).then(|| "injected by comptime@5:1 at 6:5".to_owned())
    });
    assert_eq!(
        dump,
        program.dump().replace(
            "extern function fn0 putchar(%1: I32) ~> I32;\n",
            "extern function fn0 putchar(%1: I32) ~> I32; // injected by comptime@5:1 at 6:5\n"
        )
    );
    assert_ne!(dump, program.dump());
}

#[test]
fn splices_are_dumped_with_their_literal_and_values() {
    // `function make(tokens: TokenSequence) ~> TokenSequence { `{ $(1) $(tokens) }` }`
    // as the evaluation of the first literal with splices.
    let mut make = Function::new("make", [Type::TokenSequence], Type::TokenSequence).unwrap();
    make.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::splice(
            SpliceLiteral::new(0),
            vec![
                Constant::I32(1).into(),
                Operand::Copy(LocalId::new(1).into()),
            ],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    make.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let mut program = Program::new();
    program.add_function(make).unwrap();

    assert_eq!(program.validate(), Ok(()));
    let dump = program.dump();
    assert!(
        dump.contains("        %0 = splice literal0(const 1: I32, copy %1) on_return bb1\n"),
        "{dump}"
    );
}

#[test]
fn class_steps_are_dumped_with_their_literal_and_values() {
    // `function Make() ~> Type { class { value: I32; } }`.
    let mut make = Function::new("Make", [], Type::Type).unwrap();
    let this = make.add_local(Type::Type).unwrap();
    let steps = [
        (ClassStep::Begin, Vec::new(), this),
        (
            ClassStep::Member(0),
            vec![
                Operand::Copy(this.into()),
                Constant::Type(TypeHandle::new(0)).into(),
            ],
            this,
        ),
        (
            ClassStep::End,
            vec![Operand::Copy(this.into())],
            LocalId::RETURN_PLACE,
        ),
    ];
    for (index, (step, args, destination)) in steps.into_iter().enumerate() {
        let target = BlockId::new(u32::try_from(index).unwrap() + 1);
        make.add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::class(ClassLiteral::new(0), step, args, destination.into(), target),
        ))
        .unwrap();
    }
    make.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let mut program = Program::new();
    program.add_function(make).unwrap();
    program.set_type_name(TypeHandle::new(0), "I32");

    assert_eq!(program.validate(), Ok(()));
    let dump = program.dump();
    for line in [
        "%1 = class begin class0() on_return bb1\n",
        "%1 = class member 0 class0(copy %1, const I32: Type) on_return bb2\n",
        "%0 = class end class0(copy %1) on_return bb3\n",
    ] {
        assert!(dump.contains(line), "{dump}");
    }
}

#[test]
fn path_calls_and_checks_of_per_call_values() {
    // A factory `Wrap(T: Type)` that calls `T::size()`, passes the result to `T::Make(…, 1)`
    // and splices that result twice: checked as `Type` and as "can be spliced" (decision 0029
    // §5, §8).
    let mut wrap = Function::with_params(
        "Wrap",
        [LocalDecl::named(Type::Type, "T")],
        Type::TokenSequence,
    )
    .unwrap();
    let t = LocalId::new(1);
    let size = wrap.add_local(Type::PerCall).unwrap();
    let made = wrap.add_local(Type::PerCall).unwrap();
    let ty = wrap.add_local(Type::Type).unwrap();
    let spliceable = wrap.add_local(Type::Spliceable).unwrap();
    let copy = |local: LocalId| Operand::Copy(local.into());
    wrap.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::path_call(copy(t), "size", Vec::new(), size.into(), BlockId::new(1)),
    ))
    .unwrap();
    wrap.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::path_call(
            copy(t),
            "Make",
            vec![copy(size), Constant::I32(1).into()],
            made.into(),
            BlockId::new(2),
        ),
    ))
    .unwrap();
    wrap.add_block(BasicBlock::with_terminator(
        vec![
            Statement::check(CheckPoint::new(0), ty.into(), copy(made), Type::Type),
            Statement::check(
                CheckPoint::new(1),
                spliceable.into(),
                copy(made),
                Type::Spliceable,
            ),
        ],
        Terminator::splice(
            SpliceLiteral::new(0),
            vec![copy(ty), copy(spliceable)],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(3),
        ),
    ))
    .unwrap();
    wrap.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let mut program = Program::new();
    program.add_function(wrap).unwrap();

    assert_eq!(program.validate(), Ok(()));
    insta::assert_snapshot!(program.dump());
}
