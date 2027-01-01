//! Deterministic textual dump of an AST.
//!
//! The format is for debugging and snapshot tests (`backseat dump ast`);
//! it is not parsed back. Its output depends only on the AST, never
//! on addresses or hash order. See the [crate documentation](crate#dump-format)
//! for the format and an example.

use std::fmt;

use backseat_base::{FileId, LineIndex, Span};

use crate::ast::{Ast, comptime_name};
use crate::id::{
    AttributeId, BindingId, BlockId, ClassId, ComptimeBlockId, DeclId, ExprId, ExternFunctionId,
    FieldId, FunctionId, ImportId, InitId, MemberId, ModuleId, NodeId, OperatorId, ParamId,
    ParamListId, PrecedenceId, StmtId, TypeExprId,
};
use crate::node::{
    ArgumentList, Expr, Ident, Init, MarkedPath, PreludeDirective, Splice, Stmt, Token, TypeExpr,
};
use crate::provenance::Provenance;

/// A run that ends a declared class in the dump of the constructed program.
///
/// It holds the text of its line after the label. The driver gives the
/// class's attribute runs first, then its hook runs (decision
/// 0036-attributes, §16; decision 0026-initialization-hooks-and-edit-ownership,
/// §14).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ClassRun {
    /// An attribute run, the line `attribute: <text>`, e.g. `attribute:
    /// Point::attribute@1:3 add_fields committed`.
    Attribute(String),
    /// A hook run, the line `hook: <text>`, e.g. `hook: Point::hook@2:5
    /// add_tag committed`.
    Hook(String),
}

impl ClassRun {
    /// The label of the run's line: `attribute` or `hook`.
    const fn label(&self) -> &'static str {
        match self {
            Self::Attribute(_) => "attribute",
            Self::Hook(_) => "hook",
        }
    }

    /// The text of the run's line after its label.
    fn text(&self) -> &str {
        match self {
            Self::Attribute(text) | Self::Hook(text) => text,
        }
    }
}

/// How the [dump of a project](Ast::dump_project) shows a module: the path
/// of its file in the heading and the line index of its text.
#[derive(Clone, Copy, Debug)]
pub struct ModuleDisplay<'a> {
    /// The path of the module's file as the heading shows it, such as
    /// `src/shapes.bs`.
    pub file: &'a str,
    /// The line index of the module's text, from which the names
    /// `comptime@L:C` of its compile-time blocks and the positions of its
    /// `inject` calls are derived.
    pub lines: &'a LineIndex,
}

impl Ast {
    /// Returns the textual dump of the AST of a single file: the module
    /// root and, below it, its imports, its initializations and the tree of every declaration in
    /// the order of the root, without a heading (decision 0025, §17).
    ///
    /// `lines` is the line index of the source text, from which the name
    /// `comptime@L:C` of a compile-time block is derived
    /// ([`Ast::comptime_block_name`]). A store of several modules is dumped
    /// module by module in module-path order, each without a heading and
    /// with `lines` for all of them; [`Ast::dump_project`] dumps a project.
    ///
    /// The line of a function, an extern declaration, a class or a field
    /// that a compile-time block injected ends with its origin, `injected
    /// by comptime@1:1 at 1:12` ([`Ast::injection_note`]), unless its parent
    /// was injected by the same call, such as a static function of an
    /// injected class.
    #[must_use]
    pub fn dump(&self, lines: &LineIndex) -> String {
        self.dump_with_notes(lines, |_| None, |_| Vec::new())
    }

    /// Returns the [dump](Ast::dump) of the AST in which the line of each
    /// compile-time block and each initialization for which `notes` returns
    /// a text ends with that text, after its span: `comptime block:
    /// comptime0 comptime@5:1 @ 80..104 committed`, `init: init0 @ 0..40
    /// registers add_tag (2:5)`. The driver uses it to show the outcome of
    /// each block and the registrations of each initialization in the dump
    /// of the constructed program. The line of a second initialization ends
    /// with `(duplicate)` instead.
    ///
    /// `hooks` gives the attribute and hook runs of each declared class,
    /// which end the class, one line `attribute: …` or `hook: …` each after
    /// its members, in the order given ([`ClassRun`]; decision
    /// 0026-initialization-hooks-and-edit-ownership, §14; decision
    /// 0036-attributes, §16): the driver shows each run's unit, handler and
    /// outcome, `hook: Point::hook@2:5 add_tag committed`.
    #[must_use]
    pub fn dump_with_notes(
        &self,
        lines: &LineIndex,
        notes: impl Fn(NodeId) -> Option<String>,
        hooks: impl Fn(ClassId) -> Vec<ClassRun>,
    ) -> String {
        self.dump_modules_with_notes(|_| true, lines, notes, hooks)
    }

