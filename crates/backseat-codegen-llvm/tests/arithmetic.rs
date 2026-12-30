//! Tests of the lowering of the arithmetic intrinsics (decision 0033 §5, §6): `add_i32`,
//! `sub_i32` and `mul_i32` call LLVM's signed overflow intrinsics, `neg_i32` subtracts from `0`,
//! the overflow flag branches to a block that traps, and a function that calls them keeps its
//! body. The LLVM IR is compared with reviewed `insta` snapshots in `tests/snapshots/`; native
//! executables built from such BIR are linked with the dev shell's `clang` and run.
#![cfg(test)]

use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU32, Ordering};

use backseat_base::Target;
use backseat_codegen_llvm::{LlvmContext, lower_program};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, Program,
    Terminator, TokenSequenceHandle, Type,
};

/// Lowers `program` for `x86_64-unknown-linux-gnu` into a module named `test.bs` and returns
/// its textual LLVM IR.
fn lower(program: &Program) -> String {
    let context = LlvmContext::new();
    lower_program(
        &context,
        program,
        Target::x86_64_unknown_linux_gnu(),
        "test.bs",
    )
    .unwrap()
    .llvm_ir()
}

/// A function `name` whose `bb0` stores `intrinsic(args)` in the return place and whose `bb1`
/// returns, with one `I32` parameter per entry of `params`.
fn computes(name: &str, params: &[Type], intrinsic: Intrinsic, args: Vec<Operand>) -> Function {
    let mut function = Function::new(name, params.iter().copied(), Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                intrinsic,
                args,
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

/// A copy of the parameter `%index`.
fn param(index: u32) -> Operand {
    Operand::Copy(LocalId::new(index).into())
}

/// The function `name(%1: I32, %2: I32) ~> I32` that returns `intrinsic(%1, %2)`, or
/// `name(%1: I32) ~> I32` that returns `intrinsic(%1)` for `neg_i32`.
fn arithmetic(name: &str, intrinsic: Intrinsic) -> Function {
    if intrinsic == Intrinsic::NegI32 {
        computes(name, &[Type::I32], intrinsic, vec![param(1)])
    } else {
        computes(
            name,
            &[Type::I32, Type::I32],
            intrinsic,
            vec![param(1), param(2)],
        )
    }
}

/// A program whose `main` returns `intrinsic(operands)` with constant operands.
fn computing_main(intrinsic: Intrinsic, operands: &[i32]) -> Program {
    let mut program = Program::new();
    let args = operands
        .iter()
        .map(|&value| Constant::I32(value).into())
        .collect();
    let main = program
        .add_function(computes("main", &[], intrinsic, args))
        .unwrap();
    program.set_entry(main);
    program
}

#[test]
fn each_arithmetic_intrinsic_calls_its_overflow_intrinsic_and_traps_on_overflow() {
    let mut program = Program::new();
    let mut ids: Vec<FuncId> = Vec::new();
    for (name, intrinsic) in [
        ("add", Intrinsic::AddI32),
        ("sub", Intrinsic::SubI32),
        ("mul", Intrinsic::MulI32),
        ("neg", Intrinsic::NegI32),
    ] {
        ids.push(program.add_function(arithmetic(name, intrinsic)).unwrap());
    }
    // `main` returns `add(40, 2)`.
    let mut main = Function::new("main", [], Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            ids[0],
            vec![Constant::I32(40).into(), Constant::I32(2).into()],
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
    let main = program.add_function(main).unwrap();
    program.set_entry(main);
    let ir = lower(&program);
    for call in [
        "call { i32, i1 } @llvm.sadd.with.overflow.i32(i32 %copy, i32 %copy1)",
        "call { i32, i1 } @llvm.ssub.with.overflow.i32(i32 %copy, i32 %copy1)",
        "call { i32, i1 } @llvm.smul.with.overflow.i32(i32 %copy, i32 %copy1)",
        // `neg_i32` is `0 - x`.
        "call { i32, i1 } @llvm.ssub.with.overflow.i32(i32 0, i32 %copy)",
    ] {
        assert!(ir.contains(call), "{call}\n{ir}");
    }
    assert_eq!(
        ir.matches("br i1 %overflowed, label %overflow, label %no_overflow")
            .count(),
        4,
        "{ir}"
    );
    insta::assert_snapshot!(ir);
}

#[test]
fn a_function_that_calls_an_arithmetic_intrinsic_is_not_a_trapping_body() {
    // `port() ~> I32` reads `PORT` and is lowered as a trap; `add` is lowered normally.
    let mut program = Program::new();
    program
        .add_function(computes(
            "port",
            &[],
            Intrinsic::ReadEnv,
            vec![Constant::TokenSequence(TokenSequenceHandle::new(0)).into()],
        ))
        .unwrap();
    program
        .add_function(arithmetic("add", Intrinsic::AddI32))
        .unwrap();
    let main = program
        .add_function(computes(
            "main",
            &[],
            Intrinsic::NegI32,
            vec![Constant::I32(-7).into()],
        ))
        .unwrap();
    program.set_entry(main);
    let ir = lower(&program);
    let body = |name: &str| {
        let (_, rest) = ir.split_once(&format!("@{name}(")).unwrap();
        rest.split_once("\n}\n").unwrap().0.to_owned()
    };
    let port = body("port");
    assert!(port.contains("call void @llvm.trap()"), "{port}");
    assert!(!port.contains("bb0"), "{port}");
    for name in ["add", "backseat.main"] {
        let function = body(name);
        assert!(function.contains("ret i32 %result"), "{function}");
        assert!(function.contains("no_overflow:"), "{function}");
        // Only the overflowing path traps.
        let trap = function.find("call void @llvm.trap()").unwrap();
        let overflow = function.find("overflow:").unwrap();
        assert!(overflow < trap, "{function}");
    }
}

/// A fresh, uniquely named directory under the system temporary directory, removed on drop.
struct TempDir {
    /// The path of the directory.
    path: PathBuf,
}

impl TempDir {
    /// Creates the directory.
    fn new() -> Self {
        /// Distinguishes the directories of tests that run in parallel in this process.
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "backseat-codegen-llvm-arithmetic-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Lowers `program` for `x86_64-unknown-linux-gnu`, links it with `clang` and LLD as the
/// driver does for a glibc target, runs it and returns how it ended.
fn run(program: &Program) -> ExitStatus {
    let dir = TempDir::new();
    let object = dir.path.join("program.o");
    let executable = dir.path.join("program");
    let context = LlvmContext::new();
    lower_program(
        &context,
        program,
        Target::x86_64_unknown_linux_gnu(),
        "test.bs",
    )
    .unwrap()
    .write_object(&object)
    .unwrap();
    let linked = Command::new("clang")
        .args([
            "--target=x86_64-unknown-linux-gnu",
            "-fuse-ld=lld",
            "-pie",
            "-o",
        ])
        .arg(&executable)
        .arg(&object)
        .env_remove("NIX_LDFLAGS")
        .output()
        .unwrap();
    assert!(
        linked.status.success(),
        "{}",
        String::from_utf8_lossy(&linked.stderr)
    );
    Command::new(&executable).status().unwrap()
}

#[test]
fn an_executable_returns_the_result_and_traps_only_on_overflow() {
    for (intrinsic, operands, status) in [
        (Intrinsic::AddI32, &[40, 2][..], 42),
        // `2147483647 + 0` is the largest `I32`, whose low 8 bits are 255.
        (Intrinsic::AddI32, &[2_147_483_647, 0], 255),
        (Intrinsic::SubI32, &[50, 8], 42),
        (Intrinsic::MulI32, &[6, 7], 42),
        // `-(-42)`.
        (Intrinsic::NegI32, &[-42], 42),
    ] {
        let ended = run(&computing_main(intrinsic, operands));
        assert_eq!(ended.code(), Some(status), "{intrinsic} {operands:?}");
    }
    let trap_signal = Target::x86_64_unknown_linux_gnu().trap_signal();
    for (intrinsic, operands) in [
        (Intrinsic::AddI32, &[2_147_483_647, 1][..]),
        (Intrinsic::SubI32, &[-2_147_483_647, 2]),
        (Intrinsic::MulI32, &[65536, 65536]),
        (Intrinsic::NegI32, &[i32::MIN]),
    ] {
        let ended = run(&computing_main(intrinsic, operands));
        assert_eq!(ended.code(), None, "{intrinsic} {operands:?}");
        assert_eq!(
            ended.signal(),
            Some(trap_signal),
            "{intrinsic} {operands:?}"
        );
    }
}
