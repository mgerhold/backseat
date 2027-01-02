//! Lowering of the full CST of `backseat-syntax` to the AST.
//!
//! See the [crate documentation](crate#lowering) for the rules.

use std::collections::HashMap;
use std::vec;

use backseat_base::{ModulePath, Span, TextRange, TextSize};
use backseat_syntax::cst::{self, AstNode};
use backseat_syntax::{
    Fixity, Parse, SpanMap, SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TokenOrigin,
};

use crate::ast::{Ast, AstError};
use crate::id::{
    AttributeId, BlockId, ClassId, DeclId, ExprId, FieldId, FunctionId, InitId, MemberId, ModuleId,
    OperatorId, ParamId, ParamListId, StmtId, TypeExprId,
};
use crate::int_value::IntValue;
use crate::node::{
    ArgumentList, Attribute, Binding, Block, Class, ComptimeBlock, Expr, ExternFunction, Field,
    Function, Ident, Import, Init, MarkedPath, OperandToken, OperatorDecl, Param, ParamList,
    PrecedenceDecl, PreludeDirective, Referent, Splice, Stmt, Token, TokenSequence, TypeExpr,
};
use crate::provenance::{Origin, Provenance};

/// Lowers the CST of a parsed file to an AST: a store with one module, whose
/// path is empty (decision 0025, §11: a single file is a project with one
/// module).
///
/// `parse` should be the full CST returned by
/// [`backseat_syntax::parse`], in which the expression stage has parsed the
/// bodies. Lowering is error tolerant: it accepts the CST of every input,
/// never panics and turns error nodes and missing parts into error nodes or
/// absent optional parts of the AST, as described in the
/// [crate documentation](crate#lowering).
///
/// Lowering reports **no diagnostics**: every problem of the CST is a
/// lexical or syntax error that [`Parse::diagnostics`] already contains, and
/// lowering finds no others. Consumers report `parse.diagnostics()`
/// together with the diagnostics of later stages.
///
/// # Errors
///
/// Returns [`AstError::TooManyNodes`] if the file has more nodes of a kind
/// than the AST can address (`u32::MAX`); since every node except those
/// for missing parts covers at least one byte of the file, this is not
/// expected in practice.
pub fn lower(parse: &Parse) -> Result<Ast, AstError> {
    let mut ast = Ast::new();
    lower_module(&mut ast, ModulePath::empty(), parse)?;
    Ok(ast)
}

/// Lowers the parses of the modules of a project into one store, one module
/// root per module, in **module-path order** (decision 0025, §11, §13).
///
/// Each item is a module's path and the full CST of its file, as for
/// [`lower`]. The modules are lowered in the order of their paths, not in
/// the order in which they are given, so the IDs of the store, which are
/// numbered across all modules, are deterministic. Each module is lowered
/// as [`lower`] lowers a file, with its imports and `export` flags; a store
/// of one module with the empty path is the one that [`lower`] returns.
///
/// # Errors
///
/// Returns [`AstError::ModuleExists`] if two modules have the same path and
/// [`AstError::TooManyNodes`] if an arena is full, as for [`lower`].
pub fn lower_project<'parse>(
    modules: impl IntoIterator<Item = (ModulePath, &'parse Parse)>,
) -> Result<Ast, AstError> {
    let mut modules: Vec<(ModulePath, &Parse)> = modules.into_iter().collect();
    // A stable sort, so that of two modules with one path the first given
    // is lowered and the second reported.
    modules.sort_by(|(left, _), (right, _)| left.cmp(right));
    let mut ast = Ast::new();
    for (path, parse) in modules {
        lower_module(&mut ast, path, parse)?;
    }
    Ok(ast)
}

/// Lowers the parse of one more module into the store `ast`, as a module
/// root with the path `path`, and returns it.
///
/// This lowers the core library, which is mounted into every program after
/// its own modules have been lowered (decision
/// 0033-core-library-and-prelude, §2).
///
/// The store keeps its modules in module-path order whatever the order of
/// lowering, so the new module takes its place among them; the IDs of the
/// nodes already in the store do not change.
///
/// # Errors
///
/// Returns [`AstError::ModuleExists`] if the store has a module with the
/// path, [`AstError::TransactionActive`] inside a transaction and
/// [`AstError::TooManyNodes`] if an arena is full, as for [`lower`].
pub fn lower_into(ast: &mut Ast, path: ModulePath, parse: &Parse) -> Result<ModuleId, AstError> {
    lower_module(ast, path, parse)
}

/// Adds a module root with the path `path` to `ast` and lowers the CST of
/// its file into it: its imports, its initializations and its declarations,
/// in source order.
fn lower_module(ast: &mut Ast, path: ModulePath, parse: &Parse) -> Result<ModuleId, AstError> {
    let source_file = parse.source_file();
    let module = ast.add_module(
        path,
        Provenance::Source(Span::new(parse.file(), source_file.syntax().text_range())),
    )?;
    let mut lowerer = Lowerer {
        spans: parse.span_map(),
        origin: Lowering::Source { module },
        ast,
        decls: Vec::new(),
        classes: Vec::new(),
        referents: HashMap::new(),
    };
    // Imports, initializations, functions, extern declarations, classes
    // and compile-time blocks, in source order; an import after a
    // declaration or an initialization is marked, and so is every
    // initialization after the first (decision 0026, §1).
    let mut declared = false;
    let mut initialized = false;
    for node in source_file.syntax().children() {
        if let Some(import) = cst::ImportDecl::cast(node.clone()) {
            lowerer.import(module, &import, declared)?;
            continue;
        }
        if let Some(init) = cst::InitBlock::cast(node.clone()) {
            lowerer.init(module, &init, initialized, declared)?;
            initialized = true;
        } else if let Some(function) = cst::Function::cast(node.clone()) {
            lowerer.decl_function(&function)?;
        } else if let Some(decl) = cst::ExternDecl::cast(node.clone()) {
            lowerer.extern_decl(&decl)?;
        } else if let Some(class) = cst::Class::cast(node.clone()) {
            lowerer.decl_class(&class)?;
        } else if let Some(decl) = cst::OperatorDecl::cast(node.clone()) {
            lowerer.operator(module, &decl)?;
        } else if let Some(decl) = cst::PrecedenceDecl::cast(node.clone()) {
            lowerer.precedence(module, &decl)?;
        } else if let Some(block) = cst::ComptimeBlock::cast(node) {
            let (block, provenance) = lowerer.comptime_block(&block)?;
            lowerer.ast.add_comptime_block(module, block, provenance)?;
        } else {
            continue;
        }
        declared = true;
    }
    if let Some(directive) = source_file.prelude_directive() {
        let provenance = lowerer.source(directive.syntax().text_range());
        lowerer.ast.set_prelude(
            module,
            PreludeDirective::new(directive.opts_out(), provenance),
        )?;
    }
    lowerer.finish_classes()?;
    Ok(module)
}

/// Lowers the declarations of `parse`, the CST of injected tokens, into
/// `ast` and returns their IDs in source order (decision
/// 0016-token-sequences-and-inject, §4, §5).
///
/// The declarations are function declarations, extern declarations, which
/// `inject` may generate as well (decision 0017, §3), and class
/// declarations (decision 0021, §13), which are lowered like those of a
/// file, with their members.
///
/// `parse` is the result of [`backseat_syntax::parse_tokens`]: the
/// tokens of a token-sequence literal parsed as a source file, whose ranges
/// are relative to its [offset](Parse::offset). Every node gets
/// [`Provenance::Injected`] with the originating run `origin`, the span
/// `call` of the `inject` call and the span of its tokens in the file. The
/// declarations are allocated **detached**: the caller attaches them with
/// [`Ast::insert_decl`], inside its transaction, at a position in the
/// module of the injecting unit, which the position names. Imports and the
/// `export` keyword are not supported in injected code (decision 0025, §6,
/// §8): the parser reports them, and they are not lowered. Lowering is as error
/// tolerant as [`lower`], but the caller is expected to inject only tokens
/// without syntax errors. Compile-time blocks among the declarations are
/// not lowered: an injected block is an error that the caller reports
/// before it lowers anything.
///
/// # Errors
///
/// Returns [`AstError::TooManyNodes`] if an arena of `ast` is full, as for
/// [`lower`].
pub fn lower_injected(
    parse: &Parse,
    ast: &mut Ast,
    origin: Origin,
    call: Span,
    referents: &[Referent],
) -> Result<Vec<DeclId>, AstError> {
    let mut lowerer = Lowerer {
        spans: parse.span_map(),
        origin: Lowering::Injected { origin, call },
        ast,
        decls: Vec::new(),
        classes: Vec::new(),
        referents: bound_referents(parse, referents),
    };
    for node in parse.source_file().syntax().children() {
        if let Some(function) = cst::Function::cast(node.clone()) {
            lowerer.decl_function(&function)?;
        } else if let Some(decl) = cst::ExternDecl::cast(node.clone()) {
            lowerer.extern_decl(&decl)?;
        } else if let Some(class) = cst::Class::cast(node) {
            lowerer.decl_class(&class)?;
        }
    }
    lowerer.finish_classes()?;
    Ok(lowerer.decls)
}

