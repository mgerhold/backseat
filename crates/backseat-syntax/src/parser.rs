//! The handwritten structural parser, which builds the lossless CST, and the
//! entry points that run it alone or together with the expression stage.

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use rowan::{GreenNode, GreenNodeBuilder, Language as _};

use crate::codes;
use crate::cst::{self, BackseatLanguage, SourceFile, SyntaxNode};
use crate::expression::parse_expressions;
use crate::lexer::{Lexed, TextTooLargeError, Token, lex};
use crate::{OperatorEnvironment, SyntaxKind};

/// The result of parsing a source text: the lossless CST and the lexical and
/// syntax diagnostics.
///
/// [`parse`] and [`parse_with_environment`] return the full CST, in which the
/// expression stage has parsed the bodies; [`parse_structure`] returns the
/// structural CST, in which they are unresolved token groups.
#[derive(Clone, Debug)]
pub struct Parse {
    /// The parsed file, which the diagnostic spans refer to.
    file: FileId,
    /// The root of the CST, a [`SyntaxKind::SourceFile`] node.
    green: GreenNode,
    /// The lexical and syntax diagnostics, ordered by the start of their
    /// primary labels.
    diagnostics: Diagnostics,
}

impl Parse {
    /// The file that was parsed; the diagnostic spans refer to it.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.file
    }

    /// Combines `green`, a CST of `file`, with `diagnostics`, which are
    /// sorted as described in [`Parse::diagnostics`].
    pub(crate) fn new(file: FileId, green: GreenNode, mut diagnostics: Vec<Diagnostic>) -> Self {
        // A stable sort keeps the order of diagnostics at equal offsets.
        diagnostics.sort_by_key(|diagnostic| {
            diagnostic
                .primary_label()
                .map(|label| label.span().range().start())
        });
        Self {
            file,
            green,
            diagnostics: diagnostics.into_iter().collect(),
        }
    }

    /// The immutable green tree of the CST.
    #[must_use]
    pub const fn green(&self) -> &GreenNode {
        &self.green
    }

    /// The root node of the CST, a [`SyntaxKind::SourceFile`] node whose text
    /// is the whole source text.
    #[must_use]
    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }

    /// The root node of the CST as a typed [`SourceFile`].
    #[must_use]
    pub fn source_file(&self) -> SourceFile {
        SourceFile {
            syntax: self.syntax(),
        }
    }

    /// The lexical and syntax diagnostics. All of them are errors with a
    /// primary label. They are ordered by the start offset of their primary
    /// labels; at equal offsets, lexical diagnostics come first, then those
    /// of the structural parser and then those of the expression stage, and
    /// otherwise the order in which they were reported is kept.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// A deterministic, human-readable dump of the CST, for tests and the
    /// `backseat dump cst` command.
    ///
    /// Each node and token is one line, indented by two spaces per level of
    /// depth. A node line has the form `Kind@start..end`, e.g.
    /// `Function@0..35`; a token line has the form `Kind@start..end "text"`,
    /// e.g. `FunctionKw@0..8 "function"`, with the text escaped as in the
    /// [token dump](Lexed::dump). Offsets are byte offsets.
    #[must_use]
    pub fn dump(&self) -> String {
        cst::dump(&self.syntax())
    }
}

/// Lexes and parses `text`, the text of the file `file`, into the full,
/// lossless CST with the [core operator environment](OperatorEnvironment::core)
/// and reports lexical and syntax errors as diagnostics whose spans refer to
/// `file`.
///
/// This is the entry point for the later compiler stages and tools. It runs
/// the [structural parser](parse_structure) and then the
/// [expression stage](crate#expression-parser) on every body; see
/// [`parse_with_environment`] for another operator environment.
///
/// Parsing never fails on invalid input: the CST of every input contains
/// every token, so its text equals the input, and every error is reported
/// as an error diagnostic while parsing continues.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse(file: FileId, text: &str) -> Result<Parse, TextTooLargeError> {
    parse_with_environment(file, text, &OperatorEnvironment::core())
}

