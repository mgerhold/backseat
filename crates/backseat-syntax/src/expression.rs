//! The expression stage, the third parsing stage: a Pratt parser that parses
//! the unresolved token groups of the structural CST into expression nodes,
//! with the built-in calls, paths and parentheses and the infix and prefix
//! operators of an [`OperatorEnvironment`] (decision 0032, §14).

use backseat_base::{FileId, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Edit, Suggestion};
use rowan::{Checkpoint, GreenNodeBuilder, NodeOrToken, WalkEvent};

use crate::SyntaxKind;
use crate::codes;
use crate::cst::{SyntaxNode, SyntaxToken};
use crate::delimiter::{GroupMatch, match_group};
use crate::lexer::{Lexed, Token};
use crate::operator::{
    Associativity, Fixity, GroupId, GroupOrder, InfixOperator, OperatorEnvironment, PrefixOperator,
};
use crate::parser::{
    Level, MARKER, NOT_IN_LITERAL_LABEL, Parse, Tokens, describe_token, file_span, quote, raw,
    split_help, structure, unexpected_marker_unlabeled, unexpected_splice_unlabeled,
};

/// The maximum height of the CST of an expression, in nodes: an expression
/// whose tree would be deeper is rejected with a diagnostic. Each call adds
/// a level to its callee and two levels (the call and its argument list) to
/// its arguments, so `f(f(…f()…))` can nest 128 calls and `f()()…` can chain
/// 255. A compile-time expression adds a level to its operand (decision
/// 0009, §3), an operator application a level to its highest operand and a
/// pair of parentheses a level to its contents (decision 0032, §14).
///
/// The parser itself does not recurse, but Rowan drops and compares trees
/// recursively, so the depth of the CST must be bounded for hostile input.
pub(crate) const MAX_EXPRESSION_DEPTH: usize = 256;

/// Rebuilds the CST of `structure`, a result of the structural parser, with
/// every token group parsed by the expression parser with `environment`,
/// and adds the syntax diagnostics of the expression stage. With `splices`,
/// a splice is an atom of an expression, and the splices that the
/// structural parser found in name positions are parsed (see
/// [`parse_with_splices`](crate::parse_with_splices)).
pub(crate) fn parse_expressions(
    structure: &Parse,
    environment: &OperatorEnvironment,
    splices: bool,
    whole_file: bool,
) -> Parse {
    parse_expressions_at(structure, environment, 0, splices, whole_file).0
}

/// Like [`parse_expressions`] for a CST whose expressions lie `base_levels`
/// levels below the expressions around them (the members of an anonymous
/// class, which counts as a level, decision 0020, §2). Also returns the
/// height of the highest expression tree in the CST, in nodes.
fn parse_expressions_at(
    structure: &Parse,
    environment: &OperatorEnvironment,
    base_levels: usize,
    splices: bool,
    whole_file: bool,
) -> (Parse, usize) {
    let mut builder = GreenNodeBuilder::new();
    let mut diagnostics: Vec<Diagnostic> = structure.diagnostics().iter().cloned().collect();
    let mut height = 0;
    // The text of a whole file, for the suggested edits of the import help
    // of an inactive operator (decision 0033, §11); generated code has no
    // file text of its own, so its edits are the caller's (decision 0034,
    // §4).
    let source =
        (whole_file && environment.has_exporters() && structure.offset() == TextSize::new(0))
            .then(|| structure.syntax().to_string());
    let mut preorder = structure.syntax().preorder_with_tokens();
    while let Some(event) = preorder.next() {
        match event {
            WalkEvent::Enter(NodeOrToken::Node(node)) => {
                builder.start_node(raw(node.kind()));
                let kind = node.kind();
                if !matches!(
                    kind,
                    SyntaxKind::TokenGroup | SyntaxKind::TypeExpr | SyntaxKind::Splice
                ) {
                    continue;
                }
                preorder.skip_subtree();
                let tokens: Vec<SyntaxToken> = node
                    .descendants_with_tokens()
                    .filter_map(NodeOrToken::into_token)
                    .collect();
                let end = tokens.len();
                let mut parser = GroupParser {
                    file: structure.file(),
                    offset: structure.offset(),
                    environment,
                    delimiters: match_group(tokens.iter().map(SyntaxToken::kind)),
                    end,
                    tokens,
                    position: 0,
                    closing: None,
                    contents: Contents::Type,
                    block: None,
                    type_position: None,
                    enclosing: None,
                    builder: &mut builder,
                    diagnostics: &mut diagnostics,
                    reported: false,
                    frames: Vec::new(),
                    base_levels,
                    statement: None,
                    splices,
                    source: source.as_deref(),
                };
                let group = if kind == SyntaxKind::Splice {
                    // A splice in a name position, in the parse mode with
                    // splices; its node is open already.
                    parser.splice_contents(end)
                } else if kind == SyntaxKind::TypeExpr {
                    parser.type_position = Some(node.text_range());
                    parser.type_expression()
                } else {
                    group_context(&node, &mut parser);
                    parser.group()
                };
                height = height.max(group);
            }
            WalkEvent::Enter(NodeOrToken::Token(token)) => {
                builder.token(raw(token.kind()), token.text());
            }
            WalkEvent::Leave(NodeOrToken::Node(_)) => builder.finish_node(),
            WalkEvent::Leave(NodeOrToken::Token(_)) => {}
        }
    }
    let parse = Parse::new(
        structure.file(),
        structure.offset(),
        builder.finish(),
        diagnostics,
    );
    (parse, height)
}

/// Sets up `parser` for the token group `group`, the contents of a body:
/// the `}` that closes it, and the compile-time block whose body it is.
fn group_context(group: &SyntaxNode, parser: &mut GroupParser<'_>) {
    parser.closing = group
        .next_sibling_or_token()
        .and_then(NodeOrToken::into_token)
        .filter(|token| token.kind() == SyntaxKind::RBrace);
    // The `comptime` keyword of a compile-time block whose body this group
    // is.
    // An initialization's body is parsed as the contents of a compile-time
    // block (decision 0026, §2), with its `init` keyword in the place of
    // `comptime`.
    parser.block = group
        .parent()
        .and_then(|body| body.parent())
        .filter(|parent| {
            matches!(
                parent.kind(),
                SyntaxKind::ComptimeBlock | SyntaxKind::InitBlock
            )
        })
        .and_then(|parent| {
            parent
                .children_with_tokens()
                .filter_map(NodeOrToken::into_token)
                .find(|token| matches!(token.kind(), SyntaxKind::ComptimeKw | SyntaxKind::InitKw))
        });
    parser.contents = if parser.block.is_some() {
        Contents::ComptimeBlock
    } else if group
        .parent()
        .is_some_and(|parent| parent.kind() == SyntaxKind::Expansion)
    {
        Contents::Expansion
    } else {
        Contents::Body
    };
}

/// The kind of the contents that the parser is parsing: the contents of a
/// body, or of an unsafe block inside it. They differ only in the
/// statements they allow.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Contents {
    /// A function body: `body_contents = { statement } , [ expression ] ;`.
    Body,
    /// The body of a compile-time block: `block_contents = { expr_stmt } ,
    /// [ expression ] ;` (decision 0013, §1).
    ComptimeBlock,
    /// The contents of an unsafe block: `unsafe_contents = { expr_stmt } ,
    /// [ expression ] ;` (decision 0017, §5).
    Unsafe,
    /// The tokens of a type position, parsed as one expression (decision
    /// 0020, Grammar).
    Type,
    /// The output of a transformer, parsed as one expression (decision
    /// 0034, §4).
    Expansion,
}

/// What the expression parser does next.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Parse the start of an operand: an atom, a prefix operator, a `(`, an
    /// unsafe block, an anonymous class or, where it may stand, a
    /// `comptime`.
    Start,
    /// Apply calls and paths to the expression that starts at `start` and
    /// whose tree has the height `height`.
    Postfix {
        /// The position of the expression in the open node.
        start: Checkpoint,
        /// The height of the expression's tree, in nodes.
        height: usize,
        /// Whether a `::` may follow the expression: after a name, a call
        /// or a path (decision 0020, §8), or an invisible group (decision
        /// 0034, §3).
        path: bool,
        /// The invisible group that the expression is, if it is one.
        group: Option<ClosedGroup>,
    },
    /// Continue after a complete operand that starts at `start` and whose
    /// tree has the height `height`: an infix operator may follow.
    Operand {
        /// The position of the operand in the open node.
        start: Checkpoint,
        /// The height of the operand's tree, in nodes.
        height: usize,
    },
    /// Hand a complete expression whose tree has the height `height` to the
    /// innermost open frame.
    Complete {
        /// The height of the expression's tree, in nodes.
        height: usize,
    },
    /// Continue the innermost open argument list after an argument.
    AfterArgument,
}

/// An invisible group that the parser has closed (decision 0034, §3): the
/// index of its [`SyntaxKind::GroupOpen`] among the group's tokens and the
/// kind of the node of its contents.
#[derive(Clone, Copy, Debug)]
struct ClosedGroup {
    /// The index of the group's opening token.
    open: usize,
    /// The kind of the node of the contents, with inner groups removed.
    contents: SyntaxKind,
}

/// An open construct whose inner expression the parser is parsing.
#[derive(Clone, Debug)]
enum Frame {
    /// An open argument list: the parser has started a
    /// [`SyntaxKind::Call`] node and its [`SyntaxKind::ArgumentList`] node
    /// and parses the arguments.
    Arguments {
        /// The position of the callee, where the call node starts.
        start: Checkpoint,
        /// The height of the call's tree so far, in nodes.
        height: usize,
    },
    /// An open compile-time expression: the parser has started a
    /// [`SyntaxKind::ComptimeExpr`] node, added its `comptime` keyword and
    /// parses the operand.
    Comptime {
        /// The `comptime` keyword.
        keyword: SyntaxToken,
    },
    /// An open pair of parentheses: the parser has started a
    /// [`SyntaxKind::ParenExpr`] node, added its `(` and parses the
    /// contents.
    Paren {
        /// The position of the parenthesized expression.
        start: Checkpoint,
    },
    /// An infix operator whose right operand the parser is parsing: it has
    /// started the [`SyntaxKind::InfixExpr`] node around the left operand
    /// and added the operator.
    Infix {
        /// The position of the application, where its left operand starts.
        start: Checkpoint,
        /// The operator token.
        token: SyntaxToken,
        /// The operator's group and associativity.
        operator: InfixOperator,
        /// The height of the left operand's tree, in nodes.
        height: usize,
    },
    /// An open invisible group (decision 0034, §3): the parser has started
    /// a [`SyntaxKind::OperandGroup`] node, added its
    /// [`SyntaxKind::GroupOpen`] and parses the contents, whose depth is
    /// counted afresh.
    Group {
        /// The position of the group.
        start: Checkpoint,
        /// The index of the group's opening token.
        open: usize,
    },
    /// A prefix operator whose operand the parser is parsing: it has started
    /// the [`SyntaxKind::PrefixExpr`] node and added the operator.
    Prefix {
        /// The position of the application.
        start: Checkpoint,
        /// The operator token.
        token: SyntaxToken,
        /// The operator's group.
        operator: PrefixOperator,
    },
}

impl Frame {
    /// The number of levels that the frame's nodes add above the expression
    /// inside it: the call and the argument list, or the compile-time
    /// expression, the parentheses or the operator application.
    const fn levels(&self) -> usize {
        match self {
            Self::Arguments { .. } => 2,
            Self::Comptime { .. }
            | Self::Paren { .. }
            | Self::Group { .. }
            | Self::Infix { .. }
            | Self::Prefix { .. } => 1,
        }
    }

    /// Whether the frame is an operator application, whose operand is no
    /// place for `comptime` (decision 0032, §10).
    const fn is_operator(&self) -> bool {
        matches!(self, Self::Infix { .. } | Self::Prefix { .. })
    }
}

