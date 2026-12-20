//! The handwritten structural parser, which builds the lossless CST, and the
//! entry points that run it alone or together with the expression stage.

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use rowan::{GreenNode, GreenNodeBuilder, Language as _};

use crate::codes;
use crate::cst::{self, BackseatLanguage, SourceFile, SyntaxNode};
use crate::delimiter::{Delimiter, match_group};
use crate::expression::parse_expressions;
use crate::lexer::{Lexed, TextTooLargeError, Token, lex};
use crate::{OperatorEnvironment, SyntaxKind};

/// The result of parsing a source text: the lossless CST and the lexical and
/// syntax diagnostics.
///
/// [`parse`] and [`parse_with_environment`] return the full CST, in which the
/// expression stage has parsed the bodies; [`parse_structure`] returns the
/// structural CST, in which they are unresolved token groups.
/// [`parse_tokens`] returns the full CST of a run of tokens from inside a
/// file, whose text starts at an [offset](Parse::offset) in the file.
#[derive(Clone, Debug)]
pub struct Parse {
    /// The parsed file, which the diagnostic spans refer to.
    file: FileId,
    /// The offset in the file at which the parsed text starts: `0` for a
    /// whole file, the start of the first token for [`parse_tokens`].
    offset: TextSize,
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

    /// The offset in the [file](Self::file) at which the parsed text
    /// starts: `0` for a parsed file, the start of the first token for
    /// [`parse_tokens`].
    ///
    /// The ranges of the CST's nodes and tokens are relative to this
    /// offset, as Rowan's ranges always start at `0`; adding it gives their
    /// range in the file. The spans of the [diagnostics](Self::diagnostics)
    /// are ranges in the file already.
    #[must_use]
    pub const fn offset(&self) -> TextSize {
        self.offset
    }

    /// Combines `green`, a CST of `file` whose text starts at `offset` in
    /// the file, with `diagnostics`, which are sorted as described in
    /// [`Parse::diagnostics`].
    pub(crate) fn new(
        file: FileId,
        offset: TextSize,
        green: GreenNode,
        mut diagnostics: Vec<Diagnostic>,
    ) -> Self {
        // A stable sort keeps the order of diagnostics at equal offsets.
        diagnostics.sort_by_key(|diagnostic| {
            diagnostic
                .primary_label()
                .map(|label| label.span().range().start())
        });
        Self {
            file,
            offset,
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
    Ok(structure(file, TextSize::new(0), &lexed))
}

/// Parses a run of tokens from inside the file `file` as a source file.
///
/// The tokens pass through the stages of decision 0016
/// (`docs/decisions/0016-token-sequences-and-inject.md`, §5): the [structural parser](parse_structure), then the
/// [expression stage](crate#expression-parser) with the
/// [core operator environment](OperatorEnvironment::core).
///
/// This is the entry point for the tokens of a token-sequence literal that
/// compile-time code injects. The tokens are given as they were lexed with
/// the file, each with its kind and text, trivia included, and are not
/// lexed again: their lexical errors were reported with the file, so the
/// result has only the syntax diagnostics of the two stages. The tokens must
/// be contiguous in the file, the first one starting at `start`, as the
/// contents of a literal are; each token's range in the file is derived from
/// `start` and the lengths of the texts before it.
///
/// The CST's ranges are relative to `start`, which is the result's
/// [offset](Parse::offset); the spans of its diagnostics are ranges in
/// `file`, so they point at the tokens where they were written. The rules
/// of the stages apply as for a file: what ends the text is "the end of
/// file" in their messages, a declaration is a function or a compile-time
/// block, and every other token at the top level is a stray token.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens would end after
/// `u32::MAX`, the maximum size of a source file.
pub fn parse_tokens<'text>(
    file: FileId,
    start: TextSize,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str)>,
) -> Result<Parse, TextTooLargeError> {
    let mut text = String::new();
    let mut relative = Vec::new();
    for (kind, token) in tokens {
        let token_start = text.len();
        text.push_str(token);
        let range = TextSize::try_from(token_start)
            .ok()
            .zip(TextSize::try_from(text.len()).ok())
            .map(|(token_start, end)| TextRange::new(token_start, end));
        let Some(range) = range else {
            return Err(TextTooLargeError::new(text.len()));
        };
        relative.push(Token::new(kind, range));
    }
    let length = TextSize::try_from(text.len()).ok();
    if length
        .and_then(|length| start.checked_add(length))
        .is_none()
    {
        return Err(TextTooLargeError::new(
            text.len().saturating_add(usize::from(start)),
        ));
    }
    let lexed = Lexed::from_tokens(&text, relative);
    Ok(parse_expressions(
        &structure(file, start, &lexed),
        &OperatorEnvironment::core(),
    ))
}