    /// Returns the [dump](Ast::dump_with_notes) of the modules of the AST
    /// for which `shown` returns `true`, in module-path order. The driver
    /// leaves out the module of the embedded `core` library, which the
    /// compiler mounts beside the program's modules.
    #[must_use]
    pub fn dump_modules_with_notes(
        &self,
        shown: impl Fn(ModuleId) -> bool,
        lines: &LineIndex,
        notes: impl Fn(NodeId) -> Option<String>,
        hooks: impl Fn(ClassId) -> Vec<ClassRun>,
    ) -> String {
        Dump {
            ast: self,
            sections: self
                .modules()
                .filter(|&module| shown(module))
                .map(|module| Section {
                    module,
                    heading: false,
                    display: None,
                })
                .collect(),
            single: Some(lines),
            notes: &notes,
            hooks: &hooks,
        }
        .to_string()
    }

    /// Returns the textual dump of the AST of a project: every module in
    /// module-path order (decision 0025, §17), each after the heading line
    /// `// module shapes (src/shapes.bs)` with its path and the path of its
    /// file, and a blank line between two modules. Below its heading, a
    /// module is dumped as [`Ast::dump`] dumps a single file; the IDs are
    /// numbered across the whole store, so the second module's section
    /// continues the numbering of the first.
    ///
    /// `modules` gives the path of each module's file and its line index
    /// ([`ModuleDisplay`]). The name of a compile-time block and the
    /// position of an `inject` call are derived with the line index of the
    /// module whose file holds them; a module without a display has the
    /// heading `// module shapes` and its positions are shown as `?:?`.
    /// `notes` ends the line of a compile-time block or an initialization,
    /// and `hooks` ends a class with its attribute and hook runs, as for
    /// [`Ast::dump_with_notes`]. The line of an injected node whose `inject`
    /// call lies in another module's file names that file:
    /// `injected by shapes::Point::hook@6:5 at src/derive.bs:2:5`
    /// ([`Ast::injection_note_in`]).
    #[must_use]
    pub fn dump_project<'a>(
        &self,
        modules: impl Fn(ModuleId) -> Option<ModuleDisplay<'a>>,
        notes: impl Fn(NodeId) -> Option<String>,
        hooks: impl Fn(ClassId) -> Vec<ClassRun>,
    ) -> String {
        self.dump_project_modules(|_| true, modules, notes, hooks)
    }

    /// Returns the [dump of the project](Ast::dump_project) with the
    /// modules for which `shown` returns `true` only, like
    /// [`Ast::dump_modules_with_notes`].
    #[must_use]
    pub fn dump_project_modules<'a>(
        &self,
        shown: impl Fn(ModuleId) -> bool,
        modules: impl Fn(ModuleId) -> Option<ModuleDisplay<'a>>,
        notes: impl Fn(NodeId) -> Option<String>,
        hooks: impl Fn(ClassId) -> Vec<ClassRun>,
    ) -> String {
        Dump {
            ast: self,
            sections: self
                .modules()
                .filter(|&module| shown(module))
                .map(|module| Section {
                    module,
                    heading: true,
                    display: modules(module),
                })
                .collect(),
            single: None,
            notes: &notes,
            hooks: &hooks,
        }
        .to_string()
    }
}

/// The [dump](Ast::dump) of an AST, with the line indexes for the names of
/// compile-time blocks and the notes of the blocks and initializations.
struct Dump<'a> {
    /// The dumped AST.
    ast: &'a Ast,
    /// The modules to dump, in module-path order.
    sections: Vec<Section<'a>>,
    /// The line index of every file, for the dump of a single file; `None`
    /// for a project, whose sections have their own.
    single: Option<&'a LineIndex>,
    /// The text that ends the line of a compile-time block or an
    /// initialization, if any.
    notes: &'a dyn Fn(NodeId) -> Option<String>,
    /// The attribute and hook runs that end a declared class, one line
    /// each.
    hooks: &'a dyn Fn(ClassId) -> Vec<ClassRun>,
}

