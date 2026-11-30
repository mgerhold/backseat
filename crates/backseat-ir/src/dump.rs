//! Deterministic textual dump of BIR programs.
//!
//! The format is for debugging and snapshot tests; it is not parsed back.
//! Its output depends only on the program, never on addresses, hash order or
//! source spans. See the [crate documentation](crate) for an example.

use std::fmt;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{BasicBlock, StatementKind, TerminatorKind};
use crate::program::{Function, Program};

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
}

/// Formats the program as its [dump](Program::dump): its functions in ID
/// order, separated by empty lines.
impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (id, function) in self.functions() {
            if id != FuncId::new(0) {
                writeln!(f)?;
            }
            write_function(f, id, function)?;
        }
        Ok(())
    }
}

/// Writes the function `function` with ID `id`: its signature, its locals
/// other than parameters, and its blocks.
fn write_function(f: &mut fmt::Formatter<'_>, id: FuncId, function: &Function) -> fmt::Result {
    // The locals are the return place, the parameters and all other locals.
    let param_count = function.params().count();
    write!(f, "function {id} {}(", function.name())?;
    let params = function.locals().skip(1).take(param_count);
    for (index, (local, decl)) in params.enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{local}: {}", decl.ty())?;
    }
    writeln!(f, ") ~> {} {{", function.return_type())?;
    writeln!(
        f,
        "    local {}: {} // return place",
        LocalId::RETURN_PLACE,
        function.return_type()
    )?;
    for (local, decl) in function.locals().skip(1 + param_count) {
        writeln!(f, "    local {local}: {}", decl.ty())?;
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
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{arg}")?;
            }
            writeln!(f, ") on_return {target}")
        }
    }
}