/// Like [`parse`], but parses the expressions in the bodies with the
/// operators of `environment` instead of the core environment.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_with_environment(
    file: FileId,
    text: &str,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    Ok(parse_expressions(
        &parse_structure(file, text)?,
        environment,
    ))
}

/// Lexes `text`, the text of the file `file`, and runs only the structural
/// parser, the first parsing stage.
///
/// The result is the structural CST, in which the contents of every body
/// are an unresolved token group, and the lexical and structural syntax
/// diagnostics.
///
/// Parsing never fails on invalid input: the CST of every input contains
/// every token, so its text equals the input, and every error is reported
/// as an error diagnostic while parsing continues. The grammar, the trivia
/// attachment rule and the recovery strategy are described in the
/// [crate documentation](crate#structural-parser).
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_structure(file: FileId, text: &str) -> Result<Parse, TextTooLargeError> {
    let lexed = lex(file, text)?;
    let mut parser = Parser {
        file,
        lexed: &lexed,
        position: 0,
        builder: GreenNodeBuilder::new(),
        diagnostics: Vec::new(),
        previous_end: TextSize::new(0),
        header_reported: false,
    };
    parser.source_file();
    let green = parser.builder.finish();

    let mut diagnostics: Vec<Diagnostic> = lexed.diagnostics().iter().cloned().collect();
    diagnostics.extend(parser.diagnostics);
    Ok(Parse::new(file, green, diagnostics))
}

/// An element of a function header, in the order of the grammar
/// `"function" IDENT "(" ")" "~>" type_expr block` (after the keyword).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Item {
    /// The function name.
    Name,
    /// The `(` of the parameter list.
    LParen,
    /// The `)` of the parameter list.
    RParen,
    /// The `~>` before the return type.
    Arrow,
    /// The return type.
    TypeName,
    /// The `{` of the body.
    LBrace,
}

impl Item {
    /// All items in grammar order.
    const ALL: [Self; 6] = [
        Self::Name,
        Self::LParen,
        Self::RParen,
        Self::Arrow,
        Self::TypeName,
        Self::LBrace,
    ];

    /// Whether a token of `kind` is this item.
    fn accepts(self, kind: SyntaxKind) -> bool {
        let expected = match self {
            Self::Name | Self::TypeName => SyntaxKind::Ident,
            Self::LParen => SyntaxKind::LParen,
            Self::RParen => SyntaxKind::RParen,
            Self::Arrow => SyntaxKind::Arrow,
            Self::LBrace => SyntaxKind::LBrace,
        };
        kind == expected
    }

    /// Whether a token of `kind` is one of the items after this one.
    fn later_accepts(self, kind: SyntaxKind) -> bool {
        Self::ALL
            .into_iter()
            .any(|item| item > self && item.accepts(kind))
    }

    /// The description of the item in "expected …" messages.
    const fn description(self) -> &'static str {
        match self {
            Self::Name => "a function name",
            Self::LParen => "`(`",
            Self::RParen => "`)`",
            Self::Arrow => "`~>`",
            Self::TypeName => "a type name",
            Self::LBrace => "`{`",
        }
    }
}

/// The outcome of [`Parser::expect`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expected {
    /// The next token is the expected item; it has not been consumed yet.
    Found,
    /// The item is missing: the next token is a later item of the header.
    Missing,
    /// The function ends before the item: the next token is the `function`
    /// keyword of the next declaration, a `}` or the end of the file.
    Stop,
}

/// The state of the parser while it parses one text.
///
/// The parser works on the non-trivia tokens. Trivia is added to the tree
/// lazily, right before the next non-trivia token or node, into the node
/// that is open at that time; this implements the trivia attachment rule
/// (see the crate documentation). There is no recursion: the grammar has a
/// fixed nesting depth, and nested braces in bodies are counted.
struct Parser<'lexed, 'src> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The tokens and the text.
    lexed: &'lexed Lexed<'src>,
    /// The index of the next token that has not been added to the tree.
    position: usize,
    /// The builder of the green tree.
    builder: GreenNodeBuilder<'static>,
    /// The syntax diagnostics reported so far.
    diagnostics: Vec<Diagnostic>,
    /// The end offset of the last non-trivia token added to the tree.
    previous_end: TextSize,
    /// Whether a diagnostic has been reported for a missing or unexpected
    /// token in the header of the current function; further ones are
    /// suppressed to avoid cascades.
    header_reported: bool,
}