/// Lowers the class members of `parse`, the CST of tokens injected into a
/// class, into `ast` and returns their IDs in member order (decision
/// 0021-reflection, §11).
///
/// `parse` is the result of [`backseat_syntax::parse_members`], whose root
/// is a class body without braces ([`Parse::members`]); for any other
/// parse, the result is empty. The members are fields and static functions,
/// lowered with the rules of a class's members, and every node gets
/// [`Provenance::Injected`] as for [`lower_injected`]. The members are
/// allocated **detached**: the caller attaches them to the class. As for
/// [`lower_injected`], compile-time blocks among the members are not
/// lowered (injecting one is an error that the caller reports), and
/// neither are the erroneous members that are dropped in every class.
///
/// # Errors
///
/// Returns [`AstError::TooManyNodes`] if an arena of `ast` is full, as for
/// [`lower`].
pub fn lower_members(
    parse: &Parse,
    ast: &mut Ast,
    origin: Origin,
    call: Span,
    referents: &[Referent],
) -> Result<Vec<MemberId>, AstError> {
    let mut lowerer = Lowerer {
        spans: parse.span_map(),
        origin: Lowering::Injected { origin, call },
        ast,
        decls: Vec::new(),
        classes: Vec::new(),
        referents: bound_referents(parse, referents),
    };
    let members = lowerer.class_members(parse.members().as_ref(), false)?;
    lowerer.finish_classes()?;
    Ok(members)
}

/// Lowers the expression of `parse`, the output of a transformer parsed as
/// [`Fragment::Expression`](backseat_syntax::Fragment::Expression), into
/// `ast` as a **detached** subtree and returns its root (decision 0034,
/// §8, §10).
///
/// Every node gets [`Provenance::Expanded`] with the use `use_`, the
/// operator declaration `operator` and the transformer `transformer`, and
/// the span of its tokens by their origins, tagged with the index of
/// `use_` ([`Span::with_tag`], [`Ast::expr_at`]). The bound names of the output
/// take the `referents` in order, as for [`lower_injected`]. An output
/// without an expression (the parser reported it) is an error expression.
/// The caller links the root to the use ([`Ast::link_expansion`]).
///
/// # Errors
///
/// Returns [`AstError::TooManyNodes`] if an arena of `ast` is full, as for
/// [`lower`].
pub fn lower_expanded(
    parse: &Parse,
    ast: &mut Ast,
    (use_, operator, transformer): (ExprId, OperatorId, FunctionId),
    referents: &[Referent],
) -> Result<ExprId, AstError> {
    let mut lowerer = Lowerer {
        spans: parse.span_map(),
        origin: Lowering::Expanded {
            use_,
            operator,
            transformer,
        },
        ast,
        decls: Vec::new(),
        classes: Vec::new(),
        referents: bound_referents(parse, referents),
    };
    let operand = parse.expansion().map_or_else(
        || Operand::Error(TextRange::empty(TextSize::new(0))),
        Operand::Expr,
    );
    let root = lowerer.lower_expr(operand)?;
    lowerer.finish_classes()?;
    Ok(root)
}

/// Where the lowered nodes come from, which determines their provenance.
#[derive(Clone, Copy)]
enum Lowering {
    /// A source file: [`Provenance::Source`], declarations appended to the
    /// root of `module`.
    Source {
        /// The module whose file is lowered.
        module: ModuleId,
    },
    /// Tokens that a block or a hook run injects: [`Provenance::Injected`],
    /// declarations allocated detached.
    Injected {
        /// The originating run.
        origin: Origin,
        /// The span of the `inject` call.
        call: Span,
    },
    /// The output of a transformer (decision 0034, §10):
    /// [`Provenance::Expanded`], the expression allocated detached.
    Expanded {
        /// The operator use.
        use_: ExprId,
        /// The operator declaration of the use.
        operator: OperatorId,
        /// The transformer that produced the output.
        transformer: FunctionId,
    },
}

/// The state of a lowering: the AST that receives the nodes, and where the
/// CST comes from.
struct Lowerer<'ast> {
    /// The mapping from the CST's ranges to spans in the parsed file: an
    /// offset, or the origins of injected tokens (decision 0021, §8).
    spans: SpanMap,
    /// Where the nodes come from.
    origin: Lowering,
    /// The AST under construction.
    ast: &'ast mut Ast,
    /// The declarations allocated detached, for [`Lowering::Injected`].
    decls: Vec<DeclId>,
    /// The anonymous classes allocated without their members, with their
    /// bodies, whose members [`Lowerer::finish_classes`] lowers.
    classes: Vec<(ClassId, cst::ClassBody)>,
    /// The referent of each bound name of injected tokens (decision 0035,
    /// §6), by the start of its token in the CST.
    referents: HashMap<TextSize, Referent>,
}

/// The referents of the bound names of `parse` by the start of their
/// tokens in the CST: the bound tokens in order take the referents in
/// order. A bound token without a referent gets none.
fn bound_referents(parse: &Parse, referents: &[Referent]) -> HashMap<TextSize, Referent> {
    parse
        .syntax()
        .descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|token| token.kind() == SyntaxKind::BoundName)
        .zip(referents)
        .map(|(token, referent)| (token.text_range().start(), referent.clone()))
        .collect()
}

/// An expression that remains to be lowered.
enum Operand {
    /// An expression node of the CST.
    Expr(cst::Expr),
    /// Erroneous or incomplete source, lowered to [`Expr::Error`] with
    /// this range.
    Error(TextRange),
}

/// An expression whose children are being lowered.
enum Pending {
    /// A call.
    Call(PendingCall),
    /// A compile-time expression whose operand is being lowered.
    Comptime {
        /// The range of the compile-time expression node.
        range: TextRange,
    },
    /// A group whose inner expression is being lowered.
    Group {
        /// The range of the parenthesized expression node.
        range: TextRange,
    },
    /// An operator application whose operands are being lowered.
    Operator(PendingOperator),
    /// A path whose left side, an expression, is being lowered.
    Path {
        /// The range of the path node.
        range: TextRange,
        /// The range of the left side, the range of its type position.
        left_range: TextRange,
        /// The name after `::`.
        name: Option<Ident>,
    },
}

/// An operator application whose operands are being lowered.
struct PendingOperator {
    /// The range of the application node.
    range: TextRange,
    /// The operator's symbol.
    symbol: Ident,
    /// The operator's fixity.
    fixity: Fixity,
    /// The operands lowered so far.
    operands: Vec<ExprId>,
    /// The operands that remain to be lowered, in source order.
    remaining: vec::IntoIter<Operand>,
    /// The tokens of each operand (decision 0034, §3).
    tokens: Vec<Vec<OperandToken>>,
}

/// A call whose callee or arguments are being lowered.
struct PendingCall {
    /// The range of the call node.
    range: TextRange,
    /// The range of the argument list, from `(` to `)`.
    args_range: TextRange,
    /// Whether the argument list is malformed.
    malformed: bool,
    /// The lowered callee, once it is lowered.
    callee: Option<ExprId>,
    /// The arguments lowered so far.
    args: Vec<ExprId>,
    /// The arguments that remain to be lowered, in source order.
    remaining: vec::IntoIter<Operand>,
}

