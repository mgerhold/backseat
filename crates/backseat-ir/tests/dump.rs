//! Snapshot tests of the BIR dump: hand-built programs are dumped and
//! compared with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, LocalId, Program, Statement, Terminator, Type,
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
    let source =
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";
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
fn empty_program() {
    assert_eq!(Program::new().dump(), "");
}