/// Runs the structural parser on `lexed`, the tokens of a text of the file
/// `file` that starts at `offset` in it, and returns the structural CST
/// with the lexical and structural diagnostics.
fn structure(file: FileId, offset: TextSize, lexed: &Lexed<'_>) -> Parse {
    let mut parser = Parser {
        file,
        offset,
        lexed,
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
    Parse::new(file, offset, green, diagnostics)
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
    /// or `comptime` keyword of the next declaration, a `}` or the end of the
    /// file.
    Stop,
}

/// The state of the parser while it parses one text.
///
/// The parser works on the non-trivia tokens. Trivia is added to the tree
/// lazily, right before the next non-trivia token or node, into the node
/// that is open at that time; this implements the trivia attachment rule
/// (see the crate documentation). There is no recursion: the grammar has a
/// fixed nesting depth, and nested braces and literals in bodies are
/// matched with an explicit stack.
struct Parser<'lexed, 'src> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The offset of the text in the file, added to the ranges of
    /// diagnostic spans.
    offset: TextSize,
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
    /// Parses the whole text: `source_file = { declaration } ;` with
    /// `declaration = function_decl | comptime_block ;`.
    fn source_file(&mut self) {
        self.builder.start_node(raw(SyntaxKind::SourceFile));
        while let Some(token) = self.peek() {
            if token.kind() == SyntaxKind::FunctionKw {
                self.function();
            } else if token.kind() == SyntaxKind::ComptimeKw {
                self.comptime_block();
            } else {
                self.stray_tokens(token);
            }
        }
        self.add_trivia();
        self.builder.finish_node();
    }

    /// Wraps the tokens from `first` up to the next `function` or `comptime`
    /// keyword or the end of the file in an error node and reports one
    /// diagnostic for them. A token-sequence literal is skipped as one unit.
    fn stray_tokens(&mut self, first: Token) {
        self.start_node(SyntaxKind::ErrorNode);
        self.skip_to_declaration();
        self.finish_node();
        if first.kind() != SyntaxKind::Error {
            let message = format!(
                "expected `function` or `comptime`, found {}",
                self.describe(Some(first))
            );
            self.error(
                message,
                first.range(),
                "expected `function` or `comptime`".to_owned(),
            );
        }
    }

    /// Adds the tokens up to the next `function` or `comptime` keyword or
    /// the end of the file to the open node, each literal as one unit.
    fn skip_to_declaration(&mut self) {
        while self
            .peek_kind()
            .is_some_and(|kind| !starts_declaration(kind))
        {
            self.bump_unit();
        }
    }

    /// Parses a compile-time block among the declarations,
    /// `comptime_block = "comptime" , block ;`; the next token is its
    /// `comptime` keyword (decision 0013, §1).
    ///
    /// If no `{` follows, the `comptime` and the tokens up to the next
    /// `function` or `comptime` keyword form one error node, and the token
    /// after `comptime` is reported.
    fn comptime_block(&mut self) {
        let next = self
            .lexed
            .tokens()
            .get(self.position..)
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|token| !token.kind().is_trivia())
            .nth(1);
        if next.is_some_and(|token| token.kind() == SyntaxKind::LBrace) {
            self.start_node(SyntaxKind::ComptimeBlock);
            self.bump();
            self.block();
            self.finish_node();
            return;
        }
        let keyword_end = self
            .peek()
            .map_or(self.previous_end, |keyword| keyword.range().end());
        self.start_node(SyntaxKind::ErrorNode);
        self.bump();
        self.skip_to_declaration();
        self.finish_node();
        if next.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            // The lexer reported these characters.
            return;
        }
        let range = match next {
            Some(token) if !starts_declaration(token.kind()) => token.range(),
            // The label lies within the error node, right after `comptime`.
            Some(_) | None => TextRange::empty(keyword_end),
        };
        let message = format!("expected `{{`, found {}", self.describe(next));
        self.diagnostics.push(
            Diagnostic::error(message)
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(self.span(range), "expected `{`")
                .with_help("compile-time code among the declarations is a block: `comptime { … }`"),
        );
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
    /// Stops at `)`, at `{` or `}`, at the `function` and `comptime` keywords
    /// and at the end of the file. A token-sequence literal is skipped as
    /// one unit.
    fn parameters(&mut self) {
        let Some(first) = self.peek() else { return };
        if ends_parameters(first.kind()) {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        while self.peek_kind().is_some_and(|kind| !ends_parameters(kind)) {
            self.bump_unit();
        }
        self.finish_node();
        // Without a `)`, the skipped tokens need not be parameters; the
        // missing `)` is reported instead.
        if first.kind() != SyntaxKind::Error && self.peek_kind() == Some(SyntaxKind::RParen) {
            self.diagnostics.push(
                Diagnostic::error("parameters are not supported yet")
                    .with_code(codes::NOT_SUPPORTED_YET)
                    .with_primary_label_message(
                        self.span(TextRange::new(first.range().start(), self.previous_end)),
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

    /// Parses a body of a function or a compile-time block; the next token
    /// is its `{`. The token group extends to the `}` that closes the body
    /// or to the end of the file. Braces and token-sequence literals are
    /// matched by kind (decision 0016, §1), and the delimiters that this
    /// leaves unclosed and the `` }` `` tokens without an open literal are
    /// reported.
    fn block(&mut self) {
        self.start_node(SyntaxKind::Block);
        let open = self.peek();
        self.bump();
        let rest = self.lexed.tokens().get(self.position..).unwrap_or_default();
        let matched = match_group(rest.iter().map(|token| token.kind()));
        let group = rest
            .get(..matched.end.unwrap_or(rest.len()))
            .unwrap_or_default();
        for (delimiter, index) in &matched.unclosed {
            if let Some(token) = rest.get(*index) {
                self.diagnostics
                    .push(unclosed(*delimiter, self.span(token.range())));
            }
        }
        for index in &matched.stray_closers {
            if let Some(token) = rest.get(*index) {
                self.diagnostics
                    .push(stray_closer(self.span(token.range())));
            }
        }
        // The group starts right after `{` and owns all trivia inside the
        // braces, so do not add pending trivia before starting it.
        self.builder.start_node(raw(SyntaxKind::TokenGroup));
        for &token in group {
            self.add_token(token);
        }
        self.builder.finish_node();
        if matched.end.is_some() {
            // The `}`, or a `` }` `` without an open literal, closes the body.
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
    /// If it is the `function` or `comptime` keyword, a `}` or the end of the
    /// file, the function ends. `Error` tokens, which the lexer reported, are
    /// skipped into an error node. Any other token is unexpected: it and the
    /// following tokens up to `item`, a later item or one of the tokens that
    /// end the function are skipped into an error node, a token-sequence
    /// literal as one unit. After skipping, the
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
            if starts_declaration(kind) {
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
                if starts_declaration(next)
                    || next == SyntaxKind::RBrace
                    || item.accepts(next)
                    || item.later_accepts(next)
                {
                    break;
                }
                self.bump_unit();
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
    /// or `comptime` keyword or the end of the file), the label is empty and placed right
    /// after the last token of the function, so that it lies within the
    /// function's range.
    fn header_error(&mut self, item: Item, found: Option<Token>) {
        if std::mem::replace(&mut self.header_reported, true) {
            return;
        }
        let range = match found {
            Some(token) if !starts_declaration(token.kind()) => token.range(),
            Some(_) | None => TextRange::empty(self.previous_end),
        };
        let message = format!(
            "expected {}, found {}",
            item.description(),
            self.describe(found)
        );
        let mut diagnostic = Diagnostic::error(message)
            .with_code(codes::UNEXPECTED_TOKEN)
            .with_primary_label_message(
                self.span(range),
                format!("expected {}", item.description()),
            );
        if item == Item::TypeName && found.is_some_and(|token| token.kind() == SyntaxKind::UnitKw) {
            // Decision 0013, §7: the type of `unit` is `Unit`.
            diagnostic = diagnostic.with_help("the unit type is written `Unit`");
        }
        self.diagnostics.push(diagnostic);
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

    /// The span of `range`, a range of the parsed text, in the parsed file.
    fn span(&self, range: TextRange) -> Span {
        file_span(self.file, self.offset, range)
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

    /// Like [`bump`](Self::bump), but adds a whole token-sequence literal
    /// if the next token opens one: the tokens up to the `` }` `` that
    /// closes it, or to the end of the file (decision 0016, §1).
    fn bump_unit(&mut self) {
        let mut depth = 0_usize;
        while let Some(kind) = self.peek_kind() {
            if kind == SyntaxKind::TokensOpen {
                depth += 1;
            } else if kind == SyntaxKind::TokensClose {
                depth = depth.saturating_sub(1);
            }
            self.bump();
            if depth == 0 {
                break;
            }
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
        SyntaxKind::RParen
            | SyntaxKind::LBrace
            | SyntaxKind::RBrace
            | SyntaxKind::FunctionKw
            | SyntaxKind::ComptimeKw
    )
}

/// The diagnostic for the `delimiter` at `span` that a closing delimiter of
/// the other kind left unclosed (decision 0016, §10).
fn unclosed(delimiter: Delimiter, span: Span) -> Diagnostic {
    let diagnostic = match delimiter {
        Delimiter::Brace => Diagnostic::error("unclosed `{`")
            .with_primary_label_message(span, "this `{` is never closed")
            .with_help(
                "a `}` directly followed by a backtick closes the token sequence; add another \
                 `}` before it to close the block first",
            ),
        Delimiter::Tokens => Diagnostic::error("unclosed token sequence")
            .with_primary_label_message(span, "this `` `{ `` is never closed")
            .with_help("add `` }` `` to close the token sequence"),
    };
    diagnostic.with_code(codes::UNCLOSED_DELIMITER)
}

/// The diagnostic for a `` }` `` at `span` without an open token-sequence
/// literal (decision 0016, §10).
fn stray_closer(span: Span) -> Diagnostic {
    Diagnostic::error("unexpected `` }` ``")
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_primary_label_message(span, "no token sequence is open here")
        .with_help("to close a block, write `}` without a backtick")
}

/// Whether a token of `kind` starts a declaration at the top level, where
/// the structural parser synchronizes: the `function` or `comptime` keyword.
const fn starts_declaration(kind: SyntaxKind) -> bool {
    matches!(kind, SyntaxKind::FunctionKw | SyntaxKind::ComptimeKw)
}

/// The token text `text` quoted in backticks for a message, e.g. `` `+` ``,
/// or in double backticks with spaces if it contains a backtick, e.g.
/// ``` `` `{ `` ```.
pub(crate) fn quote(text: &str) -> String {
    if text.contains('`') {
        format!("`` {text} ``")
    } else {
        format!("`{text}`")
    }
}

/// The span in `file` of `range`, a range of a text that starts at `offset`
/// in the file.
///
/// The entry points check that the text ends within the `u32` range, so the
/// sum cannot overflow; if it did, the range would be kept as it is.
pub(crate) fn file_span(file: FileId, offset: TextSize, range: TextRange) -> Span {
    Span::new(file, range.checked_add(offset).unwrap_or(range))
}

/// The raw Rowan kind of `kind`.
pub(crate) fn raw(kind: SyntaxKind) -> rowan::SyntaxKind {
    BackseatLanguage::kind_to_raw(kind)
}
