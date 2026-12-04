//! Deterministic textual dump of an AST.
//!
//! The format is for debugging and snapshot tests (`backseat dump ast`);
//! it is not parsed back. Its output depends only on the AST, never
//! on addresses or hash order. See the [crate documentation](crate#dump-format)
//! for the format and an example.

use std::fmt;

use backseat_base::FileId;

use crate::ast::Ast;
use crate::id::{BindingId, BlockId, ExprId, FunctionId, ParamListId, StmtId, TypeExprId};
use crate::node::{ArgumentList, Expr, Ident, Stmt, TypeExpr};
use crate::provenance::Provenance;

impl Ast {
    /// Returns the textual dump of the AST: the file root and, below it, the
    /// tree of every function declaration in source order.
    #[must_use]
    pub fn dump(&self) -> String {
        self.to_string()
    }
}

/// A node that remains to be written, with its depth and the role it has in
/// its parent.
struct Pending<'ast> {
    /// Nesting depth; the declarations of the file root have depth 1.
    depth: usize,
    /// The role of the node in its parent, e.g. `callee`.
    label: &'static str,
    /// The node.
    node: Node<'ast>,
}

/// The nodes that the dump writes as a line of their own.
#[derive(Clone, Copy)]
enum Node<'ast> {
    /// A function declaration.
    Function(FunctionId),
    /// The name of a function declaration, which may be missing.
    Name(Option<&'ast Ident>),
    /// A parameter list.
    ParamList(ParamListId),
    /// A type expression.
    TypeExpr(TypeExprId),
    /// A block.
    Block(BlockId),
    /// An expression.
    Expr(ExprId),
    /// The argument list of a call.
    Arguments(&'ast ArgumentList),
    /// A statement.
    Stmt(StmtId),
    /// A binding.
    Binding(BindingId),
}

/// Formats the AST as its [dump](Ast::dump).
///
/// The tree is traversed with an explicit stack instead of recursion, so
/// deeply nested expressions cannot overflow the call stack.
impl fmt::Display for Ast {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("file")?;
        write_provenance(f, Some(self.root_provenance()), None)?;
        writeln!(f)?;
        let root_file = self.root_provenance().span().map(backseat_base::Span::file);

        let mut stack: Vec<Pending<'_>> = self
            .functions()
            .map(|(id, _)| Pending {
                depth: 1,
                label: "function",
                node: Node::Function(id),
            })
            .collect();
        stack.reverse();

        while let Some(Pending { depth, label, node }) = stack.pop() {
            for _ in 0..depth {
                f.write_str("  ")?;
            }
            write!(f, "{label}: ")?;
            let mut children = Vec::new();
            let provenance = self.write_node(f, node, &mut children)?;
            write_provenance(f, provenance, root_file)?;
            writeln!(f)?;
            // The children are in order; push them so that they pop in order.
            stack.extend(children.into_iter().rev().map(|(label, node)| Pending {
                depth: depth + 1,
                label,
                node,
            }));
        }
        Ok(())
    }
}

impl Ast {
    /// Writes the ID and the details of `node`, appends its children with
    /// their roles to `children` in order and returns its provenance.
    fn write_node<'ast>(
        &'ast self,
        f: &mut fmt::Formatter<'_>,
        node: Node<'ast>,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let mut child = |label, node| children.push((label, node));
        let provenance = match node {
            Node::Function(id) => {
                write!(f, "{id}")?;
                if let Some(function) = self.function(id) {
                    child("name", Node::Name(function.name()));
                    child("params", Node::ParamList(function.params()));
                    child("return type", Node::TypeExpr(function.return_type()));
                    child("body", Node::Block(function.body()));
                }
                self.provenance(id)
            }
            Node::Name(None) => {
                f.write_str("<missing>")?;
                None
            }
            Node::Name(Some(name)) => {
                write!(f, "{:?}", name.text())?;
                Some(name.provenance())
            }
            Node::ParamList(id) => {
                write!(f, "{id}")?;
                self.provenance(id)
            }
            Node::TypeExpr(id) => {
                write!(f, "{id}")?;
                match self.type_expr(id) {
                    Some(TypeExpr::Name(name)) => write!(f, " name {name:?}")?,
                    Some(TypeExpr::Error) => f.write_str(" error")?,
                    None => {}
                }
                self.provenance(id)
            }
            Node::Block(id) => {
                write!(f, "{id}")?;
                if let Some(block) = self.block(id) {
                    for statement in block.statements() {
                        child("statement", Node::Stmt(*statement));
                    }
                    if let Some(tail) = block.tail() {
                        child("tail", Node::Expr(tail));
                    }
                }
                self.provenance(id)
            }
            Node::Expr(id) => {
                write!(f, "{id}")?;
                self.write_expr_details(f, id, children)?;
                self.provenance(id)
            }
            Node::Stmt(id) => {
                write!(f, "{id}")?;
                match self.stmt(id) {
                    Some(Stmt::ComptimeLet {
                        binding,
                        initializer,
                    }) => {
                        f.write_str(" comptime let")?;
                        child("binding", Node::Binding(*binding));
                        child("initializer", Node::Expr(*initializer));
                    }
                    None => {}
                }
                self.provenance(id)
            }
            Node::Binding(id) => {
                write!(f, "{id}")?;
                match self.binding(id).map(crate::Binding::name) {
                    Some(Some(name)) => write!(f, " {:?}", name.text())?,
                    Some(None) => f.write_str(" <missing>")?,
                    None => {}
                }
                self.provenance(id)
            }
            Node::Arguments(args) => {
                f.write_str(if args.is_malformed() {
                    "malformed list"
                } else {
                    "list"
                })?;
                for arg in args {
                    child("argument", Node::Expr(*arg));
                }
                Some(args.provenance())
            }
        };
        Ok(provenance)
    }

    /// Writes the details of the expression `id` and appends its children
    /// with their roles to `children` in order.
    fn write_expr_details<'ast>(
        &'ast self,
        f: &mut fmt::Formatter<'_>,
        id: ExprId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> fmt::Result {
        match self.expr(id) {
            Some(Expr::IntLiteral(value)) => write!(f, " int {value}"),
            Some(Expr::Name(name)) => write!(f, " name {name:?}"),
            Some(Expr::Call { callee, args }) => {
                children.push(("callee", Node::Expr(*callee)));
                children.push(("arguments", Node::Arguments(args)));
                f.write_str(" call")
            }
            Some(Expr::Comptime { operand }) => {
                children.push(("operand", Node::Expr(*operand)));
                f.write_str(" comptime")
            }
            Some(Expr::Error) => f.write_str(" error"),
            None => Ok(()),
        }
    }
}

/// Writes ` @ <start>..<end>` for a source provenance, with the file ID
/// before the range if the span is not in `root_file`.
fn write_provenance(
    f: &mut fmt::Formatter<'_>,
    provenance: Option<&Provenance>,
    root_file: Option<FileId>,
) -> fmt::Result {
    match provenance {
        None => Ok(()),
        Some(Provenance::Source(span)) => {
            let range = span.range();
            let (start, end) = (u32::from(range.start()), u32::from(range.end()));
            if Some(span.file()) == root_file {
                write!(f, " @ {start}..{end}")
            } else {
                write!(f, " @ {} {start}..{end}", span.file())
            }
        }
    }
}