/// A module in the dump.
struct Section<'a> {
    /// The module.
    module: ModuleId,
    /// Whether the module has a heading: in a project, not in a single
    /// file.
    heading: bool,
    /// The display of the module in a project, if the caller gave one.
    display: Option<ModuleDisplay<'a>>,
}

/// A node that remains to be written, with its depth and the role it has in
/// its parent.
struct Pending<'ast> {
    /// Nesting depth; the imports and declarations of a module root have
    /// depth 1.
    depth: usize,
    /// The role of the node in its parent, e.g. `callee`.
    label: &'static str,
    /// The node.
    node: Node<'ast>,
}

/// The nodes that the dump writes as a line of their own.
#[derive(Clone, Copy)]
enum Node<'ast> {
    /// An import.
    Import(ImportId),
    /// An initialization.
    Init(InitId),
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
    /// An attribute of a declaration or member (decision 0036, §16).
    Attribute(AttributeId),
    /// A keyword with its span, written as the label alone, without an ID:
    /// the `unsafe` of an extern declaration.
    Keyword(Span),
    /// A splice of a token-sequence literal, written as the label alone,
    /// without an ID, with its expression as the child.
    Splice(&'ast Splice),
    /// The name of a declaration or a parameter, which may be missing.
    Name(Option<&'ast Ident>),
    /// A marked path of a token-sequence literal (decision 0035, §2),
    /// written as `path` with its text, without an ID.
    Marked(&'ast MarkedPath),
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
    /// The attribute or hook run with the index in the
    /// [runs](Dump::hooks) of the class, written as the label and the text
    /// of the run.
    HookRun(ClassId, usize),
    /// A node of the grammar declarations (decisions 0032 and 0033).
    Grammar(Grammar<'ast>),
}

/// A node of the grammar declarations in the dump (decisions 0032 and
/// 0033).
#[derive(Clone, Copy)]
enum Grammar<'ast> {
    /// The prelude directive of a module (decision 0033, §8), written as
    /// its value, `true` or `false`.
    Prelude(&'ast PreludeDirective),
    /// An operator declaration (decision 0032, §5, §18).
    Operator(OperatorId),
    /// A precedence declaration (decision 0032, §6, §18).
    Precedence(PrecedenceId),
    /// A name or path of an operator or precedence declaration, written as
    /// `path` with its text, without an ID.
    Path(&'ast [Ident]),
    /// A word of a declaration, written as its text, without an ID or a
    /// span: the associativity of an operator.
    Word(&'ast Ident),
}

/// Formats the AST as its [dump](Ast::dump).
impl fmt::Display for Dump<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, section) in self.sections.iter().enumerate() {
            if section.heading {
                if index > 0 {
                    writeln!(f)?;
                }
                let path = self
                    .ast
                    .module_path(section.module)
                    .map(ToString::to_string)
                    .unwrap_or_default();
                write!(f, "// module {path}")?;
                if let Some(display) = section.display {
                    write!(f, " ({})", display.file)?;
                }
                writeln!(f)?;
            }
            self.write_module(f, section.module)?;
        }
        Ok(())
    }
}

impl<'ast> Dump<'ast> {
    /// Writes the root of `module` and its subtree.
    ///
    /// The tree is traversed with an explicit stack instead of recursion,
    /// so deeply nested expressions cannot overflow the call stack.
    fn write_module(&self, f: &mut fmt::Formatter<'_>, module: ModuleId) -> fmt::Result {
        let ast = self.ast;
        let root = ast.provenance(module).and_then(Provenance::span);
        f.write_str("file")?;
        if let Some(span) = root {
            write_span(f, span, None)?;
        }
        writeln!(f)?;
        let root_file = root.map(Span::file);

        let imports = ast.imports(module).map(|(id, _)| Pending {
            depth: 1,
            label: "import",
            node: Node::Import(id),
        });
        let inits = ast.inits(module).map(|(id, _)| Pending {
            depth: 1,
            label: "init",
            node: Node::Init(id),
        });
        let prelude = ast.prelude(module).map(|directive| Pending {
            depth: 1,
            label: "prelude",
            node: Node::Grammar(Grammar::Prelude(directive)),
        });
        // The operator and precedence declarations, interleaved with the
        // other declarations by their position in the file.
        let start = |provenance: Option<&Provenance>| {
            provenance
                .and_then(Provenance::span)
                .map(|span| span.range().start())
        };
        let mut grammar: Vec<(Option<backseat_base::TextSize>, Pending<'_>)> = ast
            .operators(module)
            .map(|(id, _)| {
                (
                    start(ast.operator_provenance(id)),
                    Pending {
                        depth: 1,
                        label: "operator",
                        node: Node::Grammar(Grammar::Operator(id)),
                    },
                )
            })
            .chain(ast.precedence_decls(module).map(|(id, _)| {
                (
                    start(ast.precedence_provenance(id)),
                    Pending {
                        depth: 1,
                        label: "precedence",
                        node: Node::Grammar(Grammar::Precedence(id)),
                    },
                )
            }))
            .collect();
        grammar.sort_by_key(|(start, _)| *start);
        let mut grammar = grammar.into_iter().peekable();
        let mut decls = Vec::new();
        for decl in ast.decls(module) {
            if let Some(at) = start(ast.provenance(decl)) {
                while let Some((_, pending)) = grammar.next_if(|(other, _)| *other < Some(at)) {
                    decls.push(pending);
                }
            }
            decls.push(decl_pending(decl));
        }
        decls.extend(grammar.map(|(_, pending)| pending));
        let mut stack: Vec<Pending<'_>> = prelude
            .into_iter()
            .chain(imports)
            .chain(inits)
            .chain(decls)
            .collect();
        stack.reverse();
        self.write_stack(f, stack, root_file)
    }

    /// Writes the nodes of `stack`, the last first, and their subtrees.
    fn write_stack(
        &self,
        f: &mut fmt::Formatter<'_>,
        mut stack: Vec<Pending<'ast>>,
        root_file: Option<FileId>,
    ) -> fmt::Result {
        let ast = self.ast;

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
                Node::ComptimeBlock(id) => (self.notes)(id.into()),
                Node::Init(id) => {
                    if ast.init(id).is_some_and(Init::is_duplicate) {
                        Some("(duplicate)".to_owned())
                    } else {
                        (self.notes)(id.into())
                    }
                }
                Node::Import(_)
                | Node::Attribute(_)
                | Node::Keyword(_)
                | Node::Splice(_)
                | Node::Name(_)
                | Node::Marked(_)
                | Node::ParamList(_)
                | Node::Param(_)
                | Node::TypeExpr(_)
                | Node::Block(_)
                | Node::Expr(_)
                | Node::Arguments(_)
                | Node::Stmt(_)
                | Node::Binding(_)
                | Node::Token(_)
                | Node::HookRun(..)
                | Node::Grammar(_) => None,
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

    /// The line index of the text of `file`: for a single file, the one
    /// line index; for a project, that of the module whose file it is, if
    /// the caller gave one.
    fn lines(&self, file: FileId) -> Option<&'ast LineIndex> {
        if let Some(lines) = self.single {
            return Some(lines);
        }
        self.sections.iter().find_map(|section| {
            let span = self.ast.provenance(section.module)?.span()?;
            if span.file() == file {
                section.display.map(|display| display.lines)
            } else {
                None
            }
        })
    }

    /// The path of `file` as the heading of its module shows it, such as
    /// `src/derive.bs`: for a project, that of the module whose file it is,
    /// if the caller gave one; `None` for a single file.
    fn file_name(&self, file: FileId) -> Option<&'ast str> {
        self.sections.iter().find_map(|section| {
            let span = self.ast.provenance(section.module)?.span()?;
            if span.file() == file {
                section.display.map(|display| display.file)
            } else {
                None
            }
        })
    }

    /// The name `comptime@L:C` of the compile-time block `id`, qualified in
    /// a project ([`Ast::comptime_block_name`]), with the line index of its
    /// file.
    fn block_name(&self, id: ComptimeBlockId) -> String {
        self.ast.qualified_name(
            id,
            comptime_name(
                self.ast
                    .provenance(id)
                    .and_then(Provenance::span)
                    .and_then(|span| self.lines(span.file())?.line_col(span.range().start()).ok()),
            ),
        )
    }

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
        ast.injection_note_in(node, |file| self.lines(file), |file| self.file_name(file))
    }

    /// Writes the ID and the details of the type position `id`, a bound name
    /// with its referent (decision 0035, §7), appends its expression to
    /// `children` and returns its provenance.
    fn write_type_expr(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: TypeExprId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{id}")?;
        match ast.type_expr(id) {
            Some(TypeExpr::Name(name)) => match ast.referent(id) {
                Some(referent) => {
                    write!(f, " name {name} → {}", ast.referent_name(referent))?;
                }
                None => write!(f, " name {name:?}")?,
            },
            Some(TypeExpr::Expr(expr)) => {
                f.write_str(" expression")?;
                children.push(("expression", Node::Expr(*expr)));
            }
            Some(TypeExpr::Error) => f.write_str(" error")?,
            None => {}
        }
        Ok(ast.provenance(id))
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
            Node::Import(id) => self.write_import(f, id)?,
            Node::Init(id) => self.write_init(f, id, children)?,
            Node::Function(id) => self.write_signature_node(f, id.into(), children)?,
            Node::ExternFunction(id) => self.write_signature_node(f, id.into(), children)?,
            Node::Class(id) => self.write_class_node(f, id.into(), children)?,
            Node::Field(id) => self.write_class_node(f, id.into(), children)?,
            Node::Attribute(id) => self.write_attribute(f, id)?,
            Node::Keyword(span) => return Ok(Some(span)),
            Node::Splice(splice) => {
                children.push(("expression", Node::Expr(splice.expr())));
                Some(splice.provenance())
            }
            Node::ComptimeBlock(id) => {
                write!(f, "{id} {}", self.block_name(id))?;
                if let Some(block) = ast.comptime_block(id) {
                    child("body", Node::Block(block.body()));
                }
                ast.provenance(id)
            }
            Node::Token(token) => {
                write!(f, "{:?} {:?}", token.kind(), token.text())?;
                return Ok(Some(token.span()));
            }
            Node::HookRun(class, index) => {
                if let Some(run) = (self.hooks)(class).get(index) {
                    f.write_str(run.text())?;
                }
                return Ok(None);
            }
            Node::Grammar(node) => return self.write_grammar_node(f, node, children),
            Node::Name(None) => {
                f.write_str("<missing>")?;
                None
            }
            Node::Name(Some(name)) => {
                write!(f, "{:?}", name.text())?;
                Some(name.provenance())
            }
            Node::Marked(marked) => {
                let names: Vec<&str> = marked.segments().iter().map(Ident::text).collect();
                write!(f, "path {:?}", names.join("::"))?;
                Some(marked.provenance())
            }
            Node::ParamList(id) => self.write_signature_node(f, id.into(), children)?,
            Node::Param(id) => self.write_signature_node(f, id.into(), children)?,
            Node::TypeExpr(id) => self.write_type_expr(f, id, children)?,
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

    /// Writes the ID and the path of the attribute `id`, followed by `with
    /// arguments` if it has arguments (decision 0036, §16), and returns its
    /// provenance.
    fn write_attribute(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: AttributeId,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        write!(f, "{id}")?;
        if let Some(attribute) = self.ast.attribute(id) {
            write!(f, " {}", attribute.path_text())?;
            // A bound path with its referent (decision 0035, §7).
            if let Some(referent) = self.ast.referent(id) {
                write!(f, " → {}", self.ast.referent_name(referent))?;
            }
            if attribute.arguments().is_some() {
                f.write_str(" with arguments")?;
            }
        }
        Ok(self.ast.provenance(id))
    }

    /// Writes the ID of the initialization `id`, followed in a project by
    /// the name of its module's `init`, `shapes::init` (decision 0026, §1,
    /// §14), appends its body to `children` and returns its provenance.
    fn write_init(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: InitId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{id}")?;
        if let Some(path) = ast
            .module_of(id)
            .and_then(|module| ast.module_path(module))
            .filter(|path| !path.is_empty())
        {
            write!(f, " {path}::init")?;
        }
        if let Some(init) = ast.init(id) {
            children.push(("body", Node::Block(init.body())));
        }
        Ok(ast.provenance(id))
    }

    /// Writes the details of the grammar-declaration node `node`, appends
    /// its children with their roles to `children` and returns its source
    /// span, like [`write_node`](Self::write_node).
    fn write_grammar_node(
        &self,
        f: &mut fmt::Formatter<'_>,
        node: Grammar<'ast>,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<Span>, fmt::Error> {
        let provenance = match node {
            Grammar::Prelude(directive) => {
                f.write_str(if directive.opts_out() {
                    "false"
                } else {
                    "true"
                })?;
                Some(directive.provenance())
            }
            Grammar::Operator(id) => self.write_operator(f, id, children)?,
            Grammar::Precedence(id) => self.write_precedence(f, id, children)?,
            Grammar::Path(names) => {
                let texts: Vec<&str> = names.iter().map(Ident::text).collect();
                write!(f, "path {:?}", texts.join("::"))?;
                let spans = (
                    names.first().and_then(|name| name.provenance().span()),
                    names.last().and_then(|name| name.provenance().span()),
                );
                return Ok(match spans {
                    (Some(first), Some(last)) => Some(Span::new(
                        first.file(),
                        backseat_base::TextRange::new(first.range().start(), last.range().end()),
                    )),
                    _ => None,
                });
            }
            Grammar::Word(word) => {
                f.write_str(word.text())?;
                return Ok(None);
            }
        };
        Ok(provenance.and_then(Provenance::span))
    }

    /// Writes the ID and the details of the operator declaration `id`
    /// (decision 0032, §5), appends its group, associativity and
    /// transformer to `children` and returns its provenance.
    fn write_operator(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: OperatorId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{id}")?;
        if let Some(decl) = ast.operator(id) {
            if decl.is_exported() {
                f.write_str(" export")?;
            }
            write!(f, " {} {:?}", decl.fixity().name(), decl.symbol())?;
            if !decl.group().is_empty() {
                children.push(("group", Node::Grammar(Grammar::Path(decl.group()))));
            }
            if let Some(word) = decl.associativity() {
                children.push(("associativity", Node::Grammar(Grammar::Word(word))));
            }
            if !decl.transformer().is_empty() {
                children.push((
                    "transformer",
                    Node::Grammar(Grammar::Path(decl.transformer())),
                ));
            }
        }
        Ok(ast.operator_provenance(id))
    }

    /// Writes the ID and the name of the precedence declaration `id`
    /// (decision 0032, §6), appends its references after `above` and
    /// `below` to `children` and returns its provenance.
    fn write_precedence(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: PrecedenceId,
        children: &mut Vec<(&'static str, Node<'ast>)>,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{id}")?;
        if let Some(decl) = ast.precedence(id) {
            if decl.is_exported() {
                f.write_str(" export")?;
            }
            write!(f, " {:?}", decl.name().text())?;
            for group in decl.above() {
                children.push(("above", Node::Grammar(Grammar::Path(group))));
            }
            for group in decl.below() {
                children.push(("below", Node::Grammar(Grammar::Path(group))));
            }
        }
        Ok(ast.precedence_provenance(id))
    }

    /// Writes the ID and the details of the import `id`, its path with `::`
    /// between the segments, after `error` for an erroneous import and
    /// before `after declaration` for one after a declaration, and returns
    /// its provenance.
    fn write_import(
        &self,
        f: &mut fmt::Formatter<'_>,
        id: ImportId,
    ) -> Result<Option<&'ast Provenance>, fmt::Error> {
        let ast = self.ast;
        write!(f, "{id}")?;
        if let Some(import) = ast.import(id) {
            if import.is_erroneous() {
                f.write_str(" error")?;
            }
            let mut separator = " ";
            for segment in import.segments() {
                write!(f, "{separator}{}", segment.text())?;
                separator = "::";
            }
            if let Some(symbol) = import.operator() {
                write!(f, "::operator {symbol:?}")?;
            }
            if import.is_after_declaration() {
                f.write_str(" after declaration")?;
            }
        }
        Ok(ast.provenance(id))
    }

    /// Writes the ID and the details of `node`, a class or a field, appends
    /// its children with their roles to `children` in order and returns its
    /// provenance.
    ///
    /// The details of a class are its quoted name, `<missing>` or
    /// `anonymous`, followed by `export` for an exported class, and its
    /// children are its members in member order; the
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
        let mut exported = false;
        let name = match node {
            NodeId::Class(id) => match ast.class(id) {
                Some(class) if class.is_anonymous() => {
                    children.extend(class.members().iter().map(|&member| member_child(member)));
                    return f.write_str(" anonymous").map(|()| ast.provenance(node));
                }
                Some(class) => {
                    children.extend(attribute_children(class.attributes()));
                    children.extend(class.members().iter().map(|&member| member_child(member)));
                    let runs = (self.hooks)(id);
                    children.extend(
                        runs.iter()
                            .enumerate()
                            .map(|(index, run)| (run.label(), Node::HookRun(id, index))),
                    );
                    exported = class.is_exported();
                    Some(class.name())
                }
                None => None,
            },
            NodeId::Field(id) => ast.field(id).map(|field| {
                children.extend(attribute_children(field.attributes()));
                children.push(("type", Node::TypeExpr(field.ty())));
                field.name()
            }),
            NodeId::Module(_)
            | NodeId::Import(_)
            | NodeId::Init(_)
            | NodeId::Function(_)
            | NodeId::ExternFunction(_)
            | NodeId::ComptimeBlock(_)
            | NodeId::Attribute(_)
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
        if exported {
            f.write_str(" export")?;
        }
        Ok(ast.provenance(node))
    }

    /// Writes the ID of `node`, a function, an extern declaration, a
    /// parameter list or a parameter, and the `export` marker of an exported
    /// declaration, appends its children with their roles to `children` in
    /// order and returns its provenance.
    ///
    /// The children of a function are its name, its parameter list, its
    /// return type and its body; a function that ends in `;` is marked
    /// `without body` and has no body child, and without a signature
    /// (`function Memoize;`) neither a parameter list nor a return type
    /// (decision 0033-core-library-and-prelude, §3); those of an extern declaration its
    /// `unsafe`, if present,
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
            NodeId::Function(id) => {
                if let Some(function) = ast.function(id) {
                    if function.is_exported() {
                        f.write_str(" export")?;
                    }
                    if !function.has_body() {
                        f.write_str(" without body")?;
                    }
                    children.extend(attribute_children(function.attributes()));
                    children.push(("name", Node::Name(function.name())));
                    if function.has_signature() {
                        children.push(("params", Node::ParamList(function.params())));
                        children.push(("return type", Node::TypeExpr(function.return_type())));
                    }
                    if function.has_body() {
                        children.push(("body", Node::Block(function.body())));
                    }
                }
            }
            NodeId::ExternFunction(id) => {
                if let Some(function) = ast.extern_function(id) {
                    if function.is_exported() {
                        f.write_str(" export")?;
                    }
                    children.extend(attribute_children(function.attributes()));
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
            NodeId::Module(_)
            | NodeId::Import(_)
            | NodeId::Init(_)
            | NodeId::ComptimeBlock(_)
            | NodeId::Class(_)
            | NodeId::Field(_)
            | NodeId::Attribute(_)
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
            Some(Expr::Name(name)) => match self.ast.referent(id) {
                // A bound name of injected code (decision 0035, §7).
                Some(referent) => {
                    write!(f, " name {name} → {}", self.ast.referent_name(referent))
                }
                None => write!(f, " name {name:?}"),
            },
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
                for marked in tokens.marked_paths() {
                    children.push(("marked", Node::Marked(marked)));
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
            Some(Expr::Group { inner }) => {
                children.push(("inner", Node::Expr(*inner)));
                f.write_str(" group")
            }
            Some(Expr::Operator {
                symbol,
                fixity,
                operands,
            }) => {
                for operand in operands {
                    children.push(("operand", Node::Expr(*operand)));
                }
                write!(f, " operator {} {:?}", fixity.name(), symbol.text())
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

/// The roles and the nodes of the attributes `attributes` in the dump.
fn attribute_children<'ast>(
    attributes: &[AttributeId],
) -> impl Iterator<Item = (&'static str, Node<'ast>)> + use<'_, 'ast> {
    attributes
        .iter()
        .map(|&attribute| ("attribute", Node::Attribute(attribute)))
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

/// The pending line of the declaration `decl` of a module root.
const fn decl_pending<'ast>(decl: DeclId) -> Pending<'ast> {
    match decl {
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
    }
}
