//! Deterministic textual dump of BIR programs.
//!
//! The format is for debugging and snapshot tests; it is not parsed back.
//! Its output depends only on the program, never on addresses, hash order or
//! source spans. See the [crate documentation](crate) for an example.

use std::fmt;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{BasicBlock, Operand, StatementKind, TerminatorKind};
use crate::program::{Entry, ExternFunction, Function, Program};
use crate::ty::{Constant, Type, TypeHandle};

/// The names of the types that type constants refer to: the name of a
/// handle, or `None` to show the handle itself (`type0`).
type TypeNames<'a> = &'a dyn Fn(TypeHandle) -> Option<String>;

/// The names of the functions that memoized factories refer to: the name of
/// a function, or `None` to show its ID (`Memoize(fn0)`).
type FunctionNames<'a> = &'a dyn Fn(FuncId) -> Option<String>;

/// The names a dump shows instead of handles and IDs.
#[derive(Clone, Copy)]
struct Names<'a> {
    /// The names of the types of type constants.
    types: TypeNames<'a>,
    /// The names of the factories of memoized factories.
    functions: FunctionNames<'a>,
}

impl Names<'_> {
    /// The type `ty` as the dump shows it: a memoized factory with the name
    /// of its function, `Memoize(Box)`.
    fn ty(self, ty: Type) -> String {
        match ty {
            Type::Memoized(function) => (self.functions)(function)
                .map_or_else(|| ty.to_string(), |name| format!("Memoize({name})")),
            Type::I32
            | Type::Unit
            | Type::TokenSequence
            | Type::Type
            | Type::Function(_)
            | Type::PerCall
            | Type::Spliceable => ty.to_string(),
        }
    }
}

impl Program {
    /// Returns the textual dump of the program.
    ///
    /// The dump also works for programs that do not pass the
    /// [validator](Program::validate): blocks without terminator are shown as
    /// `<missing terminator>`, references to nonexistent items are shown by
    /// their ID.
    #[must_use]
    pub fn dump(&self) -> String {
        self.to_string()
    }

    /// Returns the [dump](Program::dump) of the program in which the header
    /// line of each function for which `notes` returns a text ends with
    /// that text as a comment: `function fn1 answer() ~> I32 { // <note>`,
    /// or the line of an extern function: `extern function fn0 putchar(%1:
    /// I32) ~> I32; // <note>`. The driver uses it to show where an
    /// injected declaration came from.
    #[must_use]
    pub fn dump_with_header_notes(&self, notes: impl Fn(FuncId) -> Option<String>) -> String {
        AnnotatedProgram {
            program: self,
            notes: &notes,
        }
        .to_string()
    }
}

/// A program with the notes of its function headers, formatted as its
/// [annotated dump](Program::dump_with_header_notes).
struct AnnotatedProgram<'a> {
    /// The dumped program.
    program: &'a Program,
    /// The note that ends the header line of a function, if any.
    notes: &'a dyn Fn(FuncId) -> Option<String>,
}

impl fmt::Display for AnnotatedProgram<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_program(f, self.program, self.notes)
    }
}

impl Function {
    /// Returns the textual dump of the function on its own, outside a
    /// program, such as a compile-time evaluation unit (decision record
    /// 0010-interpreter-and-host-interface, §5).
    ///
    /// The format is that of a function in the [program dump](Program::dump),
    /// except that the header shows the function's name in place of ID and
    /// name, because a function outside a program has no ID:
    /// `function comptime@6:12() ~> I32 {`. Like the program dump, it also
    /// works for a function that does not pass the validator.
    ///
    /// A function outside a program has no names for its type constants, so
    /// they show their handles (`const type0: Type`);
    /// [`dump_with_type_names`](Self::dump_with_type_names) names them.
    #[must_use]
    pub fn dump(&self) -> String {
        self.dump_with_type_names(|_| None)
    }

    /// Returns the [dump](Function::dump) of the function on its own in
    /// which each type constant whose handle `names` names is shown by that
    /// name, `const I32: Type` (decision 0020-classes-and-type-values,
    /// §13); one that `names` does not name shows its handle.
    #[must_use]
    pub fn dump_with_type_names(&self, names: impl Fn(TypeHandle) -> Option<String>) -> String {
        self.dump_with_names(names, |_| None)
    }

    /// Returns the [dump](Function::dump) of the function on its own with
    /// the type constants named by `types`, like
    /// [`dump_with_type_names`](Self::dump_with_type_names), and the
    /// factories of memoized factories named by `functions`:
    /// `const Memoize(Box)` instead of `const Memoize(fn0)` (decision
    /// 0022-factories-and-identity, §10).
    #[must_use]
    pub fn dump_with_names(
        &self,
        types: impl Fn(TypeHandle) -> Option<String>,
        functions: impl Fn(FuncId) -> Option<String>,
    ) -> String {
        DumpedFunction {
            function: self,
            names: Names {
                types: &types,
                functions: &functions,
            },
        }
        .to_string()
    }
}