impl Lowerer<'_> {
    /// The span of `range`, a range of the CST, in the lowered file.
    ///
    /// Only injected tokens none of which has a span have no span (decision
    /// 0021, §8); a token of a literal among them keeps the range in the
    /// CST, which no diagnostic shows, since the literal's node has none.
    fn span(&self, range: TextRange) -> Span {
        self.spans
            .span(range)
            .unwrap_or_else(|| Span::new(self.spans.file(), range))
    }

    /// The provenance of a node whose CST range is `range`.
    fn source(&self, range: TextRange) -> Provenance {
        match self.origin {
            Lowering::Source { .. } => Provenance::Source(self.span(range)),
            Lowering::Injected { origin, call } => Provenance::Injected {
                origin,
                call,
                span: self.spans.span(range),
                splice: self.spans.splice(range),
            },
            Lowering::Expanded {
                use_,
                operator,
                transformer,
            } => Provenance::Expanded {
                use_,
                operator,
                transformer,
                // The span carries the use as its tag, so a diagnostic
                // labeled at it is traced to this expansion, not to another
                // one of the same tokens (decision 0034, §11).
                span: self
                    .spans
                    .span(range)
                    .map(|span| span.with_tag(use_.index())),
                splice: self.spans.splice(range),
            },
        }
    }

    /// Lowers an import of the file into the root of `module` (decision
    /// 0025, §6): its segments, marked as standing after a declaration if
    /// `declared`, and erroneous if it has a syntax error.
    fn import(
        &mut self,
        module: ModuleId,
        import: &cst::ImportDecl,
        declared: bool,
    ) -> Result<(), AstError> {
        let segments = import
            .segments()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())))
            .collect();
        let node = if is_well_formed(import) {
            Import::new(segments)
        } else {
            Import::erroneous(segments)
        };
        let node = match import.operator().and_then(|operator| operator.symbol()) {
            Some(symbol) => node
                .with_operator(symbol.text())
                .with_operator_span(self.spans.span(symbol.syntax().text_range())),
            None => node,
        };
        let node = if declared {
            node.after_declaration()
        } else {
            node
        };
        let provenance = self.source(import.syntax().text_range());
        self.ast.add_import(module, node, provenance)?;
        Ok(())
    }

    /// The names of `name`, a name or a path, with their provenance.
    fn qualified(&self, name: Option<cst::QualifiedName>) -> Vec<Ident> {
        name.map(|name| {
            name.segments()
                .map(|token| Ident::new(token.text(), self.source(token.text_range())))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Lowers an operator declaration into the root of `module` (decision
    /// 0032, §5), if it declares an operator: one whose fixity and symbol
    /// the parser accepted.
    fn operator(&mut self, module: ModuleId, decl: &cst::OperatorDecl) -> Result<(), AstError> {
        let Some(written) = decl.symbol() else {
            return Ok(());
        };
        let (Some(fixity), Some(symbol)) = (decl.fixity(), written.valid()) else {
            return Ok(());
        };
        let associativity = decl
            .associativity_word()
            .map(|word| Ident::new(word.text(), self.source(word.text_range())));
        let node = OperatorDecl::new(
            decl.export_kw().is_some(),
            fixity,
            symbol,
            self.qualified(decl.group()),
            associativity,
            self.qualified(decl.transformer()),
        )
        .with_symbol_span(self.spans.span(written.syntax().text_range()));
        let provenance = self.source(declaration_range(decl.syntax()));
        self.ast.add_operator(module, node, provenance)?;
        Ok(())
    }

    /// Lowers a precedence declaration into the root of `module` (decision
    /// 0032, §6), if it has a name.
    fn precedence(&mut self, module: ModuleId, decl: &cst::PrecedenceDecl) -> Result<(), AstError> {
        let Some(name) = decl.name() else {
            return Ok(());
        };
        let name = Ident::new(name.text(), self.source(name.text_range()));
        let mut above = Vec::new();
        let mut below = Vec::new();
        for relation in decl.relations() {
            let groups = relation
                .groups()
                .map(|group| self.qualified(Some(group)))
                .filter(|group| !group.is_empty());
            if relation.is_above() {
                above.extend(groups);
            } else {
                below.extend(groups);
            }
        }
        let node = PrecedenceDecl::new(decl.export_kw().is_some(), name, above, below);
        let provenance = self.source(declaration_range(decl.syntax()));
        self.ast.add_precedence(module, node, provenance)?;
        Ok(())
    }

    /// Lowers an initialization of the file into the root of `module`
    /// (decision 0026, §1): its body as the body of a compile-time block,
    /// marked as a duplicate if `duplicate`, as standing after a
    /// declaration if `declared`, and as exported if `export` precedes it.
    fn init(
        &mut self,
        module: ModuleId,
        init: &cst::InitBlock,
        duplicate: bool,
        declared: bool,
    ) -> Result<InitId, AstError> {
        let syntax = init.syntax();
        let body = if let Some(body) = init.body() {
            self.block(&body)?
        } else {
            // The parser always creates the body; without one, the
            // initialization is incomplete, like a compile-time block
            // without a body.
            let range = gap(syntax, None);
            let tail = self.lower_expr(Operand::Error(range))?;
            self.alloc_block(Vec::new(), Some(tail), range)?
        };
        // The parser always creates the keyword; without one, the span is
        // empty at the start of the node.
        let keyword = init.init_kw().map_or_else(
            || TextRange::empty(syntax.text_range().start()),
            |token| token.text_range(),
        );
        let node = Init::new(self.span(keyword), body);
        let node = if duplicate { node.duplicate() } else { node };
        let node = if declared {
            node.after_declaration()
        } else {
            node
        };
        let node = if init.export_kw().is_some() {
            node.exported()
        } else {
            node
        };
        let provenance = self.source(syntax.text_range());
        self.ast.add_init(module, node, provenance)
    }

    /// The span of the `export` keyword `export` of a declaration of the
    /// file, or `None` for injected tokens, where `export` is not supported
    /// (decision 0025, §8).
    fn export_span(&self, export: Option<SyntaxToken>) -> Option<Span> {
        match self.origin {
            Lowering::Source { .. } => export.map(|token| self.span(token.text_range())),
            Lowering::Injected { .. } | Lowering::Expanded { .. } => None,
        }
    }

    /// Lowers a function declaration with its `export` and adds it to the
    /// module root, or allocates it detached for injected tokens.
    fn decl_function(&mut self, function: &cst::Function) -> Result<(), AstError> {
        let export = self.export_span(function.export_kw());
        let (function, provenance) = self.function(function)?;
        let function = function.with_export(export);
        match self.origin {
            Lowering::Source { module } => {
                self.ast.add_function(module, function, provenance)?;
            }
            Lowering::Injected { .. } | Lowering::Expanded { .. } => {
                let id = self.ast.alloc_function(function, provenance)?;
                self.decls.push(id.into());
            }
        }
        Ok(())
    }

    /// Lowers the parts of a function, a declaration or a static function,
    /// and returns the function node to allocate with its provenance.
    fn function(&mut self, function: &cst::Function) -> Result<(Function, Provenance), AstError> {
        let syntax = function.syntax();
        let return_type = function.return_type();
        let body = function.body();
        let start_of = |node: Option<&SyntaxNode>| node.map(|node| node.text_range().start());

        let name = function
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));

        let next = start_of(return_type.as_ref().map(AstNode::syntax))
            .or_else(|| start_of(body.as_ref().map(AstNode::syntax)));
        let params = self.param_list(function.parameter_list(), gap(syntax, next))?;

        let return_type = match &return_type {
            Some(return_type) => self.return_type(return_type)?,
            None => self.alloc_type_expr(
                TypeExpr::Error,
                gap(syntax, start_of(body.as_ref().map(AstNode::syntax))),
            )?,
        };

        let body = if let Some(block) = &body {
            self.block(block)?
        } else {
            // A function without a body ended early at a header error; the
            // error tail keeps type checking from also reporting a missing
            // tail expression.
            let range = gap(syntax, None);
            let tail = self.lower_expr(Operand::Error(range))?;
            self.alloc_block(Vec::new(), Some(tail), range)?
        };

        let attributes = self.attributes(function.attributes())?;
        let mut node = Function::new(name, params, return_type, body).with_attributes(attributes);
        if let Some(semicolon) = function.semicolon() {
            node = node.without_body(
                self.source(semicolon.text_range()),
                function.parameter_list().is_some(),
            );
        }
        Ok((node, self.source(syntax.text_range())))
    }

    /// Lowers an extern declaration (decision 0017, §3) with its `export`
    /// and adds it to the module root, or allocates it detached for injected
    /// tokens.
    fn extern_decl(&mut self, decl: &cst::ExternDecl) -> Result<(), AstError> {
        let syntax = decl.syntax();
        let return_type = decl.return_type();
        let semicolon = decl.semicolon().map(|token| token.text_range().start());

        let unsafe_span = decl.unsafe_kw().map(|token| self.span(token.text_range()));
        let name = decl
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));

        let next = return_type
            .as_ref()
            .map(|return_type| return_type.syntax().text_range().start())
            .or(semicolon);
        let params = self.param_list(decl.parameter_list(), gap(syntax, next))?;

        let return_type = match &return_type {
            Some(return_type) => self.return_type(return_type)?,
            None => self.alloc_type_expr(TypeExpr::Error, gap(syntax, semicolon))?,
        };

        let attributes = self.attributes(decl.attributes())?;
        let function = ExternFunction::new(name, params, return_type, unsafe_span)
            .with_export(self.export_span(decl.export_kw()))
            .with_attributes(attributes);
        let provenance = self.source(syntax.text_range());
        match self.origin {
            Lowering::Source { module } => {
                self.ast.add_extern_function(module, function, provenance)?;
            }
            Lowering::Injected { .. } | Lowering::Expanded { .. } => {
                let id = self.ast.alloc_extern_function(function, provenance)?;
                self.decls.push(id.into());
            }
        }
        Ok(())
    }

    /// Lowers a compile-time block, at the top level or in a class, and
    /// returns the block node to allocate with its provenance.
    fn comptime_block(
        &mut self,
        block: &cst::ComptimeBlock,
    ) -> Result<(ComptimeBlock, Provenance), AstError> {
        let syntax = block.syntax();
        let body = if let Some(body) = block.body() {
            self.block(&body)?
        } else {
            // The parser always creates the body; without one, the block
            // is incomplete, like a function without a body.
            let range = gap(syntax, None);
            let tail = self.lower_expr(Operand::Error(range))?;
            self.alloc_block(Vec::new(), Some(tail), range)?
        };
        Ok((ComptimeBlock::new(body), self.source(syntax.text_range())))
    }

    /// Lowers a class declaration with its members and its `export` and
    /// adds it to the module root, or allocates it detached for injected
    /// tokens.
    fn decl_class(&mut self, class: &cst::Class) -> Result<(), AstError> {
        let name = class
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));
        let attributes = self.attributes(class.attributes())?;
        let members = self.class_members(class.body().as_ref(), true)?;
        let mut node = Class::declared(name, members)
            .with_export(self.export_span(class.export_kw()))
            .with_attributes(attributes);
        if class.semicolon().is_some() && class.body().is_none() {
            node = node.with_shorthand();
        }
        let provenance = self.source(class.syntax().text_range());
        match self.origin {
            Lowering::Source { module } => {
                self.ast.add_class(module, node, provenance)?;
            }
            Lowering::Injected { .. } | Lowering::Expanded { .. } => {
                let id = self.ast.alloc_class(node, provenance)?;
                self.decls.push(id.into());
            }
        }
        Ok(())
    }

    /// Lowers the members of a class body, allocated detached, and returns
    /// their IDs in member order: each field, each static function and,
    /// if `blocks` is set, each compile-time block. Everything else in the
    /// body (stray tokens, nested classes, extern declarations) is dropped;
    /// the parser reported it. A missing body has no members.
    fn class_members(
        &mut self,
        body: Option<&cst::ClassBody>,
        blocks: bool,
    ) -> Result<Vec<MemberId>, AstError> {
        let mut members = Vec::new();
        for member in body.into_iter().flat_map(cst::ClassBody::members) {
            let id = match member {
                cst::Member::Field(field) => self.field(&field)?.into(),
                cst::Member::Function(function) => {
                    let (function, provenance) = self.function(&function)?;
                    self.ast.alloc_function(function, provenance)?.into()
                }
                cst::Member::ComptimeBlock(block) if blocks => {
                    let (block, provenance) = self.comptime_block(&block)?;
                    self.ast.alloc_comptime_block(block, provenance)?.into()
                }
                cst::Member::ComptimeBlock(_) => continue,
            };
            members.push(id);
        }
        Ok(members)
    }

    /// Lowers a field: its name and its type position, an error if the type
    /// is missing.
    fn field(&mut self, field: &cst::Field) -> Result<FieldId, AstError> {
        let syntax = field.syntax();
        let name = field
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));
        let semicolon = field.semicolon().map(|token| token.text_range().start());
        let attributes = self.attributes(field.attributes())?;
        let ty = self.type_position(field.ty(), gap(syntax, semicolon))?;
        let provenance = self.source(syntax.text_range());
        self.ast
            .alloc_field(Field::new(name, ty).with_attributes(attributes), provenance)
    }

    /// Lowers the well-formed attributes `attributes` of a declaration or
    /// member, in written order (decision 0036, §7), and returns their IDs;
    /// a malformed attribute is no attribute node of the CST.
    fn attributes(
        &mut self,
        attributes: impl Iterator<Item = cst::Attribute>,
    ) -> Result<Vec<AttributeId>, AstError> {
        attributes
            .map(|attribute| {
                // A bound name is the whole path of an attribute of generated
                // code, with its referent (decision 0035, §6).
                let bound = attribute.bound_name();
                let path = bound.as_ref().map_or_else(
                    || {
                        attribute
                            .segments()
                            .map(|token| Ident::new(token.text(), self.source(token.text_range())))
                            .collect()
                    },
                    |token| vec![Ident::new(token.text(), self.source(token.text_range()))],
                );
                let arguments = attribute
                    .arguments()
                    .map(|arguments| self.span(arguments.syntax().text_range()));
                let provenance = self.source(attribute.syntax().text_range());
                let id = self
                    .ast
                    .alloc_attribute(Attribute::new(path, arguments), provenance)?;
                let referent = bound
                    .and_then(|token| self.referents.get(&token.text_range().start()).cloned());
                if let Some(referent) = referent {
                    self.ast.set_referent(id, referent);
                }
                Ok(id)
            })
            .collect()
    }

    /// Lowers a type position of the CST: a name, or the expression of a
    /// type expression node (a call, a path or an anonymous class). A
    /// missing type position is an error with the range `missing`, and a
    /// type expression node that is not exactly one expression is an error
    /// that spans its non-trivia elements.
    fn type_position(
        &mut self,
        ty: Option<cst::Type>,
        missing: TextRange,
    ) -> Result<TypeExprId, AstError> {
        match ty {
            Some(cst::Type::Name(name)) => match name.ident() {
                Some(ident) => self.alloc_type_expr(
                    TypeExpr::Name(ident.text().to_owned()),
                    name.syntax().text_range(),
                ),
                None => match name.bound_name() {
                    Some(bound) => self.bound_type(&bound, name.syntax().text_range()),
                    None => self.alloc_type_expr(TypeExpr::Error, missing),
                },
            },
            Some(cst::Type::Expr(ty)) => {
                let elements: Vec<SyntaxElement> = ty.syntax().children_with_tokens().collect();
                let segment = match segment(&elements) {
                    Some(Operand::Expr(expr)) => Some(Operand::Expr(ungrouped(expr))),
                    other => other,
                };
                match segment {
                    Some(Operand::Expr(cst::Expr::NameRef(name))) => self.name_type(&name),
                    Some(Operand::Expr(expr)) => {
                        let expr = self.lower_expr(Operand::Expr(expr))?;
                        self.alloc_type_expr(TypeExpr::Expr(expr), ty.syntax().text_range())
                    }
                    Some(Operand::Error(range)) => self.alloc_type_expr(TypeExpr::Error, range),
                    None => self.alloc_type_expr(TypeExpr::Error, missing),
                }
            }
            None => self.alloc_type_expr(TypeExpr::Error, missing),
        }
    }

    /// Lowers a name expression in a type position, the left side of a
    /// path: a type name.
    fn name_type(&mut self, name: &cst::NameRef) -> Result<TypeExprId, AstError> {
        if let Some(bound) = name.bound_name() {
            return self.bound_type(&bound, name.syntax().text_range());
        }
        let ty = name.ident().map_or(TypeExpr::Error, |ident| {
            TypeExpr::Name(ident.text().to_owned())
        });
        self.alloc_type_expr(ty, name.syntax().text_range())
    }

    /// Lowers the bound name `bound` in a type position with the range
    /// `range` (decision 0035, §6): a type name with the bound name's text
    /// and its referent, or an error if it has none.
    fn bound_type(
        &mut self,
        bound: &SyntaxToken,
        range: TextRange,
    ) -> Result<TypeExprId, AstError> {
        let Some(referent) = self.referents.get(&bound.text_range().start()).cloned() else {
            return self.alloc_type_expr(TypeExpr::Error, range);
        };
        let id = self.alloc_type_expr(TypeExpr::Name(bound.text().to_owned()), range)?;
        self.ast.set_referent(id, referent);
        Ok(id)
    }

    /// Lowers a parameter list: one [`Param`] for each segment between
    /// `(`, `,` and `)` that is not empty (decision 0017, §2).
    ///
    /// A segment that is exactly one parameter node is that parameter. Any
    /// other segment (a parameter that the parser skipped as an error node,
    /// possibly next to a parameter) is a parameter without a name and with
    /// an erroneous type, both spanning the segment's non-trivia elements,
    /// so that the number of parameters stays the number of segments. A
    /// list without `)` is [unclosed](ParamList::unclosed). A missing
    /// parameter list is an empty one with the range `missing`.
    fn param_list(
        &mut self,
        list: Option<cst::ParameterList>,
        missing: TextRange,
    ) -> Result<ParamListId, AstError> {
        let Some(list) = list else {
            let provenance = self.source(missing);
            return self.ast.alloc_param_list(ParamList::new(), provenance);
        };
        let mut segments = Vec::new();
        let mut current = Vec::new();
        for element in list.syntax().children_with_tokens() {
            let kind = element.kind();
            if kind == SyntaxKind::Comma {
                segments.push(std::mem::take(&mut current));
            } else if kind != SyntaxKind::LParen && kind != SyntaxKind::RParen && !kind.is_trivia()
            {
                current.push(element);
            }
        }
        segments.push(current);

        let mut params = Vec::new();
        for segment in segments {
            let (Some(first_element), Some(last_element)) = (segment.first(), segment.last())
            else {
                continue;
            };
            let single = match segment.as_slice() {
                [element] => element.as_node().cloned().and_then(cst::Parameter::cast),
                _ => None,
            };
            let param = if let Some(param) = single {
                self.param(&param)?
            } else {
                let range = TextRange::new(
                    first_element.text_range().start(),
                    last_element.text_range().end(),
                );
                let ty = self.alloc_type_expr(TypeExpr::Error, range)?;
                let provenance = self.source(range);
                self.ast.alloc_param(Param::new(None, ty), provenance)?
            };
            params.push(param);
        }
        let list_node = if list.r_paren().is_some() {
            ParamList::with_params(params)
        } else {
            ParamList::unclosed(params)
        };
        let provenance = self.source(list.syntax().text_range());
        self.ast.alloc_param_list(list_node, provenance)
    }

    /// Lowers a parameter: its name and its type, an error if the type is
    /// missing.
    fn param(&mut self, param: &cst::Parameter) -> Result<ParamId, AstError> {
        let syntax = param.syntax();
        let name = param
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));
        let ty = self.type_position(param.ty(), gap(syntax, None))?;
        let provenance = self.source(syntax.text_range());
        self.ast.alloc_param(Param::new(name, ty), provenance)
    }

    /// Allocates a type expression with the range.
    fn alloc_type_expr(
        &mut self,
        type_expr: TypeExpr,
        range: TextRange,
    ) -> Result<TypeExprId, AstError> {
        let provenance = self.source(range);
        self.ast.alloc_type_expr(type_expr, provenance)
    }

    /// Allocates a block with the statements, tail expression and range.
    fn alloc_block(
        &mut self,
        statements: Vec<StmtId>,
        tail: Option<ExprId>,
        range: TextRange,
    ) -> Result<BlockId, AstError> {
        let provenance = self.source(range);
        self.ast
            .alloc_block(Block::with_statements(statements, tail), provenance)
    }

    /// Lowers the type position of a return type node, an error if the
    /// type is missing.
    fn return_type(&mut self, return_type: &cst::ReturnType) -> Result<TypeExprId, AstError> {
        self.type_position(return_type.ty(), gap(return_type.syntax(), None))
    }

    /// Lowers a body of a function, a compile-time block or an unsafe block:
    /// its statements in source order, then its tail.
    fn block(&mut self, block: &cst::Block) -> Result<BlockId, AstError> {
        let range = block.syntax().text_range();
        // The elements that are not statements are the tail segment.
        let mut statements = Vec::new();
        let mut contents: Vec<SyntaxElement> = Vec::new();
        if let Some(group) = block.token_group() {
            for element in group.syntax().children_with_tokens() {
                match element.as_node().cloned().and_then(cst::Stmt::cast) {
                    Some(cst::Stmt::ComptimeLet(statement)) => {
                        statements.push(self.comptime_let(&statement)?);
                    }
                    Some(cst::Stmt::Expr(statement)) => {
                        statements.push(self.expr_stmt(&statement)?);
                    }
                    None => contents.push(element),
                }
            }
        }
        let mut tail = segment(&contents);
        if block.r_brace().is_none() {
            // An unclosed body is incomplete; the parser reported it.
            let contents_range = match tail {
                Some(Operand::Expr(ref expr)) => expr.syntax().text_range(),
                Some(Operand::Error(range)) => range,
                None => TextRange::empty(range.end()),
            };
            tail = Some(Operand::Error(contents_range));
        }
        let tail = tail.map(|tail| self.lower_expr(tail)).transpose()?;
        self.alloc_block(statements, tail, range)
    }

    /// Lowers a `comptime let` statement: its binding, then its
    /// initializer.
    fn comptime_let(&mut self, statement: &cst::ComptimeLet) -> Result<StmtId, AstError> {
        let syntax = statement.syntax();
        let initializer = statement.initializer();
        let semicolon = statement
            .semicolon()
            .map(|token| token.text_range().start());

        let name = statement.name();
        // A missing name is an empty range before the next part that exists.
        let name_range = name.as_ref().map_or_else(
            || {
                let next = statement
                    .eq()
                    .map(|token| token.text_range().start())
                    .or_else(|| {
                        initializer
                            .as_ref()
                            .map(|initializer| initializer.syntax().text_range().start())
                    })
                    .or(semicolon);
                gap(syntax, next)
            },
            SyntaxToken::text_range,
        );
        let name = name.map(|token| Ident::new(token.text(), self.source(name_range)));
        let provenance = self.source(name_range);
        let binding = self.ast.alloc_binding(Binding::new(name), provenance)?;

        let initializer = match initializer {
            Some(initializer) if semicolon.is_some() => Operand::Expr(initializer),
            // A statement without `;` is incomplete; the parser reported it.
            Some(initializer) => Operand::Error(initializer.syntax().text_range()),
            None => Operand::Error(gap(syntax, semicolon)),
        };
        let initializer = self.lower_expr(initializer)?;

        let provenance = self.source(syntax.text_range());
        self.ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding,
                initializer,
            },
            provenance,
        )
    }

    /// Lowers an expression statement: its expression.
    fn expr_stmt(&mut self, statement: &cst::ExprStmt) -> Result<StmtId, AstError> {
        let syntax = statement.syntax();
        let semicolon = statement
            .semicolon()
            .map(|token| token.text_range().start());
        // The parser creates an expression statement only for an expression
        // followed by `;`; the other cases keep a CST without them lowerable.
        let expr = match statement.expression() {
            Some(expr) if semicolon.is_some() => Operand::Expr(expr),
            Some(expr) => Operand::Error(expr.syntax().text_range()),
            None => Operand::Error(gap(syntax, semicolon)),
        };
        let expr = self.lower_expr(expr)?;
        let provenance = self.source(syntax.text_range());
        self.ast.alloc_stmt(Stmt::Expr { expr }, provenance)
    }

    /// Starts lowering the infix application `infix`: pushes its pending
    /// operator and returns its left operand, the first to lower. The parser
    /// builds an application only after a left operand; a missing right
    /// operand is an error with an empty span after the operator.
    fn start_infix(&self, pending: &mut Vec<Pending>, infix: &cst::InfixExpr) -> Operand {
        let syntax = infix.syntax();
        let operator = infix.operator();
        let after = operator.as_ref().map_or_else(
            || syntax.text_range().end(),
            |token| token.text_range().end(),
        );
        let lhs = infix
            .lhs()
            .map_or_else(|| Operand::Error(gap(syntax, None)), Operand::Expr);
        let rhs = infix
            .rhs()
            .map_or_else(|| Operand::Error(TextRange::empty(after)), Operand::Expr);
        let operator = self.symbol(syntax, operator.as_ref());
        let tokens = [infix.lhs(), infix.rhs()]
            .iter()
            .map(|operand| self.operand_tokens(syntax, operand.as_ref()))
            .collect();
        start_operator(
            pending,
            syntax.text_range(),
            operator,
            Fixity::Infix,
            (vec![lhs, rhs], tokens),
        )
    }

    /// Starts lowering the prefix application `prefix`: pushes its pending
    /// operator and returns its operand; a missing operand is an error.
    fn start_prefix(&self, pending: &mut Vec<Pending>, prefix: &cst::PrefixExpr) -> Operand {
        let syntax = prefix.syntax();
        let operator = prefix.operator();
        let operand = prefix
            .operand()
            .map_or_else(|| Operand::Error(gap(syntax, None)), Operand::Expr);
        let operator = self.symbol(syntax, operator.as_ref());
        let tokens = vec![self.operand_tokens(syntax, prefix.operand().as_ref())];
        start_operator(
            pending,
            syntax.text_range(),
            operator,
            Fixity::Prefix,
            (vec![operand], tokens),
        )
    }

    /// The expression of the name `name`, with the referent of a bound
    /// name (decision 0035, §6); a bound name without a referent is an
    /// error node.
    fn name_ref(&self, name: &cst::NameRef) -> (Expr, Option<Referent>) {
        if let Some(ident) = name.ident() {
            return (Expr::Name(ident.text().to_owned()), None);
        }
        let Some(bound) = name.bound_name() else {
            return (Expr::Error, None);
        };
        self.referents
            .get(&bound.text_range().start())
            .cloned()
            .map_or((Expr::Error, None), |referent| {
                (Expr::Name(bound.text().to_owned()), Some(referent))
            })
    }

    /// Lowers an expression and returns its ID.
    ///
    /// Calls and compile-time expressions nest arbitrarily deeply in their
    /// callees, arguments and operands, so the expression tree is lowered
    /// with an explicit stack of pending expressions instead of recursion.
    /// Children are allocated before their parents.
    fn lower_expr(&mut self, operand: Operand) -> Result<ExprId, AstError> {
        let mut pending: Vec<Pending> = Vec::new();
        let mut next = operand;
        loop {
            // The referent of a bound name (decision 0035, §6).
            let mut referent = None;
            // Descend into `next` until a leaf (or an erroneous call) is
            // lowered.
            let (expr, range) = match next {
                Operand::Error(range) => (Expr::Error, range),
                Operand::Expr(cst::Expr::Literal(literal)) => {
                    (int_literal(&literal), literal.syntax().text_range())
                }
                Operand::Expr(cst::Expr::Unit(unit)) => (Expr::Unit, unit.syntax().text_range()),
                Operand::Expr(cst::Expr::Unsafe(block)) => {
                    (self.unsafe_block(&block)?, block.syntax().text_range())
                }
                Operand::Expr(cst::Expr::TokenSequence(tokens)) => {
                    (self.token_sequence(&tokens)?, tokens.syntax().text_range())
                }
                Operand::Expr(cst::Expr::NameRef(name)) => {
                    let (expr, bound) = self.name_ref(&name);
                    referent = bound;
                    (expr, name.syntax().text_range())
                }
                Operand::Expr(cst::Expr::Comptime(comptime)) => {
                    let syntax = comptime.syntax();
                    pending.push(Pending::Comptime {
                        range: syntax.text_range(),
                    });
                    // A missing operand is an error after `comptime`.
                    next = comptime
                        .operand()
                        .map_or_else(|| Operand::Error(gap(syntax, None)), Operand::Expr);
                    continue;
                }
                Operand::Expr(cst::Expr::Paren(paren)) => {
                    next = start_group(&mut pending, &paren);
                    continue;
                }
                Operand::Expr(cst::Expr::Group(group)) => {
                    // An invisible group stands for its contents (decision
                    // 0034, §3); the parser reported contents that are no
                    // expression.
                    next = group.contents().map_or_else(
                        || Operand::Error(group.syntax().text_range()),
                        Operand::Expr,
                    );
                    continue;
                }
                Operand::Expr(cst::Expr::Infix(infix)) => {
                    next = self.start_infix(&mut pending, &infix);
                    continue;
                }
                Operand::Expr(cst::Expr::Prefix(prefix)) => {
                    next = self.start_prefix(&mut pending, &prefix);
                    continue;
                }
                Operand::Expr(cst::Expr::Path(path)) => match self.path(&path)? {
                    PathStep::Done(expr) => (expr, path.syntax().text_range()),
                    PathStep::Left(path, left) => {
                        // The left side is a call or a path: an expression in
                        // a type position of its own.
                        pending.push(path);
                        next = Operand::Expr(left);
                        continue;
                    }
                },
                Operand::Expr(cst::Expr::Class(class)) => {
                    (self.anonymous_class(&class)?, class.syntax().text_range())
                }
                Operand::Expr(cst::Expr::Call(call)) => {
                    let range = call.syntax().text_range();
                    if let Some(parts) = call_parts(&call) {
                        let CallParts {
                            callee,
                            args,
                            args_range,
                            malformed,
                        } = parts;
                        pending.push(Pending::Call(PendingCall {
                            range,
                            args_range,
                            malformed,
                            callee: None,
                            args: Vec::new(),
                            remaining: args.into_iter(),
                        }));
                        next = Operand::Expr(callee);
                        continue;
                    }
                    (Expr::Error, range)
                }
            };
            let done = self.ast.alloc_expr(expr, self.source(range))?;
            if let Some(referent) = referent {
                self.ast.set_referent(done, referent);
            }
            match self.ascend(&mut pending, done)? {
                Ascent::Finished(done) => return Ok(done),
                Ascent::Next(operand) => next = operand,
            }
        }
    }

    /// Ascends from the lowered expression `done`: hands it to the
    /// expression that waits for it, allocates every expression whose parts
    /// are complete, and returns the next operand that a pending call waits
    /// for, or the outermost expression when nothing is pending.
    fn ascend(&mut self, pending: &mut Vec<Pending>, mut done: ExprId) -> Result<Ascent, AstError> {
        loop {
            let mut call = match pending.pop() {
                None => return Ok(Ascent::Finished(done)),
                Some(Pending::Comptime { range }) => {
                    let expr = Expr::Comptime { operand: done };
                    done = self.ast.alloc_expr(expr, self.source(range))?;
                    continue;
                }
                Some(Pending::Group { range }) => {
                    let expr = Expr::Group { inner: done };
                    done = self.ast.alloc_expr(expr, self.source(range))?;
                    continue;
                }
                Some(Pending::Operator(mut operator)) => {
                    operator.operands.push(done);
                    if let Some(operand) = operator.remaining.next() {
                        pending.push(Pending::Operator(operator));
                        return Ok(Ascent::Next(operand));
                    }
                    let PendingOperator {
                        range,
                        symbol,
                        fixity,
                        operands,
                        tokens,
                        ..
                    } = operator;
                    let expr = Expr::Operator {
                        symbol,
                        fixity,
                        operands,
                    };
                    done = self.ast.alloc_expr(expr, self.source(range))?;
                    self.ast.set_operand_tokens(done, tokens);
                    continue;
                }
                Some(Pending::Path {
                    range,
                    left_range,
                    name,
                }) => {
                    let left = self.alloc_type_expr(TypeExpr::Expr(done), left_range)?;
                    done = self
                        .ast
                        .alloc_expr(Expr::Path { left, name }, self.source(range))?;
                    continue;
                }
                Some(Pending::Call(call)) => call,
            };
            // The callee comes first, then the arguments.
            let callee = match call.callee {
                None => {
                    call.callee = Some(done);
                    done
                }
                Some(callee) => {
                    call.args.push(done);
                    callee
                }
            };
            if let Some(operand) = call.remaining.next() {
                pending.push(Pending::Call(call));
                return Ok(Ascent::Next(operand));
            }
            let provenance = self.source(call.args_range);
            let args = if call.malformed {
                ArgumentList::malformed(call.args, provenance)
            } else {
                ArgumentList::new(call.args, provenance)
            };
            let expr = Expr::Call { callee, args };
            done = self.ast.alloc_expr(expr, self.source(call.range))?;
        }
    }
}