impl Parser<'_, '_> {
    /// Parses the whole text: `source_file = { function_decl } ;`.
    fn source_file(&mut self) {
        self.builder.start_node(raw(SyntaxKind::SourceFile));
        while let Some(token) = self.peek() {
            if token.kind() == SyntaxKind::FunctionKw {
                self.function();
            } else {
                self.stray_tokens(token);
            }
        }
        self.add_trivia();
        self.builder.finish_node();
    }

    /// Wraps the tokens from `first` up to the next `function` keyword or the
    /// end of the file in an error node and reports one diagnostic for them.
    fn stray_tokens(&mut self, first: Token) {
        self.start_node(SyntaxKind::ErrorNode);
        while self
            .peek()
            .is_some_and(|token| token.kind() != SyntaxKind::FunctionKw)
        {
            self.bump();
        }
        self.finish_node();
        if first.kind() != SyntaxKind::Error {
            let message = format!("expected `function`, found {}", self.describe(Some(first)));
            self.error(message, first.range(), "expected `function`".to_owned());
        }
    }

    /// Parses a function declaration; the next token is its `function`
    /// keyword.
    fn function(&mut self) {
        self.start_node(SyntaxKind::Function);
        self.bump();
        self.header_reported = false;
        let complete = self.header();
        if !complete && self.peek_kind() == Some(SyntaxKind::RBrace) {
            // Resynchronize at the `}`, which ends the function.
            self.start_node(SyntaxKind::ErrorNode);
            self.bump();
            self.finish_node();
        }
        self.finish_node();
    }

    /// Parses the function header after the keyword and the body. Returns
    /// `false` if the function ends early (see [`Expected::Stop`]).
    fn header(&mut self) -> bool {
        match self.expect(Item::Name) {
            Expected::Found => self.bump(),
            Expected::Missing => {}
            Expected::Stop => return false,
        }

        match self.expect(Item::LParen) {
            Expected::Found => {
                self.start_node(SyntaxKind::ParameterList);
                self.bump();
                self.parameters();
                let outcome = self.expect(Item::RParen);
                if outcome == Expected::Found {
                    self.bump();
                }
                self.finish_node();
                if outcome == Expected::Stop {
                    return false;
                }
            }
            Expected::Missing => match self.expect(Item::RParen) {
                Expected::Found => {
                    self.start_node(SyntaxKind::ParameterList);
                    self.bump();
                    self.finish_node();
                }
                Expected::Missing => {}
                Expected::Stop => return false,
            },
            Expected::Stop => return false,
        }

        match self.expect(Item::Arrow) {
            Expected::Found => {
                self.start_node(SyntaxKind::ReturnType);
                self.bump();
                let outcome = self.expect(Item::TypeName);
                if outcome == Expected::Found {
                    self.type_name();
                }
                self.finish_node();
                if outcome == Expected::Stop {
                    return false;
                }
            }
            Expected::Missing => match self.expect(Item::TypeName) {
                Expected::Found => {
                    self.start_node(SyntaxKind::ReturnType);
                    self.type_name();
                    self.finish_node();
                }
                Expected::Missing => {}
                Expected::Stop => return false,
            },
            Expected::Stop => return false,
        }

        match self.expect(Item::LBrace) {
            Expected::Found => {
                self.block();
                true
            }
            // No item follows `{`, so it cannot be missing in favor of one.
            Expected::Missing => true,
            Expected::Stop => false,
        }
    }