impl Function {
    /// Returns the dump of the function as the [program dump](Program::dump)
    /// shows it with the ID `id`, `function fn1 derive::add_tag(…`, with
    /// its type constants and memoized factories named as by
    /// [`dump_with_names`](Self::dump_with_names). The driver uses it for
    /// the functions that compile-time evaluation called, which the
    /// runtime program does not hold.
    #[must_use]
    pub fn dump_with_id(
        &self,
        id: FuncId,
        types: impl Fn(TypeHandle) -> Option<String>,
        functions: impl Fn(FuncId) -> Option<String>,
    ) -> String {
        IdentifiedFunction {
            id,
            function: self,
            names: Names {
                types: &types,
                functions: &functions,
            },
        }
        .to_string()
    }
}

/// Formats a function with its ID as [`Function::dump_with_id`] does.
struct IdentifiedFunction<'a> {
    /// The ID of the function.
    id: FuncId,
    /// The dumped function.
    function: &'a Function,
    /// The names of the types of its type constants and of the factories
    /// of its memoized factories.
    names: Names<'a>,
}

impl fmt::Display for IdentifiedFunction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_function(f, Some(self.id), self.function, None, self.names)
    }
}

/// Formats a function outside a program as its [dump](Function::dump).
struct DumpedFunction<'a> {
    /// The dumped function.
    function: &'a Function,
    /// The names of the types of its type constants and of the factories
    /// of its memoized factories.
    names: Names<'a>,
}

impl fmt::Display for DumpedFunction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_function(f, None, self.function, None, self.names)
    }
}

/// An operand formatted with the names of the types of its type constants
/// and of the factories of its memoized factories: `const I32: Type` instead
/// of `const type0: Type`, `const Memoize(Box)` instead of
/// `const Memoize(fn0)`.
struct NamedOperand<'a> {
    /// The operand.
    operand: Operand,
    /// The names of the types and functions.
    names: Names<'a>,
}

impl fmt::Display for NamedOperand<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.operand {
            Operand::Constant(Constant::Type(handle)) => {
                if let Some(name) = (self.names.types)(handle) {
                    return write!(f, "const {name}: {}", Type::Type);
                }
            }
            Operand::Constant(Constant::Memoized(function)) => {
                return write!(f, "const {}", self.names.ty(Type::Memoized(function)));
            }
            Operand::Constant(
                Constant::I32(_)
                | Constant::Unit
                | Constant::TokenSequence(_)
                | Constant::Function(_),
            )
            | Operand::Copy(_) => {}
        }
        self.operand.fmt(f)
    }
}

/// Formats the program as its [dump](Program::dump): its functions in ID
/// order, separated by empty lines; an extern function is a single line,
/// `extern function fn0 putchar(%1: I32) ~> I32;`.
impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_program(f, self, &|_| None)
    }
}

/// Writes the program `program`: its functions in ID order, separated by
/// empty lines, with the note of `notes` at the end of each function's
/// header line or of the line of an extern function.
fn write_program(
    f: &mut fmt::Formatter<'_>,
    program: &Program,
    notes: &dyn Fn(FuncId) -> Option<String>,
) -> fmt::Result {
    let types = |handle| program.type_name(handle).map(str::to_owned);
    let functions = |id| {
        program
            .function(id)
            .map(|function| function.name().to_owned())
    };
    let names = Names {
        types: &types,
        functions: &functions,
    };
    // The IDs may have gaps, so the first entry need not be `fn0`.
    for (index, (id, entry)) in program.entries().enumerate() {
        if index > 0 {
            writeln!(f)?;
        }
        let note = notes(id);
        match entry {
            Entry::Function(function) => {
                write_function(f, Some(id), function, note.as_deref(), names)?;
            }
            Entry::Extern(function) => write_extern_function(f, id, function, note.as_deref())?,
        }
    }
    Ok(())
}

/// Writes the extern function `function` with ID `id` as one line, its
/// signature with the parameters numbered like the parameter locals of a
/// function: `extern function fn0 putchar(%1: I32) ~> I32;`, followed by
/// the comment `note` if there is one.
fn write_extern_function(
    f: &mut fmt::Formatter<'_>,
    id: FuncId,
    function: &ExternFunction,
    note: Option<&str>,
) -> fmt::Result {
    write!(f, "extern function {id} {}(", function.name())?;
    let signature = function.signature();
    for (index, (local, ty)) in (1..).map(LocalId::new).zip(signature.params()).enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{local}: {ty}")?;
    }
    write!(f, ") ~> {};", signature.return_type())?;
    if let Some(note) = note {
        write!(f, " // {note}")?;
    }
    writeln!(f)
}