/// Why [`GroupParser::expression`] stops without a further step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    /// No expression starts at the next token; nothing was consumed.
    NoExpression,
    /// The contents ended inside an open frame, which was closed.
    Ended,
    /// The expression is complete; its tree has the given height.
    Done(usize),
}

/// A position where the parser expects an expression, which determines the
/// message if none is found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Position {
    /// The start of a statement or the tail expression of a body.
    Tail,
    /// An argument of a call.
    Argument,
    /// The operand of a `comptime` expression or of an operator.
    Operand,
    /// The contents of parentheses.
    Paren,
    /// The initializer of a `comptime let` statement.
    Initializer,
    /// The expression of a splice (decision 0021, §4).
    Splice,
}

impl Position {
    /// What the parser expects at the position, for messages.
    const fn expectation(self) -> &'static str {
        match self {
            Self::Tail => "an expression or `}`",
            Self::Argument => "an expression or `)`",
            Self::Operand | Self::Paren | Self::Initializer | Self::Splice => "an expression",
        }
    }
}

/// A part of a `comptime let` statement, in source order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    /// The name of the binding.
    Name,
    /// The `=`.
    Eq,
    /// The initializer expression.
    Initializer,
    /// The terminating `;`.
    Semicolon,
}

impl Part {
    /// The parts of a statement after its `comptime let`, in source order.
    const ALL: [Self; 4] = [Self::Name, Self::Eq, Self::Initializer, Self::Semicolon];

    /// Whether `token` is (or starts) this part, with the operators of
    /// `environment`. With `splices`, a splice starts an expression.
    fn accepts(
        self,
        token: &SyntaxToken,
        splices: bool,
        environment: &OperatorEnvironment,
    ) -> bool {
        match self {
            Self::Name => token.kind() == SyntaxKind::Ident,
            Self::Eq => is_eq(token),
            Self::Initializer => {
                starts_expression(token.kind())
                    || (splices && token.kind() == SyntaxKind::SpliceOpen)
                    || environment.is_active(token.text(), Fixity::Prefix)
            }
            Self::Semicolon => token.kind() == SyntaxKind::Semicolon,
        }
    }
}

/// The state of the expression parser while it parses one token group.
///
/// Like the structural parser, it works on the non-trivia tokens and adds
/// trivia lazily, right before the next non-trivia token or node, so that
/// expression nodes start and end with non-trivia tokens. It does not
/// recurse: open argument lists and compile-time expressions are kept on an
/// explicit stack.
struct GroupParser<'parse> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The offset of the text in the file, added to the ranges of
    /// diagnostic spans.
    offset: TextSize,
    /// The operators that the parser accepts.
    environment: &'parse OperatorEnvironment,
    /// The tokens of the group, including trivia.
    tokens: Vec<SyntaxToken>,
    /// The delimiters of the group matched by kind, which give the extent of
    /// each token-sequence literal and of each `{ … }`.
    delimiters: GroupMatch,
    /// The index of the next token that has not been added to the tree.
    position: usize,
    /// The index of the token after the contents that are being parsed: the
    /// end of the group, or the closing token of the unsafe block whose
    /// contents are being parsed.
    end: usize,
    /// The `}` that closes the contents being parsed, or `None` if the file
    /// ends before it (or a `` }` `` closes it, which the structural parser
    /// reported).
    closing: Option<SyntaxToken>,
    /// The kind of the contents being parsed.
    contents: Contents,
    /// The `comptime` keyword of the compile-time block whose body the group
    /// is, or the `init` keyword of the initialization whose body it is
    /// (decision 0026, §2), or `None` for a function body. The whole body of a block is a
    /// compile-time context (decision 0013, §1).
    block: Option<SyntaxToken>,
    /// The range of the type position whose tokens the group are, which is
    /// a compile-time context (decision 0020, §7), or `None` for a body.
    type_position: Option<TextRange>,
    /// The range of the `comptime` keyword (or type position) that starts
    /// the compile-time context of the unsafe block or splice whose contents
    /// are being parsed, if it is in one (see
    /// [`GroupParser::compile_time_context`]); `None` outside unsafe blocks
    /// and splices.
    enclosing: Option<TextRange>,
    /// The builder of the green tree, in which the group node is open.
    builder: &'parse mut GreenNodeBuilder<'static>,
    /// The diagnostics, to which the syntax errors of the group are added.
    diagnostics: &'parse mut Vec<Diagnostic>,
    /// Whether a problem in the group has been reported; only the first one
    /// is reported. Characters that the lexer reported (`Error` tokens) and
    /// the end of an unclosed body count as reported problems.
    reported: bool,
    /// The open argument lists and compile-time expressions of the contents
    /// being parsed, innermost last.
    frames: Vec<Frame>,
    /// The number of levels that the expressions and unsafe blocks around
    /// the contents being parsed add above them: zero outside unsafe
    /// blocks.
    base_levels: usize,
    /// The `comptime` keyword of the `comptime let` statement whose
    /// initializer is being parsed, which starts a compile-time context.
    statement: Option<SyntaxToken>,
    /// Whether a splice is an atom (see
    /// [`parse_with_splices`](crate::parse_with_splices)).
    splices: bool,
    /// The text of the whole file, if the import help of an inactive
    /// operator may suggest an edit in it (decision 0033, §11).
    source: Option<&'parse str>,
}