impl Lowerer<'_> {
    /// The tokens of `operand`, an operand of the operator application
    /// `application`, as its transformer receives them (decision 0034, §3):
    /// from its first to its last token, inner trivia included, each with
    /// its origin and, for a bound name, its referent. A token of a file
    /// lies "in" the whole application for the span rule of decision 0021,
    /// §8. A missing operand has no tokens.
    fn operand_tokens(
        &self,
        application: &SyntaxNode,
        operand: Option<&cst::Expr>,
    ) -> Vec<OperandToken> {
        let Some(operand) = operand else {
            return Vec::new();
        };
        let whole = self.span(application.text_range());
        let tokens: Vec<SyntaxToken> = operand
            .syntax()
            .descendants_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .collect();
        let first = tokens.iter().position(|token| !token.kind().is_trivia());
        let last = tokens.iter().rposition(|token| !token.kind().is_trivia());
        let (Some(first), Some(last)) = (first, last) else {
            return Vec::new();
        };
        tokens
            .get(first..=last)
            .unwrap_or_default()
            .iter()
            .map(|token| {
                let range = token.text_range();
                let origin = self
                    .spans
                    .origin(range)
                    .unwrap_or_else(|| TokenOrigin::written(self.span(range), whole));
                let referent = (token.kind() == SyntaxKind::BoundName)
                    .then(|| self.referents.get(&range.start()).cloned())
                    .flatten();
                OperandToken::new(token.kind(), token.text(), origin, referent)
            })
            .collect()
    }

    /// The symbol of the operator application `node` with the operator
    /// token `operator`; the parser always adds the token, so without one
    /// the symbol is empty and has the span of the application.
    fn symbol(&self, node: &SyntaxNode, operator: Option<&SyntaxToken>) -> Ident {
        operator.map_or_else(
            || Ident::new("", self.source(node.text_range())),
            |token| Ident::new(token.text(), self.source(token.text_range())),
        )
    }

    /// Starts lowering a path: its left side is a name, lowered to a type
    /// name; or an expression, which remains to be lowered in a type
    /// position of its own; or missing, an error type position (the parser
    /// makes a `::` without a left side an error node instead, so this is
    /// only defensive).
    fn path(&mut self, path: &cst::Path) -> Result<PathStep, AstError> {
        let syntax = path.syntax();
        let range = syntax.text_range();
        let name = path
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));
        let left = match path.left().map(ungrouped) {
            Some(cst::Expr::NameRef(left)) => self.name_type(&left)?,
            Some(left) => {
                let left_range = left.syntax().text_range();
                let pending = Pending::Path {
                    range,
                    left_range,
                    name,
                };
                return Ok(PathStep::Left(pending, left));
            }
            None => {
                let before = path.colon_colon().map(|token| token.text_range().start());
                self.alloc_type_expr(TypeExpr::Error, gap(syntax, before))?
            }
        };
        Ok(PathStep::Done(Expr::Path { left, name }))
    }

    /// The expression of an unsafe block, whose body is lowered
    /// recursively; the parser limits the nesting depth of unsafe blocks
    /// (decision 0017, §5). Without a body (`unsafe` without `{`), the
    /// block is incomplete and an error.
    fn unsafe_block(&mut self, block: &cst::UnsafeBlock) -> Result<Expr, AstError> {
        Ok(match block.body() {
            Some(body) => Expr::Unsafe {
                body: self.block(&body)?,
            },
            None => Expr::Error,
        })
    }

    /// The expression of an anonymous class expression. Without a body
    /// (`class` without `{`), the class is incomplete and an error.
    ///
    /// The class is allocated without members; its members are lowered
    /// later, by [`Lowerer::finish_classes`]. Lowering them here would
    /// recurse through members, bodies and expressions for each nested
    /// class, and the frames of a level are large enough that the parser's
    /// nesting limit would not keep the call stack small.
    fn anonymous_class(&mut self, class: &cst::ClassExpr) -> Result<Expr, AstError> {
        let Some(body) = class.body() else {
            return Ok(Expr::Error);
        };
        let provenance = self.source(class.syntax().text_range());
        let id = self
            .ast
            .alloc_class(Class::anonymous(Vec::new()), provenance)?;
        self.classes.push((id, body));
        Ok(Expr::Class(id))
    }

    /// Lowers the members of the anonymous classes allocated so far,
    /// including those of the anonymous classes that the members contain,
    /// and attaches them to their classes.
    fn finish_classes(&mut self) -> Result<(), AstError> {
        while let Some((class, body)) = self.classes.pop() {
            let members = self.class_members(Some(&body), true)?;
            self.ast.fill_class(class, members)?;
        }
        Ok(())
    }

    /// The expression of a token-sequence literal: its unparsed contents
    /// with the kind, text and span of each token, and its splices, or an
    /// error if the literal is unclosed (incomplete, reported by the
    /// parser).
    ///
    /// The expression of each splice is lowered recursively; the parser
    /// counts each literal and each splice as levels of its nesting limit.
    /// It is the splice's contents between `$(` and `)` as a segment (see
    /// [`segment`]); an unclosed splice is incomplete and an error, and an
    /// empty one is an error with an empty range after `$(`.
    fn token_sequence(&mut self, literal: &cst::TokenSequence) -> Result<Expr, AstError> {
        if literal.close().is_none() {
            return Ok(Expr::Error);
        }
        let tokens = literal
            .contents()
            .map(|token| Token::new(token.kind(), token.text(), self.span(token.text_range())))
            .collect();
        let mut splices = Vec::new();
        for splice in literal.splices() {
            let syntax = splice.syntax();
            let r_paren = splice.r_paren();
            let contents: Vec<SyntaxElement> = syntax
                .children_with_tokens()
                .filter(|element| {
                    element.kind() != SyntaxKind::SpliceOpen && element.kind() != SyntaxKind::RParen
                })
                .collect();
            let operand = match segment(&contents) {
                Some(Operand::Expr(expr)) if r_paren.is_some() => Operand::Expr(expr),
                // An unclosed splice is incomplete; the parser reported it.
                Some(Operand::Expr(expr)) => Operand::Error(expr.syntax().text_range()),
                Some(Operand::Error(range)) => Operand::Error(range),
                None => {
                    Operand::Error(gap(syntax, r_paren.map(|token| token.text_range().start())))
                }
            };
            let expr = self.lower_expr(operand)?;
            splices.push(Splice::new(expr, self.source(syntax.text_range())));
        }
        let marked = literal
            .marked_paths()
            .map(|path| {
                let segments = path
                    .names()
                    .map(|name| Ident::new(name.text(), self.source(name.text_range())))
                    .collect();
                MarkedPath::new(segments, self.source(path.syntax().text_range()))
            })
            .collect();
        Ok(Expr::TokenSequence(
            TokenSequence::with_splices(tokens, splices).with_marked_paths(marked),
        ))
    }
}