/// Writes the function `function` with ID `id`, or with its name alone if it
/// has no ID: its signature, followed by the comment `note` if there is
/// one, its locals, and its blocks. Each parameter local is marked with a
/// comment and, if it has one, its source name: `local %1: I32 // parameter
/// c`. Type constants and memoized factories are shown with the names of
/// `names`.
fn write_function(
    f: &mut fmt::Formatter<'_>,
    id: Option<FuncId>,
    function: &Function,
    note: Option<&str>,
    names: Names<'_>,
) -> fmt::Result {
    // The locals are the return place, the parameters and all other locals.
    let param_count = function.params().count();
    match id {
        Some(id) => write!(f, "function {id} {}(", function.name())?,
        None => write!(f, "function {}(", function.name())?,
    }
    let params = function.locals().skip(1).take(param_count);
    for (index, (local, decl)) in params.enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{local}: {}", names.ty(decl.ty()))?;
    }
    write!(f, ") ~> {} {{", names.ty(function.return_type()))?;
    if let Some(note) = note {
        write!(f, " // {note}")?;
    }
    writeln!(f)?;
    writeln!(
        f,
        "    local {}: {} // return place",
        LocalId::RETURN_PLACE,
        names.ty(function.return_type())
    )?;
    for (index, (local, decl)) in function.locals().skip(1).enumerate() {
        write!(f, "    local {local}: {}", names.ty(decl.ty()))?;
        if index < param_count {
            f.write_str(" // parameter")?;
            if let Some(name) = decl.name() {
                write!(f, " {name}")?;
            }
        }
        writeln!(f)?;
    }
    for (block_id, block) in function.blocks() {
        write_block(f, block_id, block, names)?;
    }
    writeln!(f, "}}")
}

/// Writes the block `block` with ID `id`: its label, statements and
/// terminator, with the type constants and memoized factories named by
/// `names`.
fn write_block(
    f: &mut fmt::Formatter<'_>,
    id: BlockId,
    block: &BasicBlock,
    names: Names<'_>,
) -> fmt::Result {
    writeln!(f, "    {id}:")?;
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Assign { place, value } => {
                let value = NamedOperand {
                    operand: *value,
                    names,
                };
                writeln!(f, "        {place} = {value}")?;
            }
            StatementKind::Check {
                check,
                place,
                value,
                expected,
            } => {
                let value = NamedOperand {
                    operand: *value,
                    names,
                };
                let expected = names.ty(*expected);
                writeln!(f, "        {place} = check {check} {value} as {expected}")?;
            }
        }
    }
    match block.terminator.as_ref().map(|terminator| &terminator.kind) {
        None => writeln!(f, "        <missing terminator>"),
        Some(TerminatorKind::Return) => writeln!(f, "        return"),
        Some(TerminatorKind::Call {
            callee,
            args,
            destination,
            target,
        }) => {
            let callee = NamedOperand {
                operand: *callee,
                names,
            };
            write!(f, "        {destination} = call {callee}(")?;
            write_args(f, args, names)?;
            writeln!(f, ") on_return {target}")
        }
        Some(TerminatorKind::Intrinsic {
            intrinsic,
            args,
            destination,
            target,
        }) => {
            write!(f, "        {destination} = intrinsic {intrinsic}(")?;
            write_args(f, args, names)?;
            writeln!(f, ") on_return {target}")
        }
        Some(TerminatorKind::Splice {
            literal,
            args,
            destination,
            target,
        }) => {
            write!(f, "        {destination} = splice {literal}(")?;
            write_args(f, args, names)?;
            writeln!(f, ") on_return {target}")
        }
        Some(TerminatorKind::Class {
            literal,
            step,
            args,
            destination,
            target,
        }) => {
            write!(f, "        {destination} = class {step} {literal}(")?;
            write_args(f, args, names)?;
            writeln!(f, ") on_return {target}")
        }
        Some(TerminatorKind::PathCall {
            left,
            name,
            args,
            destination,
            target,
            ..
        }) => {
            let left = NamedOperand {
                operand: *left,
                names,
            };
            write!(f, "        {destination} = path_call {left}::{name}(")?;
            write_args(f, args, names)?;
            writeln!(f, ") on_return {target}")
        }
    }
}

/// Writes the arguments `args` of a call, separated by commas, with the
/// type constants and memoized factories named by `names`.
fn write_args(f: &mut fmt::Formatter<'_>, args: &[Operand], names: Names<'_>) -> fmt::Result {
    for (index, &operand) in args.iter().enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{}", NamedOperand { operand, names })?;
    }
    Ok(())
}
