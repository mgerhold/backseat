//! The Backseat Intermediate Representation (BIR): data types, structural
//! validator and textual dump.
//!
//! BIR is typed and control-flow based: functions consist of typed locals
//! and basic blocks of statements ended by a terminator; it does not require
//! SSA (architecture document §3.3). This crate defines the Milestone 1
//! subset (constants, direct calls and returns), extended by the unit type,
//! the token-sequence type and the calls of compiler intrinsics of
//! Milestone 3a and by parameters and extern functions of Milestone 3a.1.
//!
//! # Structure
//!
//! - A [`Program`] is a table of functions referenced by [`FuncId`]:
//!   [`Function`]s with a body and [`ExternFunction`]s, which have a name
//!   and a [`Signature`] but no body and are defined outside the program,
//!   for example in the C library (decision 0017-first-output-slice, §3,
//!   §6). Both kinds share the ID space and are called the same way. The
//!   program records its entry function ([`Program::entry`]), the function
//!   that a native executable runs, which semantic analysis determines
//!   (decision 0025-modules-imports-and-the-scheduler, §9); the dump does
//!   not show it.
//! - A [`Function`] has typed locals referenced by [`LocalId`]: the return
//!   place `%0`, then one local per parameter (`%1` to `%n`), then all other
//!   locals. Its basic blocks are referenced by [`BlockId`]; execution
//!   starts at the entry block `bb0`.
//! - A [`BasicBlock`] holds [`Statement`]s and ends with a [`Terminator`].
//!   Both carry an optional source [`Span`](backseat_base::Span).
//! - A statement is an assignment of an [`Operand`] to a [`Place`] or a
//!   check (see below). An operand is a constant or the copy of a place
//!   (`copy %1`). The
//!   terminators are `return`, which returns the value of the return place,
//!   a call, which stores the callee's return value in a place and continues
//!   at a target block, and the call of an [`Intrinsic`] (decision record
//!   0015-capability-gate, §2), which does the same for a built-in operation
//!   of the compiler: `%2 = intrinsic read_env(copy %1) on_return bb1`, or
//!   `%3 = intrinsic add_i32(copy %1, copy %2) on_return bb1` for one of the
//!   arithmetic intrinsics, which are not compile-time-only (decision record
//!   0033-core-library-and-prelude, §5). An intrinsic is not a function and
//!   has no [`FuncId`]. The evaluation of a
//!   token-sequence literal with splices (decision record 0021-reflection,
//!   §5) is a terminator of its own, which names the literal by an opaque
//!   [`SpliceLiteral`] and passes the values of the splices to the host:
//!   `%3 = splice literal0(const 1: I32, copy %2) on_return bb2`. It is no
//!   intrinsic, so that no name in source code denotes it. Likewise, the
//!   creation of a type by an anonymous class expression (decision record
//!   0022-factories-and-identity, §3) is a terminator of its own, which
//!   names the class expression by an opaque [`ClassLiteral`] and performs
//!   one [`ClassStep`] of the creation through the host: `%1 = class begin
//!   class0() on_return bb1`, `%1 = class member 0 class0(copy %1, const
//!   I32: Type) on_return bb2`, `%2 = class end class0(copy %1) on_return
//!   bb3`.
//! - A dependent path call `T::name(args)` in a compile-time-only function
//!   (decision record 0029-parameter-dependent-paths, §8) is a terminator of
//!   its own, which names the static function by its name and takes the
//!   type value on the left as an operand: `%2 = path_call copy %1::Make(const
//!   1: I32) on_return bb1`. Its callee is looked up when it runs, so its
//!   destination has the type `PerCall` (below) and its arguments are not
//!   checked against parameters here. A check point of such a value is the
//!   statement `%3 = check point0 copy %2 as Type`: it stores the value in a
//!   place of the expected type if its type matches, and names the check
//!   point by an opaque [`CheckPoint`], which the producer of the BIR maps to
//!   the use site and the static check it stands for.
//! - Types ([`Type`]) are `I32`, the unit type `Unit` (decision record
//!   0013-compile-time-blocks, §4), whose only value is the constant
//!   `const unit`, the compile-time-only type `TokenSequence` (decision
//!   record 0016-token-sequences-and-inject, §2), the compile-time-only
//!   type `Type` of type values (decision record
//!   0020-classes-and-type-values, §6), and the per-function type
//!   of a function reference, the type of a function [`Constant`] such as a
//!   callee. `Unit` is an ordinary type in BIR: a function without a useful
//!   result returns it, and the value of an expression statement is stored
//!   in a local that is never read, also if it is a unit value. Only native
//!   code generation erases it.
//! - A value of type `TokenSequence` is a [`TokenSequenceHandle`], an
//!   opaque reference to a token sequence that the host owns; its constant
//!   is dumped as `const tokens0`. BIR never looks into a sequence. The type
//!   has no runtime representation: native code generation lowers every
//!   function that involves it with a body that traps.
//! - Two compile-time-only types have no values of their own (decision
//!   record 0029-parameter-dependent-paths, §8): `PerCall`, the type of a
//!   value known per call, the result of a path call, and `Spliceable`, the
//!   type of a per-call value that a check found to be spliceable (an `I32`,
//!   a `TokenSequence` or a `Type`, the form "can be spliced" of decision
//!   record 0021-reflection, §6). A value stored in a local of either type
//!   keeps its own type, which a check compares with the expected one
//!   ([`Type::holds`]). The validator allows an operand of type `PerCall`
//!   only as the operand of a check, as an argument of a path call and in
//!   assignments between `PerCall` locals, and an operand of type
//!   `Spliceable` only as a value of a splice and in assignments between
//!   `Spliceable` locals; a check takes a `PerCall` operand and stores in a
//!   place of its expected type, the left side of a path call is a `Type`,
//!   and no signature has either type. Native code generation lowers every
//!   function that involves them, a check or a path call with a body that
//!   traps.
//! - A value of type `Type` is a [`TypeHandle`], an opaque reference to a
//!   type that the producer of the BIR (semantic analysis) owns. Its
//!   constant is dumped with the type's name, `const I32: Type`, if the
//!   program knows the name ([`Program::set_type_name`]), otherwise with the
//!   handle, `const type3: Type`. Like `TokenSequence`, the type has no
//!   runtime representation, and native code generation lowers every
//!   function that involves it with a body that traps.
//!
//! Construction does not enforce the structural rules, so a BIR program can
//! be built step by step and inspected while incomplete.
//! [`Program::validate`] checks the rules and reports every violation as a
//! [`ValidationError`]. [`Function::validate`] checks a single function by
//! the same rules against a table of the [`Signature`]s of the functions it
//! may call, without their bodies (decision record
//! 0010-interpreter-and-host-interface, §5).
//!
//! # Dump format
//!
//! [`Program::dump`] produces a deterministic text for debugging and
//! snapshot tests. The reference program
//!
//! ```text
//! function answer() ~> I32 {
//!     42
//! }
//!
//! function main() ~> I32 {
//!     answer()
//! }
//! ```
//!
//! corresponds to this BIR:
//!
//! ```
//! use backseat_ir::{BasicBlock, BlockId, Constant, Function, LocalId, Program, Statement, Terminator, Type};
//!
//! let mut program = Program::new();
//!
//! let mut answer = Function::new("answer", [], Type::I32)?;
//! answer.add_block(BasicBlock::with_terminator(
//!     vec![Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(42).into())],
//!     Terminator::return_(),
//! ))?;
//! let answer = program.add_function(answer)?;
//!
//! let mut main = Function::new("main", [], Type::I32)?;
//! main.add_block(BasicBlock::with_terminator(
//!     Vec::new(),
//!     Terminator::call(answer, Vec::new(), LocalId::RETURN_PLACE.into(), BlockId::new(1)),
//! ))?;
//! main.add_block(BasicBlock::with_terminator(Vec::new(), Terminator::return_()))?;
//! program.add_function(main)?;
//!
//! assert_eq!(program.validate(), Ok(()));
//! assert_eq!(
//!     program.dump(),
//!     "\
//! function fn0 answer() ~> I32 {
//!     local %0: I32 // return place
//!     bb0:
//!         %0 = const 42: I32
//!         return
//! }
//!
//! function fn1 main() ~> I32 {
//!     local %0: I32 // return place
//!     bb0:
//!         %0 = call const fn0() on_return bb1
//!     bb1:
//!         return
//! }
//! "
//! );
//! # Ok::<(), backseat_ir::CapacityError>(())
//! ```
//!
//! Parameters are listed in the function header (`function fn2 f(%1: I32)
//! ~> I32`) and, like all other locals, after the return place, each with a
//! comment that marks it as a parameter and names it if its
//! [`LocalDecl`] has a source name (`local %1: I32 // parameter c`; decision
//! 0017-first-output-slice, §10). An extern function is a single line, with
//! its parameters numbered like parameter locals: `extern function fn0
//! putchar(%1: I32) ~> I32;`. Source spans are not shown. [`Function::dump`] prints a function outside a program, such as a
//! compile-time evaluation unit, in the same format with its name in place
//! of ID and name (`function comptime@6:12() ~> I32 {`), and
//! [`Function::dump_with_type_names`] does the same with the names of the
//! types of its type constants.
//! [`Program::dump_with_header_notes`] ends the header line of chosen
//! functions with a comment, which the driver uses to mark injected
//! functions (`function fn1 answer() ~> I32 { // injected by comptime@5:1
//! at 6:5`).

mod dump;
mod id;
mod instruction;
mod intrinsic;
mod program;
mod ty;
mod validate;

pub use id::{BlockId, FuncId, LocalId};
pub use instruction::{
    BasicBlock, Operand, Place, Statement, StatementKind, Terminator, TerminatorKind,
};
pub use intrinsic::Intrinsic;
pub use program::{CapacityError, Entry, ExternFunction, Function, LocalDecl, Program, Signature};
pub use ty::{
    CheckPoint, ClassLiteral, ClassStep, Constant, SpliceLiteral, TokenSequenceHandle, Type,
    TypeHandle,
};
pub use validate::{Location, Position, ValidationError};