/// The result of ascending from a lowered expression.
enum Ascent {
    /// The outermost expression is lowered.
    Finished(ExprId),
    /// A pending call waits for this operand.
    Next(Operand),
}

/// The first step of lowering a path.
enum PathStep {
    /// The path is lowered: its left side is a name or missing.
    Done(Expr),
    /// The left side, an expression, remains to be lowered before the path.
    Left(Pending, cst::Expr),
}

/// The parts of a complete call.
struct CallParts {
    /// The callee.
    callee: cst::Expr,
    /// The argument operands in source order.
    args: Vec<Operand>,
    /// The range of the argument list, from `(` to `)`.
    args_range: TextRange,
    /// Whether the argument list is [malformed](ArgumentList#malformed).
    malformed: bool,
}

/// The parts of a complete call, or `None` if the call is incomplete: its
/// callee or argument list is missing, or the argument list has no `)`.
fn call_parts(call: &cst::Call) -> Option<CallParts> {
    let callee = call.callee()?;
    let argument_list = call.argument_list()?;
    argument_list.r_paren()?;
    let mut segments = Vec::new();
    let mut current = Vec::new();
    for element in argument_list.syntax().children_with_tokens() {
        let kind = element.kind();
        if kind == SyntaxKind::Comma {
            segments.push(segment(&std::mem::take(&mut current)));
        } else if kind != SyntaxKind::LParen && kind != SyntaxKind::RParen {
            current.push(element);
        }
    }
    let last = segment(&current);
    // An empty last segment after a comma is a trailing comma, which is
    // valid; every other segment must be exactly one expression.
    let malformed = segments
        .iter()
        .any(|segment| !matches!(segment, Some(Operand::Expr(_))))
        || matches!(last, Some(Operand::Error(_)));
    let args = segments.into_iter().chain([last]).flatten().collect();
    Some(CallParts {
        callee,
        args,
        args_range: argument_list.syntax().text_range(),
        malformed,
    })
}