impl GroupParser<'_> {
    /// Parses the group: `body_contents = { statement } , [ expression ] ;`
    /// for a function body and `block_contents = { expr_stmt } ,
    /// [ expression ] ;` for a compile-time block (decision 0013, §1).
    fn group(mut self) -> usize {
        let height = if self.contents == Contents::Expansion {
            self.expansion()
        } else {
            self.contents()
        };
        self.add_trivia();
        height
    }

    /// Parses the output of a transformer as one expression, as if it stood
    /// in parentheses (decision 0034, §4), and returns the height of its
    /// tree: an empty output and tokens after the expression are reported
    /// (`E0021`, an unexpected token).
    fn expansion(&mut self) -> usize {
        let first = self.peek();
        self.add_trivia();
        let Some(height) = self.expression() else {
            self.report_expression_start(first.as_ref(), Position::Operand);
            self.skip_rest();
            return 0;
        };
        if let Some(token) = self.peek() {
            // An inactive operator is `E0024` under the insertion site's
            // operator set (decision 0034, §16).
            self.report_after_expression(&token, "the end of the expansion");
            self.skip_rest();
        }
        height
    }

    /// Reports the invisible group `group` where `expected` (a name, a
    /// path or a type) must stand (`E0021`, decision 0034, §3), labeled on
    /// the group's first token, with the note naming the operator whose
    /// operand the group holds.
    fn report_group(&mut self, group: ClosedGroup, expected: &str) {
        let symbol = self
            .tokens
            .get(group.open)
            .map(|token| token.text().to_owned())
            .unwrap_or_default();
        let first = self
            .tokens
            .iter()
            .skip(group.open + 1)
            .find(|token| !token.kind().is_trivia())
            .cloned();
        let Some(first) = first else {
            return;
        };
        let mut contents = String::new();
        let mut depth = 0_usize;
        for token in self.tokens.iter().skip(group.open) {
            match token.kind() {
                SyntaxKind::GroupOpen => depth += 1,
                SyntaxKind::GroupClose => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => contents.push_str(token.text()),
            }
        }
        let mut diagnostic = Diagnostic::error(format!(
            "expected {expected}, found {}",
            quote(contents.trim())
        ))
        .with_code(codes::UNEXPECTED_TOKEN);
        if !symbol.is_empty() {
            diagnostic = diagnostic.with_note(format!(
                "these tokens come from an operand of {}",
                quote(&symbol)
            ));
        }
        self.error(
            diagnostic,
            first.text_range(),
            format!("expected {expected}"),
        );
    }

    /// Parses the tokens of a type position as one expression, a name with
    /// calls and paths or an anonymous class (decision 0020, Grammar), and
    /// returns the height of its tree. The structural stage delimited the
    /// tokens and reported a missing `)` or name at their end.
    fn type_expression(mut self) -> usize {
        let height = self.expression().unwrap_or(0);
        self.skip_rest();
        height
    }

    /// Parses the contents being parsed (see [`GroupParser::contents`]) up
    /// to their [end](GroupParser::end) and returns the height of the
    /// highest expression tree among them, in nodes. After the first
    /// problem, the remaining tokens of the contents are skipped into one
    /// error node.
    fn contents(&mut self) -> usize {
        let mut height = 0;
        while let Some(first) = self.peek() {
            if self.at_statement() && self.contents == Contents::Body {
                self.statement();
                continue;
            }
            if self.at_statement() || first.kind() == SyntaxKind::LetKw {
                // A binding in a block, or a runtime `let`.
                self.report_binding(&first);
                self.skip_rest();
                break;
            }
            self.add_trivia();
            let start = self.builder.checkpoint();
            let Some(expression) = self.expression() else {
                self.report_expression_start(Some(&first), Position::Tail);
                self.skip_rest();
                break;
            };
            height = height.max(expression);
            match self.peek() {
                None => break,
                Some(token) if token.kind() == SyntaxKind::Semicolon => {
                    self.builder.start_node_at(start, raw(SyntaxKind::ExprStmt));
                    self.bump();
                    self.builder.finish_node();
                }
                Some(token) => {
                    self.report_after_expression(&token, "`;` or `}`");
                    self.skip_rest();
                    break;
                }
            }
        }
        height
    }

    /// Whether the next tokens start a statement: `comptime` followed by
    /// `let`.
    fn at_statement(&self) -> bool {
        self.peek_kind() == Some(SyntaxKind::ComptimeKw)
            && self.peek_second_kind() == Some(SyntaxKind::LetKw)
    }

    /// Reports a binding where none is allowed: `let` or `comptime let`
    /// (starting at `first`) in a compile-time block, or a runtime `let`.
    fn report_binding(&mut self, first: &SyntaxToken) {
        let range = if first.kind() == SyntaxKind::ComptimeKw {
            let end = self.non_trivia().nth(1).map_or_else(
                || first.text_range().end(),
                |token| token.text_range().end(),
            );
            TextRange::new(first.text_range().start(), end)
        } else {
            first.text_range()
        };
        let (diagnostic, label) = self.binding();
        self.error(diagnostic, range, label);
    }

    /// Parses a statement, `comptime let name = initializer;`; the next
    /// tokens are its `comptime` and `let`.
    ///
    /// If a part is not found and the next token is a later part, the part
    /// is missing and parsing continues with that token. Otherwise the
    /// statement ends before the unexpected token, without its remaining
    /// parts.
    fn statement(&mut self) {
        self.start_node(SyntaxKind::ComptimeLet);
        let keyword = self.peek();
        self.bump();
        self.bump();
        let mut parts = Part::ALL.iter().copied().peekable();
        while let Some(part) = parts.next() {
            let found = self.peek();
            if found
                .as_ref()
                .is_some_and(|token| part.accepts(token, self.splices, self.environment))
            {
                if part == Part::Initializer {
                    self.statement.clone_from(&keyword);
                    self.expression();
                    self.statement = None;
                } else {
                    self.bump();
                }
                continue;
            }
            self.report_missing_part(part, found.as_ref());
            let Some(token) = found else {
                break;
            };
            // Skip the missing parts up to the one that the token starts.
            while parts
                .next_if(|later| !later.accepts(&token, self.splices, self.environment))
                .is_some()
            {}
            if parts.peek().is_none() {
                break;
            }
        }
        self.builder.finish_node();
    }

    /// Parses an expression (decision 0032, Grammar):
    /// `expression = "comptime" , expression | operator_expr ;`, where an
    /// `operator_expr` is operands joined by infix operators and an operand
    /// is a prefix operator followed by an operand or a primary with its
    /// calls and paths. Returns the height of its tree, in nodes, or `None`
    /// without consuming anything if the next token cannot start an
    /// expression.
    ///
    /// Operators group by the algorithm of decision 0032, §14: an infix
    /// operator after a complete operand is compared with the innermost
    /// open frame and either binds into it (shift) or closes it (reduce).
    /// If the expression would be nested too deeply, or after operators
    /// that need parentheses, the rest of the contents is skipped, and the
    /// height is the depth limit, so that no expression around it can grow.
    fn expression(&mut self) -> Option<usize> {
        let mut step = Step::Start;
        loop {
            let next = match step {
                Step::Start => self.start_operand(),
                Step::Postfix {
                    start,
                    height,
                    path,
                    group,
                } => {
                    if self.peek_kind() == Some(SyntaxKind::LParen) {
                        self.open_call(start, height).map(Ok)
                    } else if path && self.peek_kind() == Some(SyntaxKind::ColonColon) {
                        // Decision 0034, §3: a group on the left of `::`
                        // holds a name, a path or a call.
                        if let Some(group) = group
                            && !matches!(
                                group.contents,
                                SyntaxKind::NameRef | SyntaxKind::Path | SyntaxKind::Call
                            )
                        {
                            self.report_group(group, "a name or a path");
                            None
                        } else {
                            self.path_suffix(start, height).map(Ok)
                        }
                    } else if let Some(group) = group
                        && self.contents == Contents::Type
                        && self.frames.is_empty()
                        && !matches!(group.contents, SyntaxKind::NameRef | SyntaxKind::Path)
                    {
                        // Decision 0034, §3: a group in a type position
                        // holds one name or one path.
                        self.report_group(group, "a type");
                        None
                    } else {
                        Some(Ok(Step::Operand { start, height }))
                    }
                }
                Step::Operand { start, height } => self.after_operand(start, height),
                Step::Complete { height } => Some(self.complete(height)),
                Step::AfterArgument => match self.after_argument() {
                    Some(step) => Some(Ok(step)),
                    // The group ended inside an argument list.
                    None => return Some(0),
                },
            };
            step = match next {
                Some(Ok(step)) => step,
                Some(Err(Stop::NoExpression)) => return None,
                Some(Err(Stop::Ended)) => return Some(0),
                Some(Err(Stop::Done(height))) => return Some(height),
                None => {
                    // Too deep, or operators that need parentheses: skip
                    // the rest of the contents.
                    self.skip_rest();
                    self.close_all();
                    return Some(MAX_EXPRESSION_DEPTH);
                }
            };
        }
    }

    /// Parses the start of an operand ([`Step::Start`]) and returns the next
    /// step, `Err` if the expression ends, or `None` after a problem that
    /// skips the rest of the contents.
    fn start_operand(&mut self) -> Option<Result<Step, Stop>> {
        let in_operator = self.frames.last().is_some_and(Frame::is_operator);
        let kind = self.peek_kind();
        if kind == Some(SyntaxKind::ComptimeKw) && in_operator {
            // Decision 0032, §10: never the operand of an operator.
            if let Some(token) = self.peek() {
                let (diagnostic, label) = unexpected_token(&token, "an expression");
                self.error(
                    diagnostic
                        .with_help("put the `comptime` expression in parentheses: `(comptime …)`"),
                    token.text_range(),
                    label,
                );
            }
            return Some(Ok(Step::Complete { height: 0 }));
        }
        if kind == Some(SyntaxKind::ComptimeKw) {
            return self.open_comptime().map(Ok);
        }
        if kind == Some(SyntaxKind::UnsafeKw) {
            self.add_trivia();
            let start = self.builder.checkpoint();
            // A primary (decision 0032, Grammar): calls may follow it, but
            // no path (decision 0020, §8).
            return self.unsafe_block().map(|height| {
                Ok(Step::Postfix {
                    start,
                    height,
                    path: false,
                    group: None,
                })
            });
        }
        if kind == Some(SyntaxKind::ClassKw) {
            self.add_trivia();
            let start = self.builder.checkpoint();
            return self.class_expr().map(|height| {
                Ok(Step::Postfix {
                    start,
                    height,
                    path: false,
                    group: None,
                })
            });
        }
        if kind == Some(SyntaxKind::LParen) {
            return self.open_paren().map(Ok);
        }
        if kind == Some(SyntaxKind::GroupOpen) {
            return self.open_group().map(Ok);
        }
        if let Some(token) = self.peek()
            && let Some(operator) = self.environment.prefix(token.text())
            && token.kind() == SyntaxKind::Punct
        {
            return self.open_prefix(token, operator).map(Ok);
        }
        if let Some((start, height, path)) = self.atom() {
            return Some(Ok(Step::Postfix {
                start,
                height,
                path,
                group: None,
            }));
        }
        let found = self.peek();
        Some(match self.frames.last() {
            None => Err(Stop::NoExpression),
            Some(Frame::Arguments { .. }) => {
                self.report_expression_start(found.as_ref(), Position::Argument);
                self.skip_argument();
                Ok(Step::AfterArgument)
            }
            Some(Frame::Comptime { .. }) => {
                // The operand is missing.
                self.report_expression_start(found.as_ref(), Position::Operand);
                self.close_comptime().ok_or(Stop::Ended)
            }
            Some(Frame::Paren { .. }) => {
                self.report_expression_start(found.as_ref(), Position::Paren);
                self.skip_paren_contents();
                Ok(Step::Complete { height: 0 })
            }
            Some(Frame::Group { .. }) => {
                // An operator that is not active at the insertion site is
                // `E0024`, such as the `-` of a spliced negative value
                // (decision 0035, §12).
                match found.as_ref().filter(|token| is_operator_run(token)) {
                    Some(token) => {
                        self.report_expression_start(Some(token), Position::Operand);
                        self.skip_group_contents();
                    }
                    None => self.report_group_contents(),
                }
                Ok(Step::Complete { height: 0 })
            }
            Some(Frame::Infix { .. } | Frame::Prefix { .. }) => {
                // The operand is missing; the frames around it handle the
                // token found.
                self.report_expression_start(found.as_ref(), Position::Operand);
                Ok(Step::Complete { height: 0 })
            }
        })
    }

    /// Continues after a complete operand at `start` whose tree has the
    /// height `height` ([`Step::Operand`]): if an active infix operator
    /// follows, compares it with the open frames, closing those that bind
    /// tighter, and opens its frame (decision 0032, §14). Returns the next
    /// step, or `None` after reporting operators that need parentheses or
    /// that the expression would be nested too deeply.
    fn after_operand(&mut self, start: Checkpoint, height: usize) -> Option<Result<Step, Stop>> {
        let Some(token) = self
            .peek()
            .filter(|token| token.kind() == SyntaxKind::Punct)
        else {
            return Some(Ok(Step::Complete { height }));
        };
        let Some(operator) = self.environment.infix(token.text()) else {
            // Not an infix operator here: the frames around the expression
            // report the token.
            return Some(Ok(Step::Complete { height }));
        };
        let (mut start, mut height) = (start, height);
        loop {
            let reduce = match self.frames.last() {
                Some(Frame::Infix {
                    token: earlier,
                    operator: frame,
                    ..
                }) => {
                    let order = self.environment.compare(operator.group(), frame.group());
                    match (order, operator.associativity(), frame.associativity()) {
                        (GroupOrder::Greater, ..)
                        | (GroupOrder::Equal, Associativity::Right, Associativity::Right) => false,
                        (GroupOrder::Less, ..)
                        | (GroupOrder::Equal, Associativity::Left, Associativity::Left) => true,
                        _ => {
                            let note = self.infix_note(earlier, *frame, &token, operator);
                            let silent = self.environment.is_error_group(operator.group())
                                || self.environment.is_error_group(frame.group());
                            let earlier = earlier.clone();
                            self.report_parentheses(&earlier, &token, note, silent);
                            return None;
                        }
                    }
                }
                Some(Frame::Prefix {
                    token: earlier,
                    operator: frame,
                    ..
                }) => match self.environment.compare(operator.group(), frame.group()) {
                    GroupOrder::Greater => false,
                    GroupOrder::Less => true,
                    order @ (GroupOrder::Equal | GroupOrder::Unrelated) => {
                        let note = self.prefix_note(earlier, *frame, &token, operator, order);
                        let silent = self.environment.is_error_group(operator.group())
                            || self.environment.is_error_group(frame.group());
                        let earlier = earlier.clone();
                        self.report_parentheses(&earlier, &token, note, silent);
                        return None;
                    }
                },
                _ => false,
            };
            if !reduce {
                break;
            }
            match self.frames.pop() {
                Some(Frame::Infix {
                    start: frame_start,
                    height: left,
                    ..
                }) => {
                    self.builder.finish_node();
                    start = frame_start;
                    height = left.max(height) + 1;
                }
                Some(Frame::Prefix {
                    start: frame_start, ..
                }) => {
                    self.builder.finish_node();
                    start = frame_start;
                    height += 1;
                }
                _ => break,
            }
        }
        // Shift: the operator takes the operand as its left operand.
        if height + 1 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&token);
            return None;
        }
        self.builder
            .start_node_at(start, raw(SyntaxKind::InfixExpr));
        self.bump();
        self.frames.push(Frame::Infix {
            start,
            token,
            operator,
            height,
        });
        Some(Ok(Step::Start))
    }

    /// Hands a complete expression whose tree has the height `height` to
    /// the innermost open frame ([`Step::Complete`]): closes an operator
    /// application or a compile-time expression and continues with the
    /// frame around it, closes the parentheses, or continues the argument
    /// list.
    fn complete(&mut self, height: usize) -> Result<Step, Stop> {
        match self.frames.last_mut() {
            None => Err(Stop::Done(height)),
            Some(Frame::Arguments { height: frame, .. }) => {
                *frame = (*frame).max(height + 2);
                Ok(Step::AfterArgument)
            }
            Some(Frame::Comptime { .. }) => self.close_comptime_after(height).ok_or(Stop::Ended),
            Some(Frame::Infix { height: left, .. }) => {
                let left = *left;
                self.frames.pop();
                self.builder.finish_node();
                Ok(Step::Complete {
                    height: left.max(height) + 1,
                })
            }
            Some(Frame::Prefix { .. }) => {
                self.frames.pop();
                self.builder.finish_node();
                Ok(Step::Complete { height: height + 1 })
            }
            Some(Frame::Paren { start }) => {
                let start = *start;
                Ok(self.close_paren(start, height))
            }
            Some(Frame::Group { start, open }) => {
                let (start, open) = (*start, *open);
                Ok(self.close_group(start, open))
            }
        }
    }

    /// Parses an atom, an integer literal, a name (also a bound name in
    /// injected tokens, decision 0035, §6), the unit literal or a
    /// token-sequence literal, and in the parse mode with splices a splice or
    /// a marked path,
    /// and returns its position, the height of its tree and whether a `::`
    /// may follow it (only after a name or a splice, decision 0020, §8), or
    /// returns `None` without consuming anything if the next token is not
    /// an atom.
    fn atom(&mut self) -> Option<(Checkpoint, usize, bool)> {
        let token = self.peek()?.kind();
        if self.splices && token == SyntaxKind::SpliceOpen {
            self.add_trivia();
            let start = self.builder.checkpoint();
            let height = self.splice(self.end);
            return Some((start, height, true));
        }
        if self.at_marked_path() {
            // In the parse mode with splices, a marked path is a unit where
            // a name may stand (decision 0035, §8); the paths on it follow
            // as suffixes.
            self.add_trivia();
            let start = self.builder.checkpoint();
            self.builder.start_node(raw(SyntaxKind::MarkedPath));
            self.add_raw();
            self.add_raw();
            self.builder.finish_node();
            return Some((start, 1, true));
        }
        let kind = if token == SyntaxKind::IntLiteral {
            SyntaxKind::Literal
        } else if matches!(token, SyntaxKind::Ident | SyntaxKind::BoundName) {
            SyntaxKind::NameRef
        } else if token == SyntaxKind::UnitKw {
            SyntaxKind::UnitLiteral
        } else if token == SyntaxKind::TokensOpen {
            SyntaxKind::TokenSequence
        } else {
            return None;
        };
        self.add_trivia();
        let start = self.builder.checkpoint();
        self.builder.start_node(raw(kind));
        let height = if kind == SyntaxKind::TokenSequence {
            self.literal_contents(true)
        } else {
            self.bump();
            1
        };
        self.builder.finish_node();
        Some((start, height, kind == SyntaxKind::NameRef))
    }

    /// Whether the next tokens are, in the parse mode with splices, a marked
    /// path: `#` directly followed by a name (decision 0035, §8).
    fn at_marked_path(&self) -> bool {
        if !self.splices {
            return false;
        }
        let Some(index) = (self.position..self.end).find(|&index| {
            self.tokens
                .get(index)
                .is_some_and(|token| !token.kind().is_trivia())
        }) else {
            return false;
        };
        self.tokens.get(index).is_some_and(is_marker)
            && index + 1 < self.end
            && self
                .tokens
                .get(index + 1)
                .is_some_and(|token| token.kind() == SyntaxKind::Ident)
    }

    /// Parses an anonymous class expression, `class_expr = "class" ,
    /// class_body ;` (decision 0020, Grammar); the next token is its
    /// `class`. Returns the height of its tree, in nodes, or `None` after
    /// reporting a named class, which is only declared at the top level
    /// (decision 0020, §1), or that it would be nested too deeply.
    ///
    /// The members are parsed with the member rules of decision 0020, §2:
    /// the structural parser and this stage run on the tokens between the
    /// braces, and the class counts as one level of the depth limit. A
    /// compile-time block among them is not supported yet (decision 0022,
    /// §2). Without a `{` after `class`, the class consists of the keyword
    /// alone, and the token found is reported.
    fn class_expr(&mut self) -> Option<usize> {
        let keyword = self.peek()?;
        let name = self
            .non_trivia()
            .nth(1)
            .filter(|token| token.kind() == SyntaxKind::Ident);
        if let Some(name) = name {
            self.error(
                Diagnostic::error("classes are only declared at the top level")
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_help("declare the class among the declarations of the file"),
                name.text_range(),
                "a class declared outside the top level".to_owned(),
            );
            return None;
        }
        if 1 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&keyword);
            return None;
        }
        self.start_node(SyntaxKind::ClassExpr);
        self.bump();
        let open = self
            .peek()
            .filter(|token| token.kind() == SyntaxKind::LBrace);
        let Some(open) = open else {
            self.report_missing_brace("an anonymous class is written `class { … }`");
            self.builder.finish_node();
            return Some(1);
        };
        self.start_node(SyntaxKind::ClassBody);
        let index = self.index_of(&open);
        self.bump();
        let extent = index.and_then(|index| self.delimiters.brace(index));
        let closed = extent.is_some_and(|extent| extent.closed);
        let end = extent.map_or(self.end, |extent| extent.end.min(self.end));
        // An unclosed `{` was reported by the structural parser; the members
        // end with their last non-trivia token.
        let end = if closed {
            end
        } else {
            self.last_non_trivia(end)
        };
        if !closed {
            self.reported = true;
        }
        let members = self
            .tokens
            .get(self.position..end)
            .unwrap_or_default()
            .to_vec();
        let levels = self.open_levels() + 1;
        let height = self.class_members(&members, levels);
        if closed {
            self.bump();
        }
        self.builder.finish_node();
        self.builder.finish_node();
        Some(height + 1)
    }

    /// Parses `members`, the tokens between the braces of an anonymous
    /// class, with the member rules (decision 0020, §2) and the operators of
    /// the environment, `levels` levels below the expressions around the
    /// class; adds their nodes to the open node and their diagnostics to
    /// those of the group, and returns the height of the highest expression
    /// tree among them.
    fn class_members(&mut self, members: &[SyntaxToken], levels: usize) -> usize {
        let Some(first) = members.first() else {
            return 0;
        };
        let start = first.text_range().start();
        let text: String = members.iter().map(SyntaxToken::text).collect();
        let tokens = members
            .iter()
            .map(|token| {
                let range = token.text_range();
                Token::new(token.kind(), range.checked_sub(start).unwrap_or(range))
            })
            .collect();
        let lexed = Lexed::from_tokens(&text, tokens);
        let offset = self.offset + start;
        let count = members.len();
        let members = structure(
            self.file,
            offset,
            &lexed,
            Level::Class { anonymous: true },
            self.splices,
            Tokens::Written,
        );
        let (parse, height) =
            parse_expressions_at(&members, self.environment, levels, self.splices, false);
        let root = parse.syntax();
        for event in root.preorder_with_tokens() {
            match event {
                WalkEvent::Enter(NodeOrToken::Node(node)) if node != root => {
                    self.builder.start_node(raw(node.kind()));
                }
                WalkEvent::Leave(NodeOrToken::Node(node)) if node != root => {
                    self.builder.finish_node();
                }
                WalkEvent::Enter(NodeOrToken::Token(token)) => {
                    self.builder.token(raw(token.kind()), token.text());
                }
                WalkEvent::Enter(NodeOrToken::Node(_))
                | WalkEvent::Leave(NodeOrToken::Node(_) | NodeOrToken::Token(_)) => {}
            }
        }
        self.diagnostics.extend(parse.diagnostics().iter().cloned());
        self.position += count;
        height
    }

    /// The index after the last non-trivia token of the contents before
    /// `end`, or the current position if there is none.
    fn last_non_trivia(&self, end: usize) -> usize {
        self.tokens
            .get(self.position..end)
            .unwrap_or_default()
            .iter()
            .rposition(|token| !token.kind().is_trivia())
            .map_or(self.position, |last| self.position + last + 1)
    }

    /// Parses an unsafe block, `unsafe_block = "unsafe" , "{" ,
    /// unsafe_contents , "}" ;` (decision 0017, §5); the next token is its
    /// `unsafe`. Returns the height of its tree, in nodes, or `None` after
    /// reporting that it would be nested too deeply.
    ///
    /// The contents are parsed like a body, with the frames of the
    /// surrounding expression set aside; the block counts as one level of
    /// the depth limit. Without a `{` after `unsafe`, the block consists of
    /// the keyword alone, and the token found is reported.
    fn unsafe_block(&mut self) -> Option<usize> {
        let keyword = self.peek()?;
        if 1 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&keyword);
            return None;
        }
        self.start_node(SyntaxKind::UnsafeBlock);
        self.bump();
        let open = self
            .peek()
            .filter(|token| token.kind() == SyntaxKind::LBrace);
        let Some(open) = open else {
            self.report_missing_brace("an unsafe block is written `unsafe { … }`");
            self.builder.finish_node();
            return Some(1);
        };
        self.start_node(SyntaxKind::Block);
        let index = self.index_of(&open);
        self.bump();
        let extent = index.and_then(|index| self.delimiters.brace(index));
        let end = extent.map_or(self.end, |extent| extent.end);
        let closing = extent
            .filter(|extent| extent.closed)
            .and_then(|extent| self.tokens.get(extent.end))
            .filter(|token| token.kind() == SyntaxKind::RBrace)
            .cloned();
        let context = self.compile_time_context();
        let levels = self.open_levels() + 1;
        let outer = Outer {
            end: std::mem::replace(&mut self.end, end),
            closing: std::mem::replace(&mut self.closing, closing),
            contents: std::mem::replace(&mut self.contents, Contents::Unsafe),
            enclosing: std::mem::replace(&mut self.enclosing, context),
            base_levels: std::mem::replace(&mut self.base_levels, levels),
            frames: std::mem::take(&mut self.frames),
        };
        // The group starts right after `{` and owns all trivia inside the
        // braces, so do not add pending trivia before starting it.
        self.builder.start_node(raw(SyntaxKind::TokenGroup));
        let height = self.contents();
        self.add_trivia();
        self.builder.finish_node();
        self.end = outer.end;
        self.closing = outer.closing;
        self.contents = outer.contents;
        self.enclosing = outer.enclosing;
        self.base_levels = outer.base_levels;
        self.frames = outer.frames;
        if extent.is_some_and(|extent| extent.closed) {
            // The `}`, or a `` }` `` that the structural parser reported.
            self.bump();
        }
        self.builder.finish_node();
        self.builder.finish_node();
        Some(height + 1)
    }

    /// Reports the token after an `unsafe` or a `class` that is not `{`, or
    /// the end of the contents being parsed, with the help `help`.
    fn report_missing_brace(&mut self, help: &str) {
        let Some(token) = self.peek() else {
            self.report_end_with_help("expected `{`", Some(help));
            return;
        };
        if token.kind() == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
            return;
        }
        let help = if token.kind() == SyntaxKind::ExternKw {
            "extern functions are declared among the declarations of the file"
        } else {
            help
        };
        if let Some(parts) = misplaced(&token) {
            self.error_with(parts, token.text_range());
            return;
        }
        let (diagnostic, label) = unexpected_token(&token, "`{`");
        self.error(diagnostic.with_help(help), token.text_range(), label);
    }

    /// The index of `token`, a token of the contents being parsed, among the
    /// tokens of the group.
    fn index_of(&self, token: &SyntaxToken) -> Option<usize> {
        self.tokens
            .get(self.position..self.end)?
            .iter()
            .position(|candidate| candidate == token)
            .map(|offset| self.position + offset)
    }

    /// Adds the tokens of the token-sequence literal whose `` `{ `` is the
    /// next token: every token up to the matching `` }` ``, or, if the
    /// literal is unclosed, up to its last non-trivia token (decision 0016,
    /// §1), and returns the height of its tree. An unclosed literal was
    /// reported by the structural parser and counts as the group's first
    /// problem.
    ///
    /// The contents stay unparsed tokens, except for the splices of the
    /// literal (decision 0021, §4), which are parsed if `splices` is set
    /// (see [`GroupParser::splice`]); a nested literal is added as one unit
    /// with its splices. A literal that is skipped as a unit is added with
    /// `splices` unset: its splices belong to the unit (decision 0021, §4).
    fn literal_contents(&mut self, splices: bool) -> usize {
        let extent = self.delimiters.literal(self.position);
        let end = extent.map_or(self.tokens.len(), |extent| extent.end);
        let closed = extent.is_some_and(|extent| extent.closed);
        if !closed {
            self.reported = true;
        }
        let last = self.last_non_trivia(end);
        // The contents end before the `` }` `` of a closed literal.
        let contents_end = if closed { last.saturating_sub(1) } else { last };
        let mut height = 1;
        self.add_raw();
        while self.position < contents_end {
            let kind = self.tokens.get(self.position).map(SyntaxToken::kind);
            if kind == Some(SyntaxKind::TokensOpen) {
                // A nested literal is a unit: its splices and marked paths
                // belong to it (decision 0021, §4; decision 0035, §2).
                let nested = self
                    .delimiters
                    .literal(self.position)
                    .map_or(contents_end, |extent| extent.end.min(contents_end));
                while self.position < nested {
                    self.add_raw();
                }
            } else if splices && kind == Some(SyntaxKind::SpliceOpen) {
                height = height.max(self.splice(contents_end));
            } else if splices && self.tokens.get(self.position).is_some_and(is_marker) {
                self.marked_path(contents_end);
            } else {
                self.add_raw();
            }
        }
        while self.position < last {
            self.add_raw();
        }
        height
    }

    /// Parses the marked path whose `#` is the next token, in the contents
    /// of a literal that end at the token index `stop` (decision 0035, §2):
    /// `marked_path = "#" , IDENT , { "::" , IDENT } ;`, without trivia
    /// between `#` and the first name, but with trivia allowed around each
    /// `::`. It is a [`SyntaxKind::MarkedPath`] node of the literal.
    ///
    /// Anything else after `#` is reported, and `#` stays a token of the
    /// literal: whitespace or a comment (`E0021`, labeled on the trivia), an
    /// operator run (`E0023`, labeled on `#` and the run), and any other
    /// token, also the end of the contents (`E0021`, labeled on that token,
    /// or on `#` at the end).
    fn marked_path(&mut self, stop: usize) {
        let Some(marker) = self.tokens.get(self.position).cloned() else {
            return;
        };
        // Only trivia before the end of the contents counts as the end.
        let at_end = (self.position + 1..stop).all(|index| {
            self.tokens
                .get(index)
                .is_none_or(|token| token.kind().is_trivia())
        });
        let next = self
            .tokens
            .get(self.position + 1)
            .filter(|_| !at_end)
            .cloned();
        match next {
            Some(name) if name.kind() == SyntaxKind::Ident => {
                self.builder.start_node(raw(SyntaxKind::MarkedPath));
                self.add_raw();
                self.add_raw();
                while let Some(last) = self.next_segment(stop) {
                    while self.position <= last {
                        self.add_raw();
                    }
                }
                self.builder.finish_node();
                return;
            }
            Some(trivia) if trivia.kind().is_trivia() => {
                let what = if trivia.kind() == SyntaxKind::Whitespace {
                    "whitespace"
                } else {
                    "comment"
                };
                self.error(
                    Diagnostic::error(format!("unexpected {what} after `#`"))
                        .with_code(codes::UNEXPECTED_TOKEN)
                        .with_help("write the name directly after `#`"),
                    trivia.text_range(),
                    format!("no {what} allowed here"),
                );
            }
            Some(run) if is_run(&run) => {
                let range = TextRange::new(marker.text_range().start(), run.text_range().end());
                self.error_with(
                    not_supported_yet(Diagnostic::error(
                        "binding an operator is not supported yet",
                    )),
                    range,
                );
            }
            Some(found) => {
                self.error(
                    Diagnostic::error(format!(
                        "expected a name after `#`, found {}",
                        describe_token(found.kind(), found.text())
                    ))
                    .with_code(codes::UNEXPECTED_TOKEN),
                    found.text_range(),
                    "expected a name".to_owned(),
                );
            }
            None => {
                let found = self.tokens.get(stop).map_or_else(
                    || "end of file".to_owned(),
                    |token| describe_token(token.kind(), token.text()),
                );
                self.error(
                    Diagnostic::error(format!("expected a name after `#`, found {found}"))
                        .with_code(codes::UNEXPECTED_TOKEN),
                    marker.text_range(),
                    "expected a name after it".to_owned(),
                );
            }
        }
        self.add_raw();
    }

    /// The index of the last token of the next segment `:: IDENT` of a
    /// marked path, with trivia around the `::`, if the tokens before the
    /// token index `stop` from the current position continue the path.
    fn next_segment(&self, stop: usize) -> Option<usize> {
        let non_trivia = |from: usize| {
            (from..stop).find(|&index| {
                self.tokens
                    .get(index)
                    .is_some_and(|token| !token.kind().is_trivia())
            })
        };
        let separator = non_trivia(self.position)?;
        if self.tokens.get(separator)?.kind() != SyntaxKind::ColonColon {
            return None;
        }
        let name = non_trivia(separator + 1)?;
        (self.tokens.get(name)?.kind() == SyntaxKind::Ident).then_some(name)
    }

    /// Parses the splice whose `$(` is the next token, in the contents of a
    /// literal that end at the token index `stop` (decision 0021, §4), and
    /// returns the height of the literal's tree with it.
    ///
    /// The splice runs to the `)` that matches its `$(`, counting `(`, `$(`
    /// and `)` and skipping literals as units. Its tokens are parsed as one
    /// expression, in the compile-time context of the literal; the splice
    /// and the literal count as two levels of the depth limit. If `stop`
    /// comes first, the splice is unclosed: it is reported and ends with its
    /// last non-trivia token.
    fn splice(&mut self, stop: usize) -> usize {
        let Some(open) = self.tokens.get(self.position).cloned() else {
            return 1;
        };
        let close = self.splice_close(stop);
        if 3 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&open);
            let until = close.map_or(stop, |close| close + 1);
            while self.position < until {
                self.add_raw();
            }
            return 1;
        }
        self.builder.start_node(raw(SyntaxKind::Splice));
        let height = self.splice_contents(stop);
        self.builder.finish_node();
        height
    }

    /// Parses the tokens of the splice whose `$(` is the next token into
    /// the open [`SyntaxKind::Splice`] node, as [`GroupParser::splice`]
    /// describes, and returns the height of the literal's tree with it.
    fn splice_contents(&mut self, stop: usize) -> usize {
        let Some(open) = self.tokens.get(self.position).cloned() else {
            return 1;
        };
        let close = self.splice_close(stop);
        self.add_raw();
        let inner_end = close.unwrap_or_else(|| self.last_non_trivia(stop));
        let closing = close.and_then(|close| self.tokens.get(close)).cloned();
        let context = self.compile_time_context();
        let levels = self.open_levels() + 2;
        let outer = Outer {
            end: std::mem::replace(&mut self.end, inner_end),
            closing: std::mem::replace(&mut self.closing, closing),
            contents: self.contents,
            enclosing: std::mem::replace(&mut self.enclosing, context),
            base_levels: std::mem::replace(&mut self.base_levels, levels),
            frames: std::mem::take(&mut self.frames),
        };
        let height = if let Some(height) = self.expression() {
            if let Some(token) = self.peek() {
                self.report_after_expression(&token, "`)`");
                self.skip_rest();
            }
            height
        } else {
            let found = self.peek();
            self.report_expression_start(found.as_ref(), Position::Splice);
            self.skip_rest();
            0
        };
        self.end = outer.end;
        self.closing = outer.closing;
        self.enclosing = outer.enclosing;
        self.base_levels = outer.base_levels;
        self.frames = outer.frames;
        if close.is_some() {
            self.bump();
        }
        if close.is_none() {
            self.diagnostics.push(
                Diagnostic::error("unclosed `$(`")
                    .with_code(codes::UNCLOSED_DELIMITER)
                    .with_primary_label_message(
                        file_span(self.file, self.offset, open.text_range()),
                        "this splice is never closed",
                    )
                    .with_help("add `)` to close the splice"),
            );
            self.reported = true;
        }
        height + 2
    }

    /// The index of the `)` that closes the splice whose `$(` is the next
    /// token, or `None` if the token index `stop` comes first. `(` and `$(`
    /// open nested parentheses, and literals are skipped as units.
    fn splice_close(&self, stop: usize) -> Option<usize> {
        let mut depth = 0_usize;
        let mut index = self.position + 1;
        while index < stop {
            let kind = self.tokens.get(index).map(SyntaxToken::kind);
            if kind == Some(SyntaxKind::TokensOpen) {
                index = self
                    .delimiters
                    .literal(index)
                    .map_or(stop, |extent| extent.end);
                continue;
            }
            if matches!(kind, Some(SyntaxKind::LParen | SyntaxKind::SpliceOpen)) {
                depth += 1;
            } else if kind == Some(SyntaxKind::RParen) {
                if depth == 0 {
                    return Some(index);
                }
                depth -= 1;
            }
            index += 1;
        }
        None
    }

    /// Adds the token at the current position, trivia or not, to the open
    /// node.
    fn add_raw(&mut self) {
        if let Some(token) = self.tokens.get(self.position) {
            self.builder.token(raw(token.kind()), token.text());
            self.position += 1;
        }
    }

    /// Starts a compile-time expression; the next token is its `comptime`.
    /// Reports a `comptime` inside a compile-time context (decision 0009,
    /// §5), but parses it like any other. Returns the next step, or `None`
    /// after reporting that the expression would be nested too deeply.
    ///
    /// A `comptime let` inside an expression is not reported as nested: it
    /// is an unexpected token (decision 0009, §5), the `let` where the
    /// operand is expected.
    fn open_comptime(&mut self) -> Option<Step> {
        let keyword = self.peek()?;
        if self.peek_second_kind() != Some(SyntaxKind::LetKw)
            && let Some(outer) = self.compile_time_context()
        {
            self.error(
                Diagnostic::error("nested `comptime` is not allowed")
                    .with_code(codes::NESTED_COMPTIME)
                    .with_secondary_label(
                        file_span(self.file, self.offset, outer),
                        "compile-time context starts here",
                    ),
                keyword.text_range(),
                "already in a compile-time context".to_owned(),
            );
        }
        // The compile-time expression and at least one level for its
        // operand.
        if 2 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&keyword);
            return None;
        }
        self.start_node(SyntaxKind::ComptimeExpr);
        self.bump();
        self.frames.push(Frame::Comptime { keyword });
        Some(Step::Start)
    }

    /// Finishes the innermost open compile-time expression, whose operand
    /// is missing, and returns the step that completes it.
    fn close_comptime(&mut self) -> Option<Step> {
        self.close_comptime_after(0)
    }

    /// Finishes the innermost open compile-time expression after its
    /// operand, whose tree has the height `height` (0 if the operand is
    /// missing), and returns the step that completes it. No postfix
    /// operator applies to the compile-time expression: its operand already
    /// extends as far as possible.
    fn close_comptime_after(&mut self, height: usize) -> Option<Step> {
        let Some(Frame::Comptime { .. }) = self.frames.pop() else {
            return None;
        };
        self.builder.finish_node();
        Some(Step::Complete { height: height + 1 })
    }

    /// The range of the `comptime` keyword or type position that starts the
    /// compile-time context of the next token, if it is in one: the keyword
    /// of the compile-time block whose body is parsed, the type position
    /// whose tokens are parsed (decision 0020, §7), the context of the
    /// unsafe block or splice whose contents are parsed, the keyword of the
    /// `comptime let` whose initializer is being parsed, or of the outermost
    /// open compile-time expression.
    fn compile_time_context(&self) -> Option<TextRange> {
        self.block
            .as_ref()
            .map(SyntaxToken::text_range)
            .or(self.type_position)
            .or(self.enclosing)
            .or_else(|| self.statement.as_ref().map(SyntaxToken::text_range))
            .or_else(|| {
                self.frames.iter().find_map(|frame| match frame {
                    Frame::Comptime { keyword, .. } => Some(keyword.text_range()),
                    Frame::Arguments { .. }
                    | Frame::Paren { .. }
                    | Frame::Group { .. }
                    | Frame::Infix { .. }
                    | Frame::Prefix { .. } => None,
                })
            })
    }

    /// The number of levels that the open frames and the surrounding
    /// expressions and unsafe blocks add above the next expression. Inside
    /// an invisible group, only the group and the frames inside it count:
    /// its contents start a fresh count (decision 0034, §3).
    fn open_levels(&self) -> usize {
        let inner = self
            .frames
            .iter()
            .rposition(|frame| matches!(frame, Frame::Group { .. }));
        match inner {
            Some(group) => self
                .frames
                .iter()
                .skip(group)
                .map(Frame::levels)
                .sum::<usize>(),
            None => self.base_levels + self.frames.iter().map(Frame::levels).sum::<usize>(),
        }
    }

    /// Opens an invisible group; the next token is its
    /// [`SyntaxKind::GroupOpen`] (decision 0034, §3). The group counts as
    /// one level, and its contents start a fresh count. Returns the next
    /// step, or `None` after reporting that the expression would be nested
    /// too deeply.
    fn open_group(&mut self) -> Option<Step> {
        let open = self.peek()?;
        if 1 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&open);
            return None;
        }
        self.add_trivia();
        let index = self.position;
        let start = self.builder.checkpoint();
        self.builder.start_node(raw(SyntaxKind::OperandGroup));
        self.bump();
        self.frames.push(Frame::Group { start, open: index });
        Some(Step::Start)
    }

    /// Closes the innermost open invisible group, which starts at `start`
    /// and whose opening token has the index `open`, after its contents,
    /// and returns the step that applies calls and paths to it. Contents
    /// that are not one expression are an internal compiler error
    /// (`E0034`, decision 0034, §3): the tokens up to the group's end are
    /// skipped.
    fn close_group(&mut self, start: Checkpoint, open: usize) -> Step {
        match self.peek() {
            Some(token) if token.kind() == SyntaxKind::GroupClose => {}
            // An operator that is not active at the insertion site is
            // `E0024` (decision 0035, §12).
            Some(token) if is_operator_run(&token) => {
                self.report_after_expression(&token, "the end of the operand");
                self.skip_group_contents();
            }
            _ => self.report_group_contents(),
        }
        if self.peek_kind() == Some(SyntaxKind::GroupClose) {
            self.bump();
        }
        self.frames.pop();
        self.builder.finish_node();
        let contents = self.group_contents_kind(open);
        Step::Postfix {
            start,
            height: 1,
            path: true,
            group: Some(ClosedGroup { open, contents }),
        }
    }

    /// The kind of the node of the contents of the invisible group whose
    /// opening token has the index `open`, with inner groups removed, as
    /// the tokens show it: a name, a path, a call or something else.
    fn group_contents_kind(&self, open: usize) -> SyntaxKind {
        let mut tokens: Vec<&SyntaxToken> = Vec::new();
        let mut depth = 0_usize;
        for token in self.tokens.iter().skip(open) {
            match token.kind() {
                SyntaxKind::GroupOpen => depth += 1,
                SyntaxKind::GroupClose => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                kind if kind.is_trivia() => {}
                _ => tokens.push(token),
            }
        }
        let is_name = |token: &&SyntaxToken| {
            matches!(token.kind(), SyntaxKind::Ident | SyntaxKind::BoundName)
        };
        match tokens.as_slice() {
            [name] if is_name(name) => SyntaxKind::NameRef,
            [first, rest @ ..]
                if is_name(first)
                    && !rest.is_empty()
                    && rest.chunks(2).all(|pair| {
                        matches!(pair, [separator, name]
                            if separator.kind() == SyntaxKind::ColonColon
                                && name.kind() == SyntaxKind::Ident)
                    }) =>
            {
                SyntaxKind::Path
            }
            [.., last] if last.kind() == SyntaxKind::RParen => SyntaxKind::Call,
            _ => SyntaxKind::ErrorNode,
        }
    }

    /// Reports contents of an invisible group that are not one expression
    /// (`E0034`, an internal compiler error, decision 0034, §3) and skips
    /// the tokens up to the group's end into an error node.
    fn report_group_contents(&mut self) {
        if let Some(token) = self.peek() {
            self.error(
                Diagnostic::error(
                    "internal compiler error: the tokens of an operand do not form one expression",
                )
                .with_code(codes::INTERNAL_ERROR),
                token.text_range(),
                "not one expression".to_owned(),
            );
        }
        self.skip_group_contents();
    }

    /// Skips the tokens up to the end of the innermost invisible group into
    /// an error node.
    fn skip_group_contents(&mut self) {
        if self
            .peek_kind()
            .is_none_or(|kind| kind == SyntaxKind::GroupClose)
        {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        let mut depth = 0_usize;
        while let Some(kind) = self.peek_kind() {
            if depth == 0 && kind == SyntaxKind::GroupClose {
                break;
            }
            if kind == SyntaxKind::GroupOpen {
                depth += 1;
            } else if kind == SyntaxKind::GroupClose {
                depth = depth.saturating_sub(1);
            }
            self.bump();
        }
        self.builder.finish_node();
    }

    /// Opens a pair of parentheses; the next token is its `(` (decision
    /// 0032, §11). Returns the next step, or `None` after reporting that the
    /// expression would be nested too deeply.
    fn open_paren(&mut self) -> Option<Step> {
        let open = self.peek()?;
        // The parentheses and at least one level for their contents.
        if 2 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&open);
            return None;
        }
        self.add_trivia();
        let start = self.builder.checkpoint();
        self.builder.start_node(raw(SyntaxKind::ParenExpr));
        self.bump();
        self.frames.push(Frame::Paren { start });
        Some(Step::Start)
    }

    /// Closes the innermost open parentheses, which start at `start`, after
    /// their contents, whose tree has the height `height`, and returns the
    /// step that applies calls to them. A token other than `)` is reported:
    /// a `,` as a tuple (`E0023`), anything else as an unexpected token;
    /// the tokens up to the matching `)` are then skipped.
    fn close_paren(&mut self, start: Checkpoint, height: usize) -> Step {
        match self.peek() {
            Some(token) if token.kind() == SyntaxKind::RParen => {}
            Some(token) if token.kind() == SyntaxKind::Comma => {
                self.error_with(
                    not_supported_yet(Diagnostic::error("tuples are not supported yet")),
                    token.text_range(),
                );
                self.skip_paren_contents();
            }
            Some(token) => {
                self.report_after_expression(&token, "`)`");
                self.skip_paren_contents();
            }
            None => self.report_end("expected `)`"),
        }
        if self.peek_kind() == Some(SyntaxKind::RParen) {
            self.bump();
        }
        self.frames.pop();
        self.builder.finish_node();
        // No path follows parentheses (decision 0032, §11).
        Step::Postfix {
            start,
            height: height + 1,
            path: false,
            group: None,
        }
    }

    /// Skips the tokens of erroneous contents of parentheses into an error
    /// node: the tokens up to the `)` that closes them, or to the end of
    /// the contents being parsed. Nested parentheses, braces and literals
    /// are skipped as units.
    fn skip_paren_contents(&mut self) {
        if self
            .peek_kind()
            .is_none_or(|kind| kind == SyntaxKind::RParen)
        {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        let (mut parens, mut braces) = (0_usize, 0_usize);
        while let Some(kind) = self.peek_kind() {
            if parens == 0 && braces == 0 && kind == SyntaxKind::RParen {
                break;
            }
            if matches!(kind, SyntaxKind::LParen | SyntaxKind::SpliceOpen) {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                parens = parens.saturating_sub(1);
            } else if kind == SyntaxKind::LBrace {
                braces += 1;
            } else if kind == SyntaxKind::RBrace {
                braces = braces.saturating_sub(1);
            } else if kind == SyntaxKind::TokensOpen {
                self.add_trivia();
                self.literal_contents(false);
                continue;
            }
            self.bump();
        }
        self.builder.finish_node();
    }

    /// Opens the prefix operator `token`, the next token, with its group
    /// `operator` (decision 0032, §9). Returns the next step, or `None` after
    /// reporting that the expression would be nested too deeply.
    fn open_prefix(&mut self, token: SyntaxToken, operator: PrefixOperator) -> Option<Step> {
        // The application and at least one level for its operand.
        if 2 + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&token);
            return None;
        }
        self.add_trivia();
        let start = self.builder.checkpoint();
        self.builder.start_node(raw(SyntaxKind::PrefixExpr));
        self.bump();
        self.frames.push(Frame::Prefix {
            start,
            token,
            operator,
        });
        Some(Step::Start)
    }

    /// Reports `E0079` (operators that need parentheses, decision 0032, §8,
    /// §9): the operator `later` cannot follow `earlier` without
    /// parentheses, for the reason `note`. With `silent`, an error group is
    /// involved (decision 0032, §7): nothing is reported, but the problem
    /// counts as the body's first.
    fn report_parentheses(
        &mut self,
        earlier: &SyntaxToken,
        later: &SyntaxToken,
        note: String,
        silent: bool,
    ) {
        if silent {
            self.reported = true;
            return;
        }
        self.error(
            Diagnostic::error(format!(
                "the operators {} and {} cannot be combined without parentheses",
                quote(earlier.text()),
                quote(later.text())
            ))
            .with_code(codes::OPERATORS_NEED_PARENTHESES)
            .with_secondary_label(
                file_span(self.file, self.offset, earlier.text_range()),
                "the earlier operator",
            )
            .with_note(note)
            .with_help("add parentheses around the operation that comes first"),
            later.text_range(),
            format!(
                "cannot follow {} without parentheses",
                quote(earlier.text())
            ),
        );
    }

    /// The note of `E0079` for the infix operator `later` after the infix
    /// operator `earlier`, whose groups are equal or unrelated.
    fn infix_note(
        &self,
        earlier: &SyntaxToken,
        earlier_operator: InfixOperator,
        later: &SyntaxToken,
        later_operator: InfixOperator,
    ) -> String {
        let (first, second) = (earlier.text(), later.text());
        if earlier_operator.group() != later_operator.group() {
            return format!(
                "{} is in group {} and {} in group {}, which have no declared relation",
                quote(first),
                self.group_label(earlier_operator.group()),
                quote(second),
                self.group_label(later_operator.group())
            );
        }
        let group = self.group_label(earlier_operator.group());
        if first == second {
            return format!("{} is non-associative", quote(first));
        }
        let none = [
            (first, earlier_operator.associativity()),
            (second, later_operator.associativity()),
        ]
        .into_iter()
        .find(|(_, associativity)| *associativity == Associativity::None);
        if let Some((symbol, _)) = none {
            return format!(
                "both are in group {group}, and {} is non-associative",
                quote(symbol)
            );
        }
        format!(
            "both are in group {group}, and {} is {} while {} is {}",
            quote(first),
            associativity_name(earlier_operator.associativity()),
            quote(second),
            associativity_name(later_operator.associativity())
        )
    }

    /// The note of `E0079` for the infix operator `later` after the operand
    /// of the prefix operator `earlier`, whose groups are related by
    /// `order`, `Equal` or `Unrelated`.
    fn prefix_note(
        &self,
        earlier: &SyntaxToken,
        earlier_operator: PrefixOperator,
        later: &SyntaxToken,
        later_operator: InfixOperator,
        order: GroupOrder,
    ) -> String {
        if order == GroupOrder::Equal {
            format!(
                "{} and {} are in the same group {}; a prefix operator has no associativity",
                quote(earlier.text()),
                quote(later.text()),
                self.group_label(earlier_operator.group())
            )
        } else {
            format!(
                "{} is in group {} and {} in group {}, which have no declared relation",
                quote(earlier.text()),
                self.group_label(earlier_operator.group()),
                quote(later.text()),
                self.group_label(later_operator.group())
            )
        }
    }

    /// The quoted printable name of `group`, for messages.
    fn group_label(&self, group: GroupId) -> String {
        quote(self.environment.group_name(group).unwrap_or("?"))
    }

    /// Applies a path suffix, `path_suffix = "::" , IDENT ;` (decision 0020,
    /// Grammar), to the expression at `start`, whose tree has the height
    /// `height`; the next token is the `::`. Returns the next step, or
    /// `None` after reporting that the expression would be nested too
    /// deeply. A missing name is reported, and the path ends after `::`.
    fn path_suffix(&mut self, start: Checkpoint, height: usize) -> Option<Step> {
        let separator = self.peek()?;
        let height = height + 1;
        if height + self.open_levels() > MAX_EXPRESSION_DEPTH {
            self.report_too_deep(&separator);
            return None;
        }
        self.builder.start_node_at(start, raw(SyntaxKind::Path));
        self.bump();
        match self.peek() {
            Some(name) if name.kind() == SyntaxKind::Ident => self.bump(),
            Some(open) if open.kind() == SyntaxKind::GroupOpen => {
                // Decision 0034, §3: a group of one name or one path
                // stands for its contents after `::`.
                self.add_trivia();
                let index = self.position;
                match self.group_contents_kind(index) {
                    SyntaxKind::NameRef => {
                        self.bump();
                        self.bump();
                        self.bump();
                    }
                    SyntaxKind::Path => {
                        self.bump();
                        self.bump();
                        while self.peek_kind() == Some(SyntaxKind::ColonColon) {
                            self.builder.finish_node();
                            self.builder.start_node_at(start, raw(SyntaxKind::Path));
                            self.bump();
                            self.bump();
                        }
                        self.bump();
                    }
                    contents => {
                        self.builder.finish_node();
                        self.report_group(
                            ClosedGroup {
                                open: index,
                                contents,
                            },
                            "a name",
                        );
                        return None;
                    }
                }
            }
            found => self.report_expected(found.as_ref(), "a name"),
        }
        self.builder.finish_node();
        Some(Step::Postfix {
            start,
            height,
            path: true,
            group: None,
        })
    }

    /// Starts a call of the expression at `start`, whose tree has the height
    /// `height`; the next token is the `(`. Returns the next step, or `None`
    /// after reporting that the expression would be nested too deeply.
    fn open_call(&mut self, start: Checkpoint, height: usize) -> Option<Step> {
        let empty = self.peek_second_kind() == Some(SyntaxKind::RParen);
        let height = height + 1;
        // Arguments are two levels below the call.
        let reserved = if empty { height } else { height.max(3) };
        if reserved + self.open_levels() > MAX_EXPRESSION_DEPTH {
            if let Some(paren) = self.peek() {
                self.report_too_deep(&paren);
            }
            return None;
        }
        self.builder.start_node_at(start, raw(SyntaxKind::Call));
        self.start_node(SyntaxKind::ArgumentList);
        self.bump();
        if self.peek_kind() == Some(SyntaxKind::RParen) {
            self.bump();
            self.builder.finish_node();
            self.builder.finish_node();
            Some(Step::Postfix {
                start,
                height,
                path: true,
                group: None,
            })
        } else {
            self.frames.push(Frame::Arguments {
                start,
                height: reserved,
            });
            Some(Step::Start)
        }
    }

    /// Continues the innermost open argument list after an argument (or
    /// after skipped tokens in its place). Returns the next step, or `None`
    /// at the end of the group, where every open frame is closed.
    fn after_argument(&mut self) -> Option<Step> {
        let Some(token) = self.peek() else {
            self.report_end("expected `,` or `)`");
            self.close_all();
            return None;
        };
        let kind = token.kind();
        if kind == SyntaxKind::Comma {
            self.bump();
            if self.peek_kind() == Some(SyntaxKind::RParen) {
                // A trailing comma.
                self.bump();
                self.close_arguments()
            } else {
                Some(Step::Start)
            }
        } else if kind == SyntaxKind::RParen {
            self.bump();
            self.close_arguments()
        } else {
            self.report_after_expression(&token, "`,` or `)`");
            self.skip_argument();
            Some(Step::AfterArgument)
        }
    }

    /// Finishes the innermost open argument list and its call, whose `)` has
    /// been added, and returns the step that applies postfix operators to
    /// the call.
    fn close_arguments(&mut self) -> Option<Step> {
        let Some(Frame::Arguments { start, height }) = self.frames.pop() else {
            return None;
        };
        self.builder.finish_node();
        self.builder.finish_node();
        Some(Step::Postfix {
            start,
            height,
            path: true,
            group: None,
        })
    }

    /// Finishes every open frame: argument lists and calls, which lack
    /// their `)`, and compile-time expressions.
    fn close_all(&mut self) {
        while let Some(frame) = self.frames.pop() {
            for _ in 0..frame.levels() {
                self.builder.finish_node();
            }
        }
    }

    /// Skips the tokens of an erroneous argument into an error node: the
    /// tokens up to the next `,` or `)` outside parentheses and braces, or to
    /// the end of the group. A token-sequence literal is skipped as one
    /// unit; an unclosed one counts as a reported problem.
    fn skip_argument(&mut self) {
        let ends_argument =
            |kind: SyntaxKind| matches!(kind, SyntaxKind::Comma | SyntaxKind::RParen);
        if self.peek_kind().is_none_or(ends_argument) {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        let (mut parens, mut braces) = (0_usize, 0_usize);
        while let Some(kind) = self.peek_kind() {
            if parens == 0 && braces == 0 && ends_argument(kind) {
                break;
            }
            if matches!(kind, SyntaxKind::LParen | SyntaxKind::SpliceOpen) {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                parens = parens.saturating_sub(1);
            } else if kind == SyntaxKind::LBrace {
                braces += 1;
            } else if kind == SyntaxKind::RBrace {
                braces = braces.saturating_sub(1);
            } else if kind == SyntaxKind::TokensOpen {
                self.add_trivia();
                self.literal_contents(false);
                continue;
            }
            self.bump();
        }
        self.builder.finish_node();
    }

    /// Skips every remaining token of the group, except the trailing trivia,
    /// into an error node.
    fn skip_rest(&mut self) {
        if self.peek().is_none() {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        while self.peek().is_some() {
            self.bump();
        }
        self.builder.finish_node();
    }

    /// Reports that `found` (`None` for the end of the group) cannot start
    /// an expression where `position` expects one.
    fn report_expression_start(&mut self, found: Option<&SyntaxToken>, position: Position) {
        let expectation = position.expectation();
        let Some(token) = found else {
            self.report_end(&format!("expected {expectation}"));
            return;
        };
        let kind = token.kind();
        let (diagnostic, label) = if kind == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
            return;
        } else if let Some(parts) = misplaced(token) {
            parts
        } else if is_operator_run(token) && self.environment.is_known(token.text()) {
            // Decision 0033, §11: the failed import counts as the problem.
            self.reported = true;
            return;
        } else if is_operator_run(token) {
            self.inactive_operator(token, Fixity::Prefix)
        } else if matches!(kind, SyntaxKind::TrueKw | SyntaxKind::FalseKw) {
            // Decision 0033, §8: reserved, without a meaning yet.
            not_supported_yet(Diagnostic::error("Boolean values are not supported yet"))
        } else if kind == SyntaxKind::RParen && position == Position::Paren {
            // Decision 0032, §11: `()` is no expression.
            let (diagnostic, label) = unexpected_token(token, expectation);
            (diagnostic.with_help("the unit value is `unit`"), label)
        } else if kind == SyntaxKind::Semicolon && position == Position::Tail {
            // An empty statement (decision 0013, §2).
            let (diagnostic, label) = unexpected_token(token, position.expectation());
            (diagnostic.with_help("remove this `;`"), label)
        } else if kind == SyntaxKind::LetKw
            && !matches!(position, Position::Operand | Position::Splice)
            && self.contents != Contents::Type
        {
            self.binding()
        } else if kind == SyntaxKind::LBrace && position == Position::Operand {
            // Inside a compile-time block, the nested `comptime` has been
            // reported instead.
            not_supported_yet(
                Diagnostic::error("compile-time blocks in function bodies are not supported yet")
                    .with_help(
                        "use `comptime <expression>`, or move the block among the declarations",
                    ),
            )
        } else if kind == SyntaxKind::LBrace {
            not_supported_yet(Diagnostic::error("nested blocks are not supported yet"))
        } else {
            unexpected_token(token, expectation)
        };
        self.error(diagnostic, token.text_range(), label);
    }

    /// Reports the unexpected token `token` after a complete expression,
    /// where an operator or `expected` is expected.
    fn report_after_expression(&mut self, token: &SyntaxToken, expected: &str) {
        let kind = token.kind();
        let (diagnostic, label) = if kind == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
            return;
        } else if let Some(parts) = misplaced(token) {
            parts
        } else if is_operator_run(token) && self.environment.is_known(token.text()) {
            // Decision 0033, §11: the failed import counts as the problem.
            self.reported = true;
            return;
        } else if is_operator_run(token) {
            self.inactive_operator(token, Fixity::Infix)
        } else if let Some(help) = self.declaration_help(token) {
            // Decision 0032, §5: a declaration in a body.
            let (diagnostic, label) = unexpected_token(token, expected);
            (diagnostic.with_help(help), label)
        } else if kind == SyntaxKind::LetKw && self.contents != Contents::Type {
            self.binding()
        } else if kind == SyntaxKind::ColonColon {
            // Decision 0020, §8, and decision 0032, §11: the left side is
            // not a name, a call or a path.
            (
                Diagnostic::error("unexpected `::`")
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_help(
                        "the left side of `::` is a type name or a call that returns a type",
                    ),
                "not after a type name or a call".to_owned(),
            )
        } else if expected == "`;` or `}`" && starts_expression(kind) {
            // A second expression (or statement) without `;` before it.
            let (diagnostic, label) = unexpected_token(token, expected);
            (
                diagnostic.with_help("end the statement before it with `;`"),
                label,
            )
        } else {
            unexpected_token(token, expected)
        };
        self.error(diagnostic, token.text_range(), label);
    }

    /// The diagnostic and its label text for the run `token` where an
    /// operator of `fixity` is expected but `token` is none (`E0024`,
    /// decision 0032, §3): an operator of the other fixity (``` `*` is not
    /// a prefix operator ```) or an unknown operator, with the help to add
    /// a space if the run splits into active operators.
    fn inactive_operator(&self, token: &SyntaxToken, fixity: Fixity) -> (Diagnostic, String) {
        let text = token.text();
        let other = match fixity {
            Fixity::Infix => Fixity::Prefix,
            Fixity::Prefix => Fixity::Infix,
        };
        let (message, label) = if self.environment.is_active(text, other) {
            (
                format!("{} is not {} operator", quote(text), article(fixity)),
                format!("not {} operator here", article(fixity)),
            )
        } else {
            (
                format!("unknown operator {}", quote(text)),
                "not an active operator here".to_owned(),
            )
        };
        let mut diagnostic = Diagnostic::error(message).with_code(codes::INACTIVE_OPERATOR);
        if let Some(pieces) = self.environment.split(text, fixity) {
            diagnostic = diagnostic.with_help(format!(
                "add a space between the operators: {}",
                quote(&pieces.join(" "))
            ));
        }
        (self.with_import_help(diagnostic, text, fixity), label)
    }

    /// `diagnostic`, an `E0024` for the run `symbol` where an operator of
    /// `fixity` is expected, with the import help (decision 0033, §11): the
    /// help to import it from the one module that exports it with that
    /// fixity, or a note that lists the modules that do; with one suggested
    /// edit per module that inserts the operator import into the file.
    fn with_import_help(&self, diagnostic: Diagnostic, symbol: &str, fixity: Fixity) -> Diagnostic {
        let modules = self.environment.exporters(symbol, fixity);
        let diagnostic = match modules {
            [] => return diagnostic,
            [module] => {
                diagnostic.with_help(format!("import it: `import {module}::operator {symbol};`"))
            }
            [init @ .., last] => {
                let init: Vec<String> = init.iter().map(|module| format!("`{module}`")).collect();
                diagnostic.with_note(format!("exported by {} and `{last}`", init.join(", ")))
            }
        };
        let Some(source) = self.source else {
            return diagnostic;
        };
        modules.iter().fold(diagnostic, |diagnostic, module| {
            let operator = format!("operator {symbol}");
            let path: Vec<&str> = module
                .split("::")
                .chain(std::iter::once(operator.as_str()))
                .collect();
            match crate::import_insertion(self.file, source, &path) {
                Some((offset, inserted)) => diagnostic.with_suggestion(Suggestion::new(
                    format!("import the operator {} from `{module}`", quote(symbol)),
                    Edit::new(
                        file_span(self.file, TextSize::new(0), TextRange::empty(offset)),
                        inserted,
                    ),
                )),
                None => diagnostic,
            }
        })
    }

    /// The help for the unexpected identifier `token` after an expression if
    /// it and the word before it are the shape of an operator or precedence
    /// declaration, which is only allowed at the top level of a file
    /// (decision 0032, §5).
    fn declaration_help(&self, token: &SyntaxToken) -> Option<&'static str> {
        if token.kind() != SyntaxKind::Ident {
            return None;
        }
        let previous = self
            .tokens
            .get(..self.position)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|token| !token.kind().is_trivia())
            .filter(|previous| previous.kind() == SyntaxKind::Ident)?;
        match previous.text() {
            "infix" | "prefix" | "postfix" if token.text() == "operator" => {
                Some("operator declarations are only allowed at the top level of a file")
            }
            "precedence" => {
                Some("precedence declarations are only allowed at the top level of a file")
            }
            _ => None,
        }
    }

    /// The diagnostic and its label text for a `let`, or a `comptime let`
    /// at the start of a statement, where no binding is allowed: in an
    /// unsafe block (decision 0017, §5), in a compile-time block (decision
    /// 0013, §5) or, in a function body, a runtime `let` (decision 0009,
    /// §3).
    fn binding(&self) -> (Diagnostic, String) {
        if self.contents == Contents::Unsafe {
            not_supported_yet(
                Diagnostic::error("bindings are not supported in unsafe blocks yet")
                    .with_help("compute the value in a function and call it"),
            )
        } else if let Some(block) = &self.block {
            let diagnostic =
                Diagnostic::error("bindings are not supported in compile-time blocks yet");
            // An initialization can only register hooks (decision 0026, §2),
            // so calling a function from it does not help.
            not_supported_yet(if block.kind() == SyntaxKind::InitKw {
                diagnostic
            } else {
                diagnostic.with_help("compute the value in a function and call it from the block")
            })
        } else {
            not_supported_yet(
                Diagnostic::error("runtime `let` bindings are not supported yet")
                    .with_help("use `comptime let` for a compile-time-only binding"),
            )
        }
    }

    /// Reports that `part` of a `comptime let` statement is not found where
    /// `found` (`None` for the end of the group) is.
    fn report_missing_part(&mut self, part: Part, found: Option<&SyntaxToken>) {
        let expected = match part {
            Part::Name => "a name",
            Part::Eq => "`=`",
            Part::Initializer => {
                self.report_expression_start(found, Position::Initializer);
                return;
            }
            Part::Semicolon => {
                match found {
                    Some(token) => self.report_after_expression(token, "`;`"),
                    None => self.report_end("expected `;`"),
                }
                return;
            }
        };
        let Some(token) = found else {
            self.report_end(&format!("expected {expected}"));
            return;
        };
        let kind = token.kind();
        let (diagnostic, label) = if kind == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
            return;
        } else if kind == SyntaxKind::LetKw {
            self.binding()
        } else if part == Part::Eq
            && let Some(help) = split_help('=', kind, token.text())
        {
            // Decision 0032, §2: the `=` is matched by its text.
            let (diagnostic, label) = unexpected_token(token, expected);
            (diagnostic.with_help(help), label)
        } else {
            unexpected_token(token, expected)
        };
        self.error(diagnostic, token.text_range(), label);
    }

    /// Reports that the expression would be nested too deeply at `token`,
    /// the `(` of a call or of parentheses, an operator or a `comptime`.
    fn report_too_deep(&mut self, token: &SyntaxToken) {
        self.error(
            Diagnostic::error("expression is nested too deeply")
                .with_code(codes::EXPRESSION_TOO_DEEP)
                .with_help(format!(
                    "the syntax tree of an expression can be at most \
                     {MAX_EXPRESSION_DEPTH} levels deep; each call, each operator, each pair \
                     of parentheses and each `comptime` adds a level, and each argument list \
                     another"
                )),
            token.text_range(),
            "exceeds the nesting limit".to_owned(),
        );
    }

    /// Reports the end of the contents being parsed where `expectation`
    /// (e.g. "expected `,` or `)`") is expected, with the label on the `}`
    /// that closes them (the `)` of a splice). If the file ends before that
    /// `}`, the structural parser has reported the unclosed `{`, and nothing
    /// is reported; the same holds for the end of a type position and of an
    /// unclosed splice.
    fn report_end(&mut self, expectation: &str) {
        self.report_end_with_help(expectation, None);
    }

    /// Like [`report_end`](Self::report_end), with the help `help`.
    fn report_end_with_help(&mut self, expectation: &str, help: Option<&str>) {
        match self.closing.clone() {
            Some(closer) => {
                let mut diagnostic =
                    Diagnostic::error(format!("{expectation}, found {}", quote(closer.text())))
                        .with_code(codes::UNEXPECTED_TOKEN);
                if let Some(help) = help {
                    diagnostic = diagnostic.with_help(help);
                }
                self.error(diagnostic, closer.text_range(), expectation.to_owned());
            }
            // A transformer's output has no closer: the end of the
            // expansion is labeled on its last token (decision 0034, §16).
            None if self.contents == Contents::Expansion => {
                let last = self
                    .tokens
                    .iter()
                    .rev()
                    .find(|token| !token.kind().is_trivia())
                    .map_or_else(
                        || TextRange::empty(TextSize::new(0)),
                        SyntaxToken::text_range,
                    );
                let mut diagnostic =
                    Diagnostic::error(format!("{expectation}, found the end of the expansion"))
                        .with_code(codes::UNEXPECTED_TOKEN);
                if let Some(help) = help {
                    diagnostic = diagnostic.with_help(help);
                }
                self.error(diagnostic, last, expectation.to_owned());
            }
            None => self.reported = true,
        }
    }

    /// Reports that `expected` (e.g. "a name") is expected where `found`
    /// (`None` for the end of the contents) is.
    fn report_expected(&mut self, found: Option<&SyntaxToken>, expected: &str) {
        let Some(token) = found else {
            self.report_end(&format!("expected {expected}"));
            return;
        };
        if token.kind() == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
        } else {
            self.error_with(unexpected_token(token, expected), token.text_range());
        }
    }

    /// Reports the diagnostic and label text `parts` with the primary label
    /// on `range`, unless a problem in the group has already been reported.
    fn error_with(&mut self, parts: (Diagnostic, String), range: TextRange) {
        let (diagnostic, label) = parts;
        self.error(diagnostic, range, label);
    }

    /// Reports `diagnostic` with its primary label on `range` and the label
    /// text `label`, unless a problem in the group has already been reported.
    fn error(&mut self, diagnostic: Diagnostic, range: TextRange, label: String) {
        if !std::mem::replace(&mut self.reported, true) {
            self.diagnostics.push(
                diagnostic
                    .with_primary_label_message(file_span(self.file, self.offset, range), label),
            );
        }
    }

    /// The next non-trivia token, or `None` at the end of the group.
    fn peek(&self) -> Option<SyntaxToken> {
        self.non_trivia().next()
    }

    /// The kind of the next non-trivia token.
    fn peek_kind(&self) -> Option<SyntaxKind> {
        self.peek().map(|token| token.kind())
    }

    /// The kind of the non-trivia token after the next one.
    fn peek_second_kind(&self) -> Option<SyntaxKind> {
        self.non_trivia().nth(1).map(|token| token.kind())
    }

    /// The remaining non-trivia tokens of the contents being parsed.
    fn non_trivia(&self) -> impl Iterator<Item = SyntaxToken> + '_ {
        self.tokens
            .get(self.position..self.end)
            .unwrap_or_default()
            .iter()
            .filter(|token| !token.kind().is_trivia())
            .cloned()
    }

    /// Adds the pending trivia and the next non-trivia token, if any, to the
    /// open node.
    fn bump(&mut self) {
        self.add_trivia();
        if let Some(token) = self.tokens.get(self.position) {
            self.builder.token(raw(token.kind()), token.text());
            self.position += 1;
        }
    }

    /// Adds the pending trivia to the open node.
    fn add_trivia(&mut self) {
        while let Some(token) = self.tokens.get(self.position)
            && token.kind().is_trivia()
        {
            self.builder.token(raw(token.kind()), token.text());
            self.position += 1;
        }
    }

    /// Adds the pending trivia to the open node and starts a child node of
    /// `kind`, so that the new node starts with its first non-trivia token.
    fn start_node(&mut self, kind: SyntaxKind) {
        self.add_trivia();
        self.builder.start_node(raw(kind));
    }
}

