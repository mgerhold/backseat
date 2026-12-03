//! The expression stage, the third parsing stage: a Pratt parser that parses
//! the unresolved token groups of the structural CST into expression nodes,
//! with the operators of an [`OperatorEnvironment`].

use backseat_base::{FileId, Span, TextRange};
use backseat_diagnostics::Diagnostic;
use rowan::{Checkpoint, GreenNodeBuilder, NodeOrToken, WalkEvent};

use crate::SyntaxKind;
use crate::codes;
use crate::cst::SyntaxToken;
use crate::operator::{OperatorEnvironment, OperatorForm};
use crate::parser::{Parse, quote, raw};

/// The maximum height of the CST of an expression, in nodes: an expression
/// whose tree would be deeper is rejected with a diagnostic. Each call adds
/// a level to its callee and two levels (the call and its argument list) to
/// its arguments, so `f(f(…f()…))` can nest 128 calls and `f()()…` can chain
/// 255.
///
/// The parser itself does not recurse, but Rowan drops and compares trees
/// recursively, so the depth of the CST must be bounded for hostile input.
pub(crate) const MAX_EXPRESSION_DEPTH: usize = 256;

/// Rebuilds the CST of `structure`, a result of the structural parser, with
/// every token group parsed by the expression parser with `environment`,
/// and adds the syntax diagnostics of the expression stage.
pub(crate) fn parse_expressions(structure: &Parse, environment: &OperatorEnvironment) -> Parse {
    let mut builder = GreenNodeBuilder::new();
    let mut diagnostics: Vec<Diagnostic> = structure.diagnostics().iter().cloned().collect();
    let mut preorder = structure.syntax().preorder_with_tokens();
    while let Some(event) = preorder.next() {
        match event {
            WalkEvent::Enter(NodeOrToken::Node(node)) => {
                builder.start_node(raw(node.kind()));
                if node.kind() == SyntaxKind::TokenGroup {
                    preorder.skip_subtree();
                    let closing = node
                        .next_sibling_or_token()
                        .and_then(NodeOrToken::into_token)
                        .filter(|token| token.kind() == SyntaxKind::RBrace);
                    GroupParser {
                        file: structure.file(),
                        environment,
                        tokens: node
                            .descendants_with_tokens()
                            .filter_map(NodeOrToken::into_token)
                            .collect(),
                        position: 0,
                        closing,
                        builder: &mut builder,
                        diagnostics: &mut diagnostics,
                        reported: false,
                        frames: Vec::new(),
                    }
                    .group();
                }
            }
            WalkEvent::Enter(NodeOrToken::Token(token)) => {
                builder.token(raw(token.kind()), token.text());
            }
            WalkEvent::Leave(NodeOrToken::Node(_)) => builder.finish_node(),
            WalkEvent::Leave(NodeOrToken::Token(_)) => {}
        }
    }
    Parse::new(structure.file(), builder.finish(), diagnostics)
}

/// What the expression parser does next.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Parse an atom at the start of an expression.
    Start,
    /// Apply postfix operators to the expression that starts at `start` and
    /// whose tree has the height `height`.
    Postfix {
        /// The position of the expression in the open node.
        start: Checkpoint,
        /// The height of the expression's tree, in nodes.
        height: usize,
    },
    /// Continue the innermost open argument list after an argument.
    AfterArgument,
}

/// An open argument list: the parser has started a [`SyntaxKind::Call`]
/// node and its [`SyntaxKind::ArgumentList`] node and parses the arguments.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// The position of the callee, where the call node starts.
    start: Checkpoint,
    /// The height of the call's tree so far, in nodes.
    height: usize,
}

/// The state of the expression parser while it parses one token group.
///
/// Like the structural parser, it works on the non-trivia tokens and adds
/// trivia lazily, right before the next non-trivia token or node, so that
/// expression nodes start and end with non-trivia tokens. It does not
/// recurse: open argument lists are kept on an explicit stack.
struct GroupParser<'parse> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The operators that the parser accepts.
    environment: &'parse OperatorEnvironment,
    /// The tokens of the group, including trivia.
    tokens: Vec<SyntaxToken>,
    /// The index of the next token that has not been added to the tree.
    position: usize,
    /// The `}` that closes the body, or `None` if the file ends before it.
    closing: Option<SyntaxToken>,
    /// The builder of the green tree, in which the group node is open.
    builder: &'parse mut GreenNodeBuilder<'static>,
    /// The diagnostics, to which the syntax errors of the group are added.
    diagnostics: &'parse mut Vec<Diagnostic>,
    /// Whether a problem in the group has been reported; only the first one
    /// is reported. Characters that the lexer reported (`Error` tokens) and
    /// the end of an unclosed body count as reported problems.
    reported: bool,
    /// The open argument lists, innermost last.
    frames: Vec<Frame>,
}