/// Lowers a segment of an expression context: the contents of a body or
/// one argument of a call.
///
/// An empty segment (only trivia) has no expression. A segment that is
/// exactly one expression node is that expression. Any other segment
/// contains erroneous source (an error node, possibly next to an
/// expression, or tokens the expression stage did not parse); it becomes an
/// error expression that covers its non-trivia elements.
fn segment(elements: &[SyntaxElement]) -> Option<Operand> {
    let mut significant = elements
        .iter()
        .filter(|element| !element.kind().is_trivia());
    let first = significant.next()?;
    let last = significant.next_back();
    if last.is_none()
        && let Some(expr) = first.as_node().cloned().and_then(cst::Expr::cast)
    {
        return Some(Operand::Expr(expr));
    }
    let start = first.text_range().start();
    let end = last.unwrap_or(first).text_range().end();
    Some(Operand::Error(TextRange::new(start, end)))
}

/// The empty range for a missing part of `parent`: directly after the last
/// non-trivia child of `parent` that ends at or before `before`, or after
/// all of them if `before` is `None`. Without such a child, the range is at
/// the start of `parent`.
fn gap(parent: &SyntaxNode, before: Option<TextSize>) -> TextRange {
    let end = parent
        .children_with_tokens()
        .filter(|element| !element.kind().is_trivia())
        .map(|element| element.text_range().end())
        .take_while(|&end| before.is_none_or(|before| end <= before))
        .last()
        .unwrap_or_else(|| parent.text_range().start());
    TextRange::empty(end)
}