/// Whether a token of kind `kind` starts an expression: an atom, `comptime`,
/// `unsafe`, `class` or `(`. A prefix operator starts one as well, depending
/// on the operator environment.
const fn starts_expression(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::IntLiteral
            | SyntaxKind::Ident
            | SyntaxKind::BoundName
            | SyntaxKind::UnitKw
            | SyntaxKind::TokensOpen
            | SyntaxKind::ComptimeKw
            | SyntaxKind::UnsafeKw
            | SyntaxKind::ClassKw
            | SyntaxKind::LParen
    )
}

/// Whether `token` is a run of run characters (decision 0032, §1) that
/// could be an operator: not a reserved character and not a reserved run.
/// Reserved characters and runs in an expression are unexpected tokens
/// (`E0021`, decision 0032, §3).
fn is_operator_run(token: &SyntaxToken) -> bool {
    token.kind() == SyntaxKind::Punct && crate::parser::is_operator_run(token.text())
}

/// The word for `associativity` in the notes of `E0079`.
const fn associativity_name(associativity: Associativity) -> &'static str {
    match associativity {
        Associativity::Left => "left-associative",
        Associativity::Right => "right-associative",
        Associativity::None => "non-associative",
    }
}

/// The state of the contents around an unsafe block, set aside while its
/// contents are parsed.
struct Outer {
    /// The [end](GroupParser::end) of the surrounding contents.
    end: usize,
    /// The token that closes the surrounding contents.
    closing: Option<SyntaxToken>,
    /// The kind of the surrounding contents.
    contents: Contents,
    /// The compile-time context of the surrounding unsafe block or splice.
    enclosing: Option<TextRange>,
    /// The levels around the surrounding contents.
    base_levels: usize,
    /// The open frames of the expression that contains the unsafe block.
    frames: Vec<Frame>,
}

