//! Deterministic textual dump of an AST.
//!
//! The format is for debugging and snapshot tests (`backseat dump ast`);
//! it is not parsed back. Its output depends only on the AST, never
//! on addresses or hash order. See the [crate documentation](crate#dump-format)
//! for the format and an example.

use std::fmt;

use backseat_base::{FileId, LineIndex, Span};

use crate::ast::Ast;
use crate::id::{
    BindingId, BlockId, ComptimeBlockId, DeclId, ExprId, FunctionId, ParamListId, StmtId,
    TypeExprId,
};
use crate::node::{ArgumentList, Expr, Ident, Stmt, Token, TypeExpr};
use crate::provenance::Provenance;

impl Ast {
    /// Returns the textual dump of the AST: the file root and, below it, the
    /// tree of every declaration in the order of the file root.
    ///
    /// `lines` is the line index of the source text, from which the name
    /// `comptime@L:C` of a compile-time block is derived
    /// ([`Ast::comptime_block_name`]).
    ///
    /// The line of a function that a compile-time block injected ends with
    /// its origin, `injected by comptime@1:1 at 1:12`
    /// ([`Ast::injection_origin`]).
    #[must_use]
    pub fn dump(&self, lines: &LineIndex) -> String {
        self.dump_with_block_notes(lines, |_| None)
    }

    /// Returns the [dump](Ast::dump) of the AST in which the line of each
    /// compile-time block for which `notes` returns a text ends with that
    /// text, after its span: `comptime block: comptime0 comptime@5:1 @
    /// 80..104 committed`. The driver uses it to show the outcome of each
    /// block in the dump of the constructed program.
    #[must_use]
    pub fn dump_with_block_notes(
        &self,
        lines: &LineIndex,
        notes: impl Fn(ComptimeBlockId) -> Option<String>,
    ) -> String {
        Dump {
            ast: self,
            lines,
            notes: &notes,
        }
        .to_string()
    }
}

/// The [dump](Ast::dump) of an AST, with the line index for the names of
/// compile-time blocks and the notes of the blocks.
struct Dump<'ast> {
    /// The dumped AST.
    ast: &'ast Ast,
    /// The line index of the source text.
    lines: &'ast LineIndex,
    /// The text that ends the line of a compile-time block, if any.
    notes: &'ast dyn Fn(ComptimeBlockId) -> Option<String>,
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
    /// A compile-time block.
    ComptimeBlock(ComptimeBlockId),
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
    /// A token of a token-sequence literal.
    Token(&'ast Token),
}

