//! Lowering of the full CST of `backseat-syntax` to the AST.
//!
//! See the [crate documentation](crate#lowering) for the rules.

use std::vec;

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_syntax::cst::{self, AstNode};
use backseat_syntax::{Parse, SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::ast::{Ast, AstError};
use crate::id::{BlockId, ComptimeBlockId, ExprId, FunctionId, ParamListId, StmtId, TypeExprId};
use crate::int_value::IntValue;
use crate::node::{
    ArgumentList, Binding, Block, ComptimeBlock, Expr, Function, Ident, ParamList, Stmt, Token,
    TokenSequence, TypeExpr,
};
use crate::provenance::Provenance;

/// Lowers the CST of a parsed file to an AST.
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
    let source_file = parse.source_file();
    let mut ast = Ast::new(Provenance::Source(Span::new(
        parse.file(),
        source_file.syntax().text_range(),
    )));
    let mut lowerer = Lowerer {
        file: parse.file(),
        offset: parse.offset(),
        origin: Origin::Source,
        ast: &mut ast,
        functions: Vec::new(),
    };
    // Functions, extern declarations and compile-time blocks, in source
    // order.
    for node in source_file.syntax().children() {
        if let Some(function) = cst::Function::cast(node.clone()) {
            lowerer.function(&function)?;
        } else if let Some(decl) = cst::ExternDecl::cast(node.clone()) {
            lowerer.extern_decl(&decl)?;
        } else if let Some(block) = cst::ComptimeBlock::cast(node) {
            lowerer.comptime_block(&block)?;
        }
    }
    Ok(ast)
}

/// Lowers the function declarations of `parse`, the CST of injected tokens,
/// into `ast` and returns their IDs in source order (decision
/// 0016-token-sequences-and-inject, §4, §5).
///
/// `parse` is the result of [`backseat_syntax::parse_tokens`]: the
/// tokens of a token-sequence literal parsed as a source file, whose ranges
/// are relative to its [offset](Parse::offset). Every node gets
/// [`Provenance::Injected`] with the originating block `block`, the span
/// `call` of the `inject` call and the span of its tokens in the file. The
/// functions are allocated **detached**: the caller attaches them with
/// [`Ast::insert_decl`], inside its transaction. Lowering is as error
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
    block: ComptimeBlockId,
    call: Span,
) -> Result<Vec<FunctionId>, AstError> {
    let mut lowerer = Lowerer {
        file: parse.file(),
        offset: parse.offset(),
        origin: Origin::Injected { block, call },
        ast,
        functions: Vec::new(),
    };
    for node in parse.source_file().syntax().children() {
        if let Some(function) = cst::Function::cast(node.clone()) {
            lowerer.function(&function)?;
        } else if let Some(decl) = cst::ExternDecl::cast(node) {
            lowerer.extern_decl(&decl)?;
        }
    }
    Ok(lowerer.functions)
}

/// Where the lowered nodes come from, which determines their provenance.
#[derive(Clone, Copy)]
enum Origin {
    /// A source file: [`Provenance::Source`], declarations appended to the
    /// file root.
    Source,
    /// Tokens that a compile-time block injects: [`Provenance::Injected`],
    /// declarations allocated detached.
    Injected {
        /// The originating block.
        block: ComptimeBlockId,
        /// The span of the `inject` call.
        call: Span,
    },
}

