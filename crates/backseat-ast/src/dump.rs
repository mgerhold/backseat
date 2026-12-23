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
    BindingId, BlockId, ClassId, ComptimeBlockId, DeclId, ExprId, ExternFunctionId, FieldId,
    FunctionId, MemberId, NodeId, ParamId, ParamListId, StmtId, TypeExprId,
};
use crate::node::{ArgumentList, Expr, Ident, Splice, Stmt, Token, TypeExpr};
use crate::provenance::Provenance;

impl Ast {
    /// Returns the textual dump of the AST: the file root and, below it, the
    /// tree of every declaration in the order of the file root.
    ///
    /// `lines` is the line index of the source text, from which the name
    /// `comptime@L:C` of a compile-time block is derived
    /// ([`Ast::comptime_block_name`]).
    ///
    /// The line of a function, an extern declaration, a class or a field
    /// that a compile-time block injected ends with its origin, `injected
    /// by comptime@1:1 at 1:12` ([`Ast::injection_note`]), unless its parent
    /// was injected by the same call, such as a static function of an
    /// injected class.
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
    /// An extern declaration.
    ExternFunction(ExternFunctionId),
    /// A compile-time block.
    ComptimeBlock(ComptimeBlockId),
    /// A class, declared or anonymous.
    Class(ClassId),
    /// A field.
    Field(FieldId),
    /// A keyword with its span, written as the label alone, without an ID:
    /// the `unsafe` of an extern declaration.
    Keyword(Span),
    /// A splice of a token-sequence literal, written as the label alone,
    /// without an ID, with its expression as the child.
    Splice(&'ast Splice),
    /// The name of a declaration or a parameter, which may be missing.
    Name(Option<&'ast Ident>),
    /// A parameter list.
    ParamList(ParamListId),
    /// A parameter.
    Param(ParamId),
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
                DeclId::ExternFunction(id) => Pending {
                    depth: 1,
                    label: "extern function",
                    node: Node::ExternFunction(id),
                },
                DeclId::Class(id) => Pending {
                    depth: 1,
                    label: "class",
                    node: Node::Class(id),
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
            f.write_str(label)?;
            if !matches!(node, Node::Keyword(_) | Node::Splice(_)) {
                f.write_str(": ")?;
            }
            let mut children = Vec::new();
            let span = self.write_node(f, node, &mut children)?;
            if let Some(span) = span {
                write_span(f, span, root_file)?;
            }
            let note = match node {
                Node::Function(id) => self.injection_note(id.into()),
                Node::ExternFunction(id) => self.injection_note(id.into()),
                Node::Class(id) => self.injection_note(id.into()),
                Node::Field(id) => self.injection_note(id.into()),
                Node::ComptimeBlock(id) => (self.notes)(id),
                Node::Keyword(_)
                | Node::Splice(_)
                | Node::Name(_)
                | Node::ParamList(_)
                | Node::Param(_)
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
    /// The injection note of the injected `node` ([`Ast::injection_note`]),
    /// or `None` if it was not injected or its parent was injected by the
    /// same `inject` call, whose line shows the note already.
    fn injection_note(&self, node: NodeId) -> Option<String> {
        let ast = self.ast;
        let origin = ast.provenance(node)?.injection()?;
        let parent = ast
            .parent(node)
            .and_then(|parent| ast.provenance(parent))
            .and_then(Provenance::injection);
        if parent == Some(origin) {
            return None;
        }
        ast.injection_note(node, self.lines)
    }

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
            Node::ExternFunction(id) => self.write_signature_node(f, id.into(), children)?,
            Node::Class(id) => self.write_class_node(f, id.into(), children)?,
            Node::Field(id) => self.write_class_node(f, id.into(), children)?,
            Node::Keyword(span) => return Ok(Some(span)),
            Node::Splice(splice) => {
                children.push(("expression", Node::Expr(splice.expr())));
                Some(splice.provenance())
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
            Node::ParamList(id) => self.write_signature_node(f, id.into(), children)?,
            Node::Param(id) => self.write_signature_node(f, id.into(), children)?,
            Node::TypeExpr(id) => {
                write!(f, "{id}")?;
                match ast.type_expr(id) {
                    Some(TypeExpr::Name(name)) => write!(f, " name {name:?}")?,
                    Some(TypeExpr::Expr(expr)) => {
                        f.write_str(" expression")?;
                        children.push(("expression", Node::Expr(*expr)));
                    }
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

    /// Writes the ID and the details of `node`, a class or a field, appends
    /// its children with their roles to `children` in order and returns its
    /// provenance.
    ///
    /// The details of a class are its quoted name, `<missing>` or
    /// `anonymous`, and its children are its members in member order; the
    /// details of a field are its quoted name or `<missing>`, and its child
    /// is its type.
    fn write_class_node(
        &self,
        f: &mut fmt::Formatter<'_>,
        node: NodeId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{node}")?;
        let name = match node {
            NodeId::Class(id) => match ast.class(id) {
                Some(class) if class.is_anonymous() => {
                    children.extend(class.members().iter().map(|&member| member_child(member)));
                    return f.write_str(" anonymous").map(|()| ast.provenance(node));
                }
                Some(class) => {
                    children.extend(class.members().iter().map(|&member| member_child(member)));
                    Some(class.name())
                }
                None => None,
            },
            NodeId::Field(id) => ast.field(id).map(|field| {
                children.push(("type", Node::TypeExpr(field.ty())));
                field.name()
            }),
            NodeId::Root
            | NodeId::Function(_)
            | NodeId::ExternFunction(_)
            | NodeId::ComptimeBlock(_)
            | NodeId::ParamList(_)
            | NodeId::Param(_)
            | NodeId::TypeExpr(_)
            | NodeId::Block(_)
            | NodeId::Expr(_)
            | NodeId::Stmt(_)
            | NodeId::Binding(_) => None,
        };
        match name {
            Some(Some(name)) => write!(f, " {:?}", name.text())?,
            Some(None) => f.write_str(" <missing>")?,
            None => {}
        }
        Ok(ast.provenance(node))
    }

    /// Writes the ID of `node`, an extern declaration, a parameter list or
    /// a parameter, appends its children with their roles to `children` in
    /// order and returns its provenance.
    ///
    /// The children of an extern declaration are its `unsafe`, if present,
    /// its name, its parameter list and its return type; those of a
    /// parameter list its parameters; those of a parameter its name and its
    /// type.
    fn write_signature_node(
        &self,
        f: &mut fmt::Formatter<'_>,
        node: NodeId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{node}")?;
        match node {
            NodeId::ExternFunction(id) => {
                if let Some(function) = ast.extern_function(id) {
                    if let Some(span) = function.unsafe_span() {
                        children.push(("unsafe", Node::Keyword(span)));
                    }
                    children.push(("name", Node::Name(function.name())));
                    children.push(("params", Node::ParamList(function.params())));
                    children.push(("return type", Node::TypeExpr(function.return_type())));
                }
            }
            NodeId::ParamList(id) => {
                if let Some(params) = ast.param_list(id) {
                    for &param in params.params() {
                        children.push(("param", Node::Param(param)));
                    }
                }
            }
            NodeId::Param(id) => {
                if let Some(param) = ast.param(id) {
                    children.push(("name", Node::Name(param.name())));
                    children.push(("type", Node::TypeExpr(param.ty())));
                }
            }
            NodeId::Root
            | NodeId::Function(_)
            | NodeId::ComptimeBlock(_)
            | NodeId::Class(_)
            | NodeId::Field(_)
            | NodeId::TypeExpr(_)
            | NodeId::Block(_)
            | NodeId::Expr(_)
            | NodeId::Stmt(_)
            | NodeId::Binding(_) => {}
        }
        Ok(ast.provenance(node))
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
            Some(Expr::Unsafe { body }) => {
                children.push(("body", Node::Block(*body)));
                f.write_str(" unsafe")
            }
            Some(Expr::Unit) => f.write_str(" unit"),
            Some(Expr::TokenSequence(tokens)) => {
                for token in tokens.tokens() {
                    children.push(("token", Node::Token(token)));
                }
                for splice in tokens.splices() {
                    children.push(("splice", Node::Splice(splice)));
                }
                f.write_str(" tokens")
            }
            Some(Expr::Path { left, name }) => {
                children.push(("left", Node::TypeExpr(*left)));
                children.push(("name", Node::Name(name.as_ref())));
                f.write_str(" path")
            }
            Some(Expr::Class(class)) => {
                children.push(("class", Node::Class(*class)));
                f.write_str(" class")
            }
            Some(Expr::Error) => f.write_str(" error"),
            None => Ok(()),
        }
    }
}

/// The role and the node of a class member in the dump.
const fn member_child<'ast>(member: MemberId) -> (&'static str, Node<'ast>) {
    match member {
        MemberId::Field(id) => ("field", Node::Field(id)),
        MemberId::Function(id) => ("function", Node::Function(id)),
        MemberId::ComptimeBlock(id) => ("comptime block", Node::ComptimeBlock(id)),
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