/// The integer literal `literal`, or an error if it is malformed.
fn int_literal(literal: &cst::Literal) -> Expr {
    literal
        .digits()
        .and_then(|digits| IntValue::from_str_radix(digits.digits(), digits.radix()).ok())
        .map_or(Expr::Error, Expr::IntLiteral)
}

/// Starts lowering the parentheses `paren`: pushes the pending group and
/// returns its inner expression; `()` has no inner expression, an error.
fn start_group(pending: &mut Vec<Pending>, paren: &cst::ParenExpr) -> Operand {
    let syntax = paren.syntax();
    pending.push(Pending::Group {
        range: syntax.text_range(),
    });
    let before = paren.r_paren().map(|token| token.text_range().start());
    paren
        .inner()
        .map_or_else(|| Operand::Error(gap(syntax, before)), Operand::Expr)
}

/// Starts lowering an operator application with the range `range`, the
/// operator token `operator` of `fixity` and the `operands` in source
/// order with their tokens: pushes it as pending and returns its first
/// operand.
fn start_operator(
    pending: &mut Vec<Pending>,
    range: TextRange,
    operator: Ident,
    fixity: Fixity,
    (operands, tokens): (Vec<Operand>, Vec<Vec<OperandToken>>),
) -> Operand {
    let mut remaining = operands.into_iter();
    let first = remaining.next().unwrap_or(Operand::Error(range));
    pending.push(Pending::Operator(PendingOperator {
        range,
        symbol: operator,
        fixity,
        operands: Vec::new(),
        remaining,
        tokens,
    }));
    first
}

