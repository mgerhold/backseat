//! Deterministic textual dump of BIR programs.
//!
//! The format is for debugging and snapshot tests; it is not parsed back.
//! Its output depends only on the program, never on addresses, hash order or
//! source spans. See the [crate documentation](crate) for an example.

use std::fmt;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{BasicBlock, Operand, StatementKind, TerminatorKind};
use crate::program::{Entry, ExternFunction, Function, Program};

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
    #[must_use]
    pub fn dump(&self) -> String {
        DumpedFunction(self).to_string()
    }
}

/// Formats a function outside a program as its [dump](Function::dump).
struct DumpedFunction<'a>(&'a Function);

impl fmt::Display for DumpedFunction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_function(f, None, self.0, None)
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
    for (id, entry) in program.entries() {
        if id != FuncId::new(0) {
            writeln!(f)?;
        }
        let note = notes(id);
        match entry {
            Entry::Function(function) => write_function(f, Some(id), function, note.as_deref())?,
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
/// c`.
fn write_function(
    f: &mut fmt::Formatter<'_>,
    id: Option<FuncId>,
    function: &Function,
    note: Option<&str>,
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
        write!(f, "{local}: {}", decl.ty())?;
    }
    write!(f, ") ~> {} {{", function.return_type())?;
    if let Some(note) = note {
        write!(f, " // {note}")?;
    }
    writeln!(f)?;
    writeln!(
        f,
        "    local {}: {} // return place",
        LocalId::RETURN_PLACE,
        function.return_type()
    )?;
    for (index, (local, decl)) in function.locals().skip(1).enumerate() {
        write!(f, "    local {local}: {}", decl.ty())?;
        if index < param_count {
            f.write_str(" // parameter")?;
            if let Some(name) = decl.name() {
                write!(f, " {name}")?;
            }
        }
        writeln!(f)?;
    }
    for (block_id, block) in function.blocks() {
        write_block(f, block_id, block)?;
    }
    writeln!(f, "}}")
}

/// Writes the block `block` with ID `id`: its label, statements and
/// terminator.
fn write_block(f: &mut fmt::Formatter<'_>, id: BlockId, block: &BasicBlock) -> fmt::Result {
    writeln!(f, "    {id}:")?;
    for statement in &block.statements {
        match &statement.kind {
            StatementKind::Assign { place, value } => writeln!(f, "        {place} = {value}")?,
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
            write!(f, "        {destination} = call {callee}(")?;
            write_args(f, args)?;
            writeln!(f, ") on_return {target}")
        }
        Some(TerminatorKind::Intrinsic {
            intrinsic,
            args,
            destination,
            target,
        }) => {
            write!(f, "        {destination} = intrinsic {intrinsic}(")?;
            write_args(f, args)?;
            writeln!(f, ") on_return {target}")
        }
    }
}

/// Writes the arguments `args` of a call, separated by commas.
fn write_args(f: &mut fmt::Formatter<'_>, args: &[Operand]) -> fmt::Result {
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{arg}")?;
    }
    Ok(())
}