/// The state of a lowering: the AST that receives the nodes, and where the
/// CST comes from.
struct Lowerer<'ast> {
    /// The parsed file.
    file: FileId,
    /// The offset of the parsed text in the file, added to the CST's
    /// ranges.
    offset: TextSize,
    /// Where the nodes come from.
    origin: Origin,
    /// The AST under construction.
    ast: &'ast mut Ast,
    /// The functions allocated detached, for [`Origin::Injected`].
    functions: Vec<FunctionId>,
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
    fn span(&self, range: TextRange) -> Span {
        Span::new(self.file, range.checked_add(self.offset).unwrap_or(range))
    }

    /// The provenance of a node whose CST range is `range`.
    fn source(&self, range: TextRange) -> Provenance {
        let span = self.span(range);
        match self.origin {
            Origin::Source => Provenance::Source(span),
            Origin::Injected { block, call } => Provenance::Injected {
                block,
                call,
                span: Some(span),
            },
        }
    }

    /// Lowers a function declaration and adds it to the file root.
    fn function(&mut self, function: &cst::Function) -> Result<(), AstError> {
        let syntax = function.syntax();
        let return_type = function.return_type();
        let body = function.body();
        let start_of = |node: Option<&SyntaxNode>| node.map(|node| node.text_range().start());

        let name = function
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));

        let params_range = function.parameter_list().map_or_else(
            || {
                let next = start_of(return_type.as_ref().map(AstNode::syntax))
                    .or_else(|| start_of(body.as_ref().map(AstNode::syntax)));
                gap(syntax, next)
            },
            |params| params.syntax().text_range(),
        );
        let params = self.param_list(params_range)?;

        let has_parameters = function
            .parameter_list()
            .is_some_and(|list| list.parameters().next().is_some());
        let return_type = match &return_type {
            // Parameters are not lowered yet (decision 0017, §2; #251): the
            // erroneous return type keeps the function from being checked
            // or built as one without parameters.
            Some(return_type) if has_parameters => {
                self.alloc_type_expr(TypeExpr::Error, return_type.syntax().text_range())?
            }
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

        let function = Function::new(name, params, return_type, body);
        self.add_function(function, syntax.text_range())
    }

    /// Lowers an extern declaration, which is not lowered as such yet
    /// (decision 0017, §3; #251): it becomes a function with its name, an
    /// empty parameter list, an erroneous return type and a body whose tail
    /// is an error, so that its name is declared, but neither it nor a
    /// function that calls it is checked further or built.
    fn extern_decl(&mut self, decl: &cst::ExternDecl) -> Result<(), AstError> {
        let syntax = decl.syntax();
        let name = decl
            .name()
            .map(|token| Ident::new(token.text(), self.source(token.text_range())));
        let params_range = decl
            .parameter_list()
            .map_or_else(|| gap(syntax, None), |list| list.syntax().text_range());
        let params = self.param_list(params_range)?;
        let return_range = decl.return_type().map_or_else(
            || gap(syntax, None),
            |return_type| return_type.syntax().text_range(),
        );
        let return_type = self.alloc_type_expr(TypeExpr::Error, return_range)?;
        let range = gap(syntax, None);
        let tail = self.lower_expr(Operand::Error(range))?;
        let body = self.alloc_block(Vec::new(), Some(tail), range)?;
        let function = Function::new(name, params, return_type, body);
        self.add_function(function, syntax.text_range())
    }

    /// Adds `function`, lowered from the CST range `range`: to the file
    /// root for a source file, detached for injected tokens.
    fn add_function(&mut self, function: Function, range: TextRange) -> Result<(), AstError> {
        let provenance = self.source(range);
        match self.origin {
            Origin::Source => {
                self.ast.add_function(function, provenance)?;
            }
            Origin::Injected { .. } => {
                let id = self.ast.alloc_function(function, provenance)?;
                self.functions.push(id);
            }
        }
        Ok(())
    }

    /// Lowers a compile-time block and adds it to the file root.
    fn comptime_block(&mut self, block: &cst::ComptimeBlock) -> Result<(), AstError> {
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
        self.ast
            .add_comptime_block(ComptimeBlock::new(body), self.source(syntax.text_range()))?;
        Ok(())
    }

    /// Allocates an empty parameter list with the range.
    fn param_list(&mut self, range: TextRange) -> Result<ParamListId, AstError> {
        let provenance = self.source(range);
        self.ast.alloc_param_list(ParamList::new(), provenance)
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

    /// Lowers the type of a return type node: a type name, or an error if
    /// the type name is missing.
    fn return_type(&mut self, return_type: &cst::ReturnType) -> Result<TypeExprId, AstError> {
        let name = return_type
            .type_name()
            .and_then(|type_name| Some((type_name.ident()?, type_name.syntax().text_range())));
        match name {
            Some((ident, range)) => {
                self.alloc_type_expr(TypeExpr::Name(ident.text().to_owned()), range)
            }
            None => self.alloc_type_expr(TypeExpr::Error, gap(return_type.syntax(), None)),
        }
    }

    /// Lowers a body of a function or a compile-time block: its statements
    /// in source order, then its tail.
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
            // Descend into `next` until a leaf (or an erroneous call) is
            // lowered.
            let (expr, range) = match next {
                Operand::Error(range) => (Expr::Error, range),
                Operand::Expr(cst::Expr::Literal(literal)) => {
                    let value = literal.digits().and_then(|digits| {
                        IntValue::from_str_radix(digits.digits(), digits.radix()).ok()
                    });
                    (
                        value.map_or(Expr::Error, Expr::IntLiteral),
                        literal.syntax().text_range(),
                    )
                }
                Operand::Expr(cst::Expr::Unit(unit)) => (Expr::Unit, unit.syntax().text_range()),
                // Not lowered yet (decision 0017, §5; #251): an error node,
                // which semantic analysis does not check and which makes the
                // BIR of the function an internal error.
                Operand::Expr(cst::Expr::Unsafe(block)) => {
                    (Expr::Error, block.syntax().text_range())
                }
                Operand::Expr(cst::Expr::TokenSequence(tokens)) => {
                    (self.token_sequence(&tokens), tokens.syntax().text_range())
                }
                Operand::Expr(cst::Expr::NameRef(name)) => (
                    name.ident()
                        .map_or(Expr::Error, |ident| Expr::Name(ident.text().to_owned())),
                    name.syntax().text_range(),
                ),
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
            let mut done = self.ast.alloc_expr(expr, self.source(range))?;

            // Ascend: hand the lowered expression to the expression that
            // waits for it, and allocate every expression whose parts are
            // complete.
            loop {
                let mut call = match pending.pop() {
                    None => return Ok(done),
                    Some(Pending::Comptime { range }) => {
                        let expr = Expr::Comptime { operand: done };
                        done = self.ast.alloc_expr(expr, self.source(range))?;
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
                    next = operand;
                    break;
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
}

impl Lowerer<'_> {
    /// The expression of a token-sequence literal: its unparsed contents
    /// with the kind, text and span of each token, or an error if the
    /// literal is unclosed (incomplete, reported by the parser).
    fn token_sequence(&self, literal: &cst::TokenSequence) -> Expr {
        if literal.close().is_none() {
            return Expr::Error;
        }
        let tokens = literal
            .contents()
            .map(|token| Token::new(token.kind(), token.text(), self.span(token.text_range())))
            .collect();
        Expr::TokenSequence(TokenSequence::new(tokens))
    }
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