/// Formats the AST as its [dump](Ast::dump).
///
/// The tree is traversed with an explicit stack instead of recursion, so
/// deeply nested expressions cannot overflow the call stack.
impl fmt::Display for Dump<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ast = self.ast;
        f.write_str("file")?;
        if let Some(span) = ast.root_provenance().span() {
            write_span(f, span, None)?;
        }
        writeln!(f)?;
        let root_file = ast.root_provenance().span().map(Span::file);

        let mut stack: Vec<Pending<'_>> = ast
            .decls()
            .map(|decl| match decl {
                DeclId::Function(id) => Pending {
                    depth: 1,
                    label: "function",
                    node: Node::Function(id),
                },
                DeclId::ComptimeBlock(id) => Pending {
                    depth: 1,
                    label: "comptime block",
                    node: Node::ComptimeBlock(id),
                },
            })
            .collect();
        stack.reverse();

        while let Some(Pending { depth, label, node }) = stack.pop() {
            for _ in 0..depth {
                f.write_str("  ")?;
            }
            write!(f, "{label}: ")?;
            let mut children = Vec::new();
            let span = self.write_node(f, node, &mut children)?;
            if let Some(span) = span {
                write_span(f, span, root_file)?;
            }
            let note = match node {
                Node::Function(id) => ast
                    .injection_origin(id, self.lines)
                    .map(|origin| format!("injected by {origin}")),
                Node::ComptimeBlock(id) => (self.notes)(id),
                Node::Name(_)
                | Node::ParamList(_)
                | Node::TypeExpr(_)
                | Node::Block(_)
                | Node::Expr(_)
                | Node::Arguments(_)
                | Node::Stmt(_)
                | Node::Binding(_)
                | Node::Token(_) => None,
            };
            if let Some(note) = note {
                write!(f, " {note}")?;
            }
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

impl<'ast> Dump<'ast> {
    /// Writes the ID and the details of `node`, appends its children with
    /// their roles to `children` in order and returns its source span.
    fn write_node(
        &self,
        f: &mut fmt::Formatter<'_>,
        node: Node<'ast>,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<Span>, fmt::Error> {
        let ast = self.ast;
        let mut child = |label, node| children.push((label, node));
        let provenance = match node {
            Node::Function(id) => {
                write!(f, "{id}")?;
                if let Some(function) = ast.function(id) {
                    child("name", Node::Name(function.name()));
                    child("params", Node::ParamList(function.params()));
                    child("return type", Node::TypeExpr(function.return_type()));
                    child("body", Node::Block(function.body()));
                }
                ast.provenance(id)
            }
            Node::ComptimeBlock(id) => {
                write!(f, "{id} {}", ast.comptime_block_name(id, self.lines))?;
                if let Some(block) = ast.comptime_block(id) {
                    child("body", Node::Block(block.body()));
                }
                ast.provenance(id)
            }
            Node::Token(token) => {
                write!(f, "{:?} {:?}", token.kind(), token.text())?;
                return Ok(Some(token.span()));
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
                ast.provenance(id)
            }
            Node::TypeExpr(id) => {
                write!(f, "{id}")?;
                match ast.type_expr(id) {
                    Some(TypeExpr::Name(name)) => write!(f, " name {name:?}")?,
                    Some(TypeExpr::Error) => f.write_str(" error")?,
                    None => {}
                }
                ast.provenance(id)
            }
            Node::Block(id) => {
                write!(f, "{id}")?;
                if let Some(block) = ast.block(id) {
                    for statement in block.statements() {
                        child("statement", Node::Stmt(*statement));
                    }
                    if let Some(tail) = block.tail() {
                        child("tail", Node::Expr(tail));
                    }
                }
                ast.provenance(id)
            }
            Node::Expr(id) => {
                write!(f, "{id}")?;
                self.write_expr_details(f, id, children)?;
                ast.provenance(id)
            }
            Node::Stmt(id) => {
                write!(f, "{id}")?;
                self.write_stmt_details(f, id, children)?;
                ast.provenance(id)
            }
            Node::Binding(id) => {
                write!(f, "{id}")?;
                match ast.binding(id).map(crate::Binding::name) {
                    Some(Some(name)) => write!(f, " {:?}", name.text())?,
                    Some(None) => f.write_str(" <missing>")?,
                    None => {}
                }
                ast.provenance(id)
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
        Ok(provenance.and_then(Provenance::span))
    }

    /// Writes the details of the statement `id` and appends its children
    /// with their roles to `children` in order.
    fn write_stmt_details(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: StmtId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> fmt::Result {
        match self.ast.stmt(id) {
            Some(Stmt::ComptimeLet {
                binding,
                initializer,
            }) => {
                children.push(("binding", Node::Binding(*binding)));
                children.push(("initializer", Node::Expr(*initializer)));
                f.write_str(" comptime let")
            }
            Some(Stmt::Expr { expr }) => {
                children.push(("expression", Node::Expr(*expr)));
                f.write_str(" expression")
            }
            None => Ok(()),
        }
    }

    /// Writes the details of the expression `id` and appends its children
    /// with their roles to `children` in order.
    fn write_expr_details(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: ExprId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> fmt::Result {
        match self.ast.expr(id) {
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
            Some(Expr::Unit) => f.write_str(" unit"),
            Some(Expr::TokenSequence(tokens)) => {
                for token in tokens.tokens() {
                    children.push(("token", Node::Token(token)));
                }
                f.write_str(" tokens")
            }
            Some(Expr::Error) => f.write_str(" error"),
            None => Ok(()),
        }
    }
}

/// Writes ` @ <start>..<end>` for a span, with the file ID before the range
/// if the span is not in `root_file`.
fn write_span(f: &mut fmt::Formatter<'_>, span: Span, root_file: Option<FileId>) -> fmt::Result {
    let range = span.range();
    let (start, end) = (u32::from(range.start()), u32::from(range.end()));
    if Some(span.file()) == root_file {
        write!(f, " @ {start}..{end}")
    } else {
        write!(f, " @ {} {start}..{end}", span.file())
    }
}