/// `expr` without the invisible groups around it (decision 0034, §3): a
/// group in a name or type position stands for its contents. A group
/// without contents stays as it is.
fn ungrouped(expr: cst::Expr) -> cst::Expr {
    if let cst::Expr::Group(group) = &expr {
        group.contents().unwrap_or(expr)
    } else {
        expr
    }
}

/// Whether an import has no syntax error: exactly `import`, a name, any
/// number of `::` and a name, and `;`, with only trivia between them
/// (decision 0025, Grammar).
///
/// Every other import is erroneous: a re-export (`export import`), a glob,
/// an alias, a group, a missing name or `;`, and stray tokens, all of which
/// the parser reported (decision 0025, §6). An import in injected tokens is
/// not lowered at all.
fn is_well_formed(import: &cst::ImportDecl) -> bool {
    let mut elements = import
        .syntax()
        .children_with_tokens()
        .filter(|element| !element.kind().is_trivia());
    if elements.next().map(|element| element.kind()) != Some(SyntaxKind::ImportKw) {
        return false;
    }
    loop {
        if elements.next().map(|element| element.kind()) != Some(SyntaxKind::Ident) {
            return false;
        }
        match elements.next().map(|element| element.kind()) {
            Some(SyntaxKind::Semicolon) => return elements.next().is_none(),
            Some(SyntaxKind::ColonColon) => {}
            _ => return false,
        }
        // An operator import ends with the operator part and `;` (decision
        // 0033, §10).
        if let Some(operator) = import.operator() {
            return operator
                .symbol()
                .is_some_and(|symbol| symbol.valid().is_some())
                && import.semicolon().is_some()
                && import
                    .syntax()
                    .children_with_tokens()
                    .filter(|element| !element.kind().is_trivia())
                    .last()
                    .is_some_and(|element| element.kind() == SyntaxKind::Semicolon)
                && import
                    .syntax()
                    .children_with_tokens()
                    .filter(|element| element.kind() == SyntaxKind::ErrorNode)
                    .count()
                    == 0;
        }
    }
}

/// The range of the declaration `node` without the attributes before it
/// (which the AST does not keep for operator and precedence declarations)
/// and without its trivia.
fn declaration_range(node: &SyntaxNode) -> TextRange {
    let mut elements = node
        .children_with_tokens()
        .filter(|element| !element.kind().is_trivia() && element.kind() != SyntaxKind::Attribute);
    let start = elements.next().map_or_else(
        || node.text_range().start(),
        |element| element.text_range().start(),
    );
    TextRange::new(start, node.text_range().end())
}