/// Whether `token` is the `=` of a `comptime let`, a `Punct` token with the
/// text `=` (decision 0009, §2).
fn is_eq(token: &SyntaxToken) -> bool {
    token.kind() == SyntaxKind::Punct && token.text() == "="
}

/// The diagnostic and its label text for the unexpected token `token` where
/// `expected` (e.g. "`}`", "an expression") is expected; for a token that is
/// only allowed inside a token-sequence literal, that of [`misplaced`].
fn unexpected_token(token: &SyntaxToken, expected: &str) -> (Diagnostic, String) {
    if let Some(parts) = misplaced(token) {
        return parts;
    }
    (
        Diagnostic::error(format!(
            "expected {expected}, found {}",
            describe_token(token.kind(), token.text())
        ))
        .with_code(codes::UNEXPECTED_TOKEN),
        format!("expected {expected}"),
    )
}

/// The diagnostic and its label text for `token` if it is only allowed
/// inside a token-sequence literal: ``unexpected `$(` `` for a splice
/// opener (decision 0021, §3) and ``unexpected `#` `` for the hygiene
/// marker (decision 0035, §1). `None` for any other token.
fn misplaced(token: &SyntaxToken) -> Option<(Diagnostic, String)> {
    let diagnostic = if token.kind() == SyntaxKind::SpliceOpen {
        unexpected_splice_unlabeled()
    } else if is_marker(token) {
        unexpected_marker_unlabeled()
    } else {
        return None;
    };
    Some((diagnostic, NOT_IN_LITERAL_LABEL.to_owned()))
}

/// Whether `token` is the hygiene marker `#` (decision 0035, §1).
fn is_marker(token: &SyntaxToken) -> bool {
    token.kind() == SyntaxKind::Punct && token.text() == MARKER
}

/// The fixity with its indefinite article, for messages: `an infix` or
/// `a prefix`.
const fn article(fixity: Fixity) -> &'static str {
    match fixity {
        Fixity::Infix => "an infix",
        Fixity::Prefix => "a prefix",
    }
}

/// Whether `token` is an operator run (decision 0032, §1): a `Punct` whose
/// first character is a run character.
fn is_run(token: &SyntaxToken) -> bool {
    token.kind() == SyntaxKind::Punct
        && token
            .text()
            .chars()
            .next()
            .is_some_and(crate::lexer::is_run_character)
}

/// `diagnostic`, for syntax that is not supported yet, with its code and its
/// label text.
fn not_supported_yet(diagnostic: Diagnostic) -> (Diagnostic, String) {
    (
        diagnostic.with_code(codes::NOT_SUPPORTED_YET),
        codes::NOT_SUPPORTED_YET_LABEL.to_owned(),
    )
}