    /// Skips the tokens between `(` and `)`, which must be empty in
    /// Milestone 1, into an error node and reports them if a `)` follows.
    /// Stops at `)`, at `{` or `}`, at the `function` keyword and at the end
    /// of the file.
    fn parameters(&mut self) {
        let Some(first) = self.peek() else { return };
        if ends_parameters(first.kind()) {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        let mut last = first;
        while let Some(token) = self.peek() {
            if ends_parameters(token.kind()) {
                break;
            }
            last = token;
            self.bump();
        }
        self.finish_node();
        // Without a `)`, the skipped tokens need not be parameters; the
        // missing `)` is reported instead.
        if first.kind() != SyntaxKind::Error && self.peek_kind() == Some(SyntaxKind::RParen) {
            self.diagnostics.push(
                Diagnostic::error("parameters are not supported yet")
                    .with_code(codes::NOT_SUPPORTED_YET)
                    .with_primary_label_message(
                        self.span(first.range().cover(last.range())),
                        "not supported yet",
                    )
                    .with_help("Milestone 1 supports only functions without parameters: `()`"),
            );
        }
    }

    /// Parses a type name; the next token is its identifier.
    fn type_name(&mut self) {
        self.start_node(SyntaxKind::TypeName);
        self.bump();
        self.finish_node();
    }

    /// Parses a body; the next token is its `{`. The token group extends to
    /// the matching `}` (counting only braces) or the end of the file.
    fn block(&mut self) {
        self.start_node(SyntaxKind::Block);
        let open = self.peek();
        self.bump();
        // The group starts right after `{` and owns all trivia inside the
        // braces, so do not add pending trivia before starting it.
        self.builder.start_node(raw(SyntaxKind::TokenGroup));
        let mut depth = 0_usize;
        while let Some(&token) = self.lexed.tokens().get(self.position) {
            if token.kind() == SyntaxKind::LBrace {
                depth += 1;
            } else if token.kind() == SyntaxKind::RBrace {
                match depth.checked_sub(1) {
                    Some(outer) => depth = outer,
                    None => break,
                }
            }
            self.add_token(token);
        }
        self.builder.finish_node();
        if self.peek_kind() == Some(SyntaxKind::RBrace) {
            self.bump();
        } else if let Some(open) = open {
            self.diagnostics.push(
                Diagnostic::error("unclosed `{`")
                    .with_code(codes::UNCLOSED_DELIMITER)
                    .with_primary_label_message(self.span(open.range()), "this `{` is never closed")
                    .with_help("add a `}` that closes the body"),
            );
        }
        self.finish_node();
    }

    /// Checks whether the next token is `item` of the current function
    /// header and recovers if it is not.
    ///
    /// If the next token is a later item of the header, `item` is missing.
    /// If it is the `function` keyword, a `}` or the end of the file, the
    /// function ends. `Error` tokens, which the lexer reported, are skipped
    /// into an error node. Any other token is unexpected: it and the
    /// following tokens up to `item`, a later item or one of the tokens that
    /// end the function are skipped into an error node. After skipping, the
    /// check is repeated. Only the first problem in a header is reported,
    /// and none after an `Error` token.
    fn expect(&mut self, item: Item) -> Expected {
        loop {
            let Some(token) = self.peek() else {
                self.header_error(item, None);
                return Expected::Stop;
            };
            let kind = token.kind();
            if item.accepts(kind) {
                return Expected::Found;
            }
            if kind == SyntaxKind::Error {
                // The lexer reported these characters. Skip them without a
                // diagnostic, but suppress follow-up diagnostics, since the
                // characters may have split a name or other token.
                self.header_reported = true;
                self.start_node(SyntaxKind::ErrorNode);
                while self.peek_kind() == Some(SyntaxKind::Error) {
                    self.bump();
                }
                self.finish_node();
                continue;
            }
            if kind == SyntaxKind::FunctionKw {
                self.header_error(item, Some(token));
                return Expected::Stop;
            }
            if item.later_accepts(kind) {
                self.header_error(item, Some(token));
                return Expected::Missing;
            }
            self.header_error(item, Some(token));
            if kind == SyntaxKind::RBrace {
                return Expected::Stop;
            }
            self.start_node(SyntaxKind::ErrorNode);
            while let Some(next) = self.peek_kind() {
                if matches!(next, SyntaxKind::FunctionKw | SyntaxKind::RBrace)
                    || item.accepts(next)
                    || item.later_accepts(next)
                {
                    break;
                }
                self.bump();
            }
            self.finish_node();
        }
    }

    /// Reports that `item` was expected but `found` was found (`None` for the
    /// end of the file), unless a problem in the current header was already
    /// reported.
    ///
    /// The primary label is on `found` if it belongs to the current
    /// function. If the function ends before `found` (the next `function`
    /// keyword or the end of the file), the label is empty and placed right
    /// after the last token of the function, so that it lies within the
    /// function's range.
    fn header_error(&mut self, item: Item, found: Option<Token>) {
        if std::mem::replace(&mut self.header_reported, true) {
            return;
        }
        let range = match found {
            Some(token) if token.kind() != SyntaxKind::FunctionKw => token.range(),
            Some(_) | None => TextRange::empty(self.previous_end),
        };
        let message = format!(
            "expected {}, found {}",
            item.description(),
            self.describe(found)
        );
        self.error(message, range, format!("expected {}", item.description()));
    }

    /// Describes `token` (`None` for the end of the file) in a message.
    fn describe(&self, token: Option<Token>) -> String {
        token.map_or_else(
            || "end of file".to_owned(),
            |token| quote(self.lexed.token_text(token)),
        )
    }

    /// Reports an unexpected token with `message` ("expected …, found …")
    /// and its primary label on `range` with the text `label` ("expected
    /// …").
    fn error(&mut self, message: String, range: TextRange, label: String) {
        self.diagnostics.push(
            Diagnostic::error(message)
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(self.span(range), label),
        );
    }

    /// The span of `range` in the parsed file.
    const fn span(&self, range: TextRange) -> Span {
        Span::new(self.file, range)
    }

    /// The next non-trivia token, or `None` at the end of the file.
    fn peek(&self) -> Option<Token> {
        self.lexed
            .tokens()
            .get(self.position..)?
            .iter()
            .copied()
            .find(|token| !token.kind().is_trivia())
    }

    /// The kind of the next non-trivia token.
    fn peek_kind(&self) -> Option<SyntaxKind> {
        self.peek().map(Token::kind)
    }

    /// Adds the pending trivia and the next non-trivia token, if any, to the
    /// open node.
    fn bump(&mut self) {
        self.add_trivia();
        if let Some(&token) = self.lexed.tokens().get(self.position) {
            self.add_token(token);
        }
    }

    /// Adds the pending trivia to the open node.
    fn add_trivia(&mut self) {
        while let Some(&token) = self.lexed.tokens().get(self.position) {
            if !token.kind().is_trivia() {
                break;
            }
            self.add_token(token);
        }
    }

    /// Adds `token`, the token at the current position, to the open node.
    fn add_token(&mut self, token: Token) {
        self.builder
            .token(raw(token.kind()), self.lexed.token_text(token));
        if !token.kind().is_trivia() {
            self.previous_end = token.range().end();
        }
        self.position += 1;
    }

    /// Adds the pending trivia to the open node and starts a child node of
    /// `kind`, so that the new node starts with its first non-trivia token.
    fn start_node(&mut self, kind: SyntaxKind) {
        self.add_trivia();
        self.builder.start_node(raw(kind));
    }

    /// Finishes the open node. Pending trivia is not added, so it goes to
    /// the parent.
    fn finish_node(&mut self) {
        self.builder.finish_node();
    }
}

/// Whether a token of `kind` ends the skipped contents of a parameter list.
const fn ends_parameters(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::RParen | SyntaxKind::LBrace | SyntaxKind::RBrace | SyntaxKind::FunctionKw
    )
}

/// The token text `text` quoted in backticks for a message, e.g. `` `+` ``.
pub(crate) fn quote(text: &str) -> String {
    if text == "`" {
        "`` ` ``".to_owned()
    } else {
        format!("`{text}`")
    }
}

/// The raw Rowan kind of `kind`.
pub(crate) fn raw(kind: SyntaxKind) -> rowan::SyntaxKind {
    BackseatLanguage::kind_to_raw(kind)
}