impl GroupParser<'_> {
    /// Parses the group: `block_contents = [ expression ] ;`. Remaining
    /// tokens are skipped into one error node.
    fn group(mut self) {
        if self.peek().is_some() {
            let parsed = self.expression();
            if let Some(first) = self.peek() {
                if parsed {
                    self.report_after_expression(&first, "`}`");
                } else {
                    self.report_expression_start(Some(&first), "`}`");
                }
                self.skip_rest();
            }
        }
        self.add_trivia();
    }

    /// Parses an expression: `expression = primary , { call_suffix } ;`.
    /// Returns `false` without consuming anything if the next token cannot
    /// start an expression.
    fn expression(&mut self) -> bool {
        let mut step = Step::Start;
        loop {
            step = match step {
                Step::Start => {
                    if let Some(start) = self.atom() {
                        Step::Postfix { start, height: 1 }
                    } else if self.frames.is_empty() {
                        return false;
                    } else {
                        let found = self.peek();
                        self.report_expression_start(found.as_ref(), "`)`");
                        self.skip_argument();
                        Step::AfterArgument
                    }
                }
                Step::Postfix { start, height } => {
                    if self.at_call() {
                        if let Some(step) = self.open_call(start, height) {
                            step
                        } else {
                            self.skip_rest();
                            self.close_all();
                            return true;
                        }
                    } else if let Some(frame) = self.frames.last_mut() {
                        frame.height = frame.height.max(height + 2);
                        Step::AfterArgument
                    } else {
                        return true;
                    }
                }
                Step::AfterArgument => match self.after_argument() {
                    Some(step) => step,
                    None => return true,
                },
            };
        }
    }

    /// Parses an atom, an integer literal or a name, and returns its
    /// position, or returns `None` without consuming anything if the next
    /// token is not an atom.
    fn atom(&mut self) -> Option<Checkpoint> {
        let token = self.peek()?.kind();
        let kind = if token == SyntaxKind::IntLiteral {
            SyntaxKind::Literal
        } else if token == SyntaxKind::Ident {
            SyntaxKind::NameRef
        } else {
            return None;
        };
        self.add_trivia();
        let start = self.builder.checkpoint();
        self.builder.start_node(raw(kind));
        self.bump();
        self.builder.finish_node();
        Some(start)
    }

    /// Whether the next token starts a call that the environment allows.
    fn at_call(&self) -> bool {
        self.peek_kind() == Some(SyntaxKind::LParen)
            && self.environment.has_postfix(OperatorForm::Call)
    }

    /// Starts a call of the expression at `start`, whose tree has the height
    /// `height`; the next token is the `(`. Returns the next step, or `None`
    /// after reporting that the expression would be nested too deeply.
    fn open_call(&mut self, start: Checkpoint, height: usize) -> Option<Step> {
        let empty = self.peek_second_kind() == Some(SyntaxKind::RParen);
        let height = height + 1;
        // Arguments are two levels below the call.
        let reserved = if empty { height } else { height.max(3) };
        if reserved + 2 * self.frames.len() > MAX_EXPRESSION_DEPTH {
            if let Some(paren) = self.peek() {
                self.error(
                    Diagnostic::error("expression is nested too deeply")
                        .with_code(codes::EXPRESSION_TOO_DEEP)
                        .with_help(format!(
                            "the syntax tree of an expression can be at most \
                             {MAX_EXPRESSION_DEPTH} levels deep; each call adds a level, \
                             and each argument list another"
                        )),
                    paren.text_range(),
                    "exceeds the nesting limit".to_owned(),
                );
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
            Some(Step::Postfix { start, height })
        } else {
            self.frames.push(Frame {
                start,
                height: reserved,
            });
            Some(Step::Start)
        }
    }

    /// Continues the innermost open argument list after an argument (or
    /// after skipped tokens in its place). Returns the next step, or `None`
    /// at the end of the group, where every open argument list is closed.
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
                self.close_frame()
            } else {
                Some(Step::Start)
            }
        } else if kind == SyntaxKind::RParen {
            self.bump();
            self.close_frame()
        } else {
            self.report_after_expression(&token, "`,` or `)`");
            self.skip_argument();
            Some(Step::AfterArgument)
        }
    }

    /// Finishes the innermost open argument list and its call, whose `)` has
    /// been added, and returns the step that applies postfix operators to
    /// the call.
    fn close_frame(&mut self) -> Option<Step> {
        let frame = self.frames.pop()?;
        self.builder.finish_node();
        self.builder.finish_node();
        Some(Step::Postfix {
            start: frame.start,
            height: frame.height,
        })
    }

    /// Finishes every open argument list and call, which lack their `)`.
    fn close_all(&mut self) {
        while self.frames.pop().is_some() {
            self.builder.finish_node();
            self.builder.finish_node();
        }
    }

    /// Skips the tokens of an erroneous argument into an error node: the
    /// tokens up to the next `,` or `)` outside parentheses and braces, or to
    /// the end of the group.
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
            if kind == SyntaxKind::LParen {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                parens = parens.saturating_sub(1);
            } else if kind == SyntaxKind::LBrace {
                braces += 1;
            } else if kind == SyntaxKind::RBrace {
                braces = braces.saturating_sub(1);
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
    /// an expression where an expression or `closing` is expected.
    fn report_expression_start(&mut self, found: Option<&SyntaxToken>, closing: &str) {
        let Some(token) = found else {
            self.report_end(&format!("expected an expression or {closing}"));
            return;
        };
        let kind = token.kind();
        let (diagnostic, label) = if kind == SyntaxKind::Error {
            // The lexer reported these characters.
            self.reported = true;
            return;
        } else if kind == SyntaxKind::Punct {
            unsupported_punct(token)
        } else if kind == SyntaxKind::LParen {
            (
                Diagnostic::error("parenthesized expressions are not supported yet")
                    .with_code(codes::NOT_SUPPORTED_YET),
                NOT_SUPPORTED_YET_LABEL.to_owned(),
            )
        } else if kind == SyntaxKind::LBrace {
            (
                Diagnostic::error("nested blocks are not supported yet")
                    .with_code(codes::NOT_SUPPORTED_YET),
                NOT_SUPPORTED_YET_LABEL.to_owned(),
            )
        } else {
            (
                Diagnostic::error(format!(
                    "expected an expression or {closing}, found {}",
                    quote(token.text())
                ))
                .with_code(codes::UNEXPECTED_TOKEN),
                format!("expected an expression or {closing}"),
            )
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
        } else if kind == SyntaxKind::Punct {
            unsupported_punct(token)
        } else if kind == SyntaxKind::LParen {
            // A `(` here is a call, which the environment lacks.
            (
                Diagnostic::error("unsupported operator `(`")
                    .with_code(codes::UNSUPPORTED_OPERATOR),
                UNSUPPORTED_OPERATOR_LABEL.to_owned(),
            )
        } else if expected == "`}`" && matches!(kind, SyntaxKind::IntLiteral | SyntaxKind::Ident) {
            // A second expression.
            (
                Diagnostic::error(format!("expected `}}`, found {}", quote(token.text())))
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_help("a body contains at most one expression"),
                "expected `}`".to_owned(),
            )
        } else {
            (
                Diagnostic::error(format!(
                    "expected {expected}, found {}",
                    quote(token.text())
                ))
                .with_code(codes::UNEXPECTED_TOKEN),
                format!("expected {expected}"),
            )
        };
        self.error(diagnostic, token.text_range(), label);
    }

    /// Reports the end of the group where `expectation` (e.g. "expected `,`
    /// or `)`") is expected, with the label on the `}` that closes the body.
    /// If the file ends before that `}`, the structural parser has reported
    /// the unclosed `{`, and nothing is reported.
    fn report_end(&mut self, expectation: &str) {
        match self.closing.clone() {
            Some(brace) => self.error(
                Diagnostic::error(format!("{expectation}, found `}}`"))
                    .with_code(codes::UNEXPECTED_TOKEN),
                brace.text_range(),
                expectation.to_owned(),
            ),
            None => self.reported = true,
        }
    }

    /// Reports `diagnostic` with its primary label on `range` and the label
    /// text `label`, unless a problem in the group has already been reported.
    fn error(&mut self, diagnostic: Diagnostic, range: TextRange, label: String) {
        if !std::mem::replace(&mut self.reported, true) {
            self.diagnostics
                .push(diagnostic.with_primary_label_message(Span::new(self.file, range), label));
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

    /// The remaining non-trivia tokens.
    fn non_trivia(&self) -> impl Iterator<Item = SyntaxToken> + '_ {
        self.tokens
            .get(self.position..)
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

/// The diagnostic and its label text for the `Punct` token `token` in an
/// expression: a `;` has
/// a dedicated message (decision 0005, §8: no statements or separators in
/// Milestone 1); every other symbol is an unsupported operator.
fn unsupported_punct(token: &SyntaxToken) -> (Diagnostic, String) {
    if token.text() == ";" {
        (
            Diagnostic::error(SEMICOLON_MESSAGE).with_code(codes::NOT_SUPPORTED_YET),
            NOT_SUPPORTED_YET_LABEL.to_owned(),
        )
    } else {
        (
            Diagnostic::error(format!("unsupported operator {}", quote(token.text())))
                .with_code(codes::UNSUPPORTED_OPERATOR),
            UNSUPPORTED_OPERATOR_LABEL.to_owned(),
        )
    }
}

/// The label text of syntax that is not supported yet.
const NOT_SUPPORTED_YET_LABEL: &str = "not supported yet";

/// The label text of an operator that is not in the operator environment.
const UNSUPPORTED_OPERATOR_LABEL: &str = "not an operator here";

/// The message for a `;` in a body.
const SEMICOLON_MESSAGE: &str =
    "`;` is not supported yet; the last expression of a body is its value";
