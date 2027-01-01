//! The grammar declarations of Milestone 4 in the structural parser: the
//! contextual shapes of operator and precedence declarations (decision
//! 0032, §4–§6), the prelude directive (decision 0033, §8) and the operator
//! part of an operator import (decision 0033, §10).

use backseat_base::TextRange;
use backseat_diagnostics::Diagnostic;

use super::{Flag, Level, Parser, Section, Tokens, is_operator_run, is_punct, quote};
use crate::SyntaxKind;
use crate::codes;
use crate::lexer::{Token, is_run_character};

/// The note of `E0076` that every invalid operator symbol gets (decision
/// 0032, §5).
const RUN_NOTE: &str =
    "an operator symbol is one run of the characters `+ - * / % < > = & | ^ ~ :`";

/// The help of a stray contextual word of a declaration (decision 0032,
/// §4).
pub(super) const STRAY_WORD_HELP: &str = "an operator declaration starts with `infix operator` or \
                                          `prefix operator`; a precedence group with \
                                          `precedence <Name>`";

/// A contextual shape that starts an item at the top level (decision 0032,
/// §4; decision 0033, §8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shape {
    /// `infix`, `prefix` or `postfix` directly followed by `operator`: an
    /// operator declaration.
    Operator,
    /// `precedence` directly followed by an identifier: a precedence-group
    /// declaration.
    Precedence,
    /// `prelude` directly followed by the run `=`: the prelude directive.
    Prelude,
    /// An import whose path ends with `::operator` and a run: an operator
    /// import (decision 0033, §10). Only generated code reports it as a
    /// shape (decision 0034, §9).
    OperatorImport,
}

impl Shape {
    /// The kind of the declaration in messages, e.g. "operator
    /// declarations"; `None` for the directive.
    pub(super) const fn plural(self) -> Option<&'static str> {
        match self {
            Self::Operator => Some("operator declarations"),
            Self::Precedence => Some("precedence declarations"),
            Self::Prelude | Self::OperatorImport => None,
        }
    }

    /// The message of `E0083` (a grammar declaration in generated code) for
    /// the shape (decision 0034, §9).
    const fn generated_message(self) -> &'static str {
        match self {
            Self::Operator => "operator declarations are not allowed in generated code",
            Self::Precedence => "precedence declarations are not allowed in generated code",
            Self::Prelude => "the prelude directive is not allowed in generated code",
            Self::OperatorImport => "operator imports are not allowed in generated code",
        }
    }
}

/// Whether `word` is one of the contextual words that a declaration starts
/// with, for the help of a stray token (decision 0032, §4).
pub(super) fn is_declaration_word(word: &str) -> bool {
    matches!(
        word,
        "infix" | "prefix" | "postfix" | "operator" | "precedence"
    )
}

impl Parser<'_, '_> {
    /// The shape that starts at the token with the index `index`, if any:
    /// "directly followed" means the next non-trivia token (decision 0032,
    /// §4).
    fn shape_at(&self, index: usize) -> Option<Shape> {
        let tokens = self.lexed.tokens();
        let token = *tokens.get(index)?;
        if token.kind() != SyntaxKind::Ident {
            return None;
        }
        let next = *tokens.get(self.next_index_from(index + 1)?)?;
        let next_text = self.lexed.token_text(next);
        match self.lexed.token_text(token) {
            "infix" | "prefix" | "postfix"
                if next.kind() == SyntaxKind::Ident && next_text == "operator" =>
            {
                Some(Shape::Operator)
            }
            "precedence" if next.kind() == SyntaxKind::Ident => Some(Shape::Precedence),
            "prelude" if is_punct(self.lexed, next, "=") => Some(Shape::Prelude),
            _ => None,
        }
    }

    /// The shape that `token` starts, if any.
    pub(super) fn shape_of(&self, token: Token) -> Option<Shape> {
        self.token_index(token)
            .and_then(|index| self.shape_at(index))
    }

    /// The operator or precedence shape at the next item, after an
    /// optional `export` (decision 0032, §4); the prelude directive is
    /// recognized without `export` only (see [`Parser::at_prelude`]).
    pub(super) fn declaration_shape(&self) -> Option<Shape> {
        let mut tokens = self.non_trivia();
        let mut first = tokens.next()?;
        if first.kind() == SyntaxKind::ExportKw {
            first = tokens.next()?;
        }
        self.shape_of(first)
            .filter(|shape| *shape != Shape::Prelude)
    }

    /// The shape of a member whose first token after the modifiers is
    /// `first` that is reported instead of parsing the member: an operator
    /// or precedence declaration (decision 0032, §5), and in generated code
    /// also the prelude directive and an operator import (decision 0034,
    /// §9).
    pub(super) fn member_shape(&self, first: Token) -> Option<Shape> {
        match self.shape_of(first) {
            Some(shape) if shape.plural().is_some() => Some(shape),
            Some(Shape::Prelude) if self.tokens == Tokens::Injected => Some(Shape::Prelude),
            _ if self.tokens == Tokens::Injected && self.operator_import_at(first) => {
                Some(Shape::OperatorImport)
            }
            _ => None,
        }
    }

    /// Whether the next token starts the prelude directive (decision 0033,
    /// §8).
    pub(super) fn at_prelude(&self) -> bool {
        self.peek()
            .is_some_and(|token| self.shape_of(token) == Some(Shape::Prelude))
    }

    /// Parses an operator or precedence declaration whose shape `shape` is
    /// next, after an optional `export` (decision 0032, §5, §6).
    pub(super) fn grammar_declaration(&mut self, shape: Shape) {
        if self.level == Level::Top {
            self.section = Section::Declarations;
        }
        if shape == Shape::Operator {
            self.operator_decl();
        } else {
            self.precedence_decl();
        }
    }

    /// Reports the first word of a declaration of `shape`, the next token
    /// after the modifiers, if the declaration is in generated code
    /// (`E0083`, a grammar declaration in generated code, decision 0034,
    /// §9), and suppresses the further problems of the declaration. Returns
    /// whether it reported.
    fn report_generated(&mut self, shape: Shape) -> bool {
        if self.tokens != Tokens::Injected {
            return false;
        }
        if let [Some(word), _] = self.after_modifiers() {
            self.diagnostics.push(codes::grammar_in_generated_code(
                shape.generated_message(),
                self.span(word.range()),
            ));
        }
        self.header_reported = true;
        true
    }

    /// Parses an operator declaration, `[export] infix operator <symbol>
    /// (<group>[, left|right]) = <transformer>;` (decision 0032, §5); the
    /// next token is its fixity word or an `export` before it.
    ///
    /// `postfix` is parsed like `infix` and reported (`E0023`). Only the
    /// first problem of a declaration is reported (`E0021`, `E0023`,
    /// `E0076`); after a missing or unexpected part, the tokens up to the
    /// next `;` (which is included) or synchronization point are skipped
    /// into an error node.
    fn operator_decl(&mut self) {
        self.start_node(SyntaxKind::OperatorDecl);
        self.header_reported = false;
        if !self.report_generated(Shape::Operator)
            && let [Some(fixity), _] = self.after_modifiers()
            && self.lexed.token_text(fixity) == "postfix"
        {
            self.diagnostics.push(codes::not_supported_yet(
                "postfix operators are not supported yet",
                self.span(fixity.range()),
            ));
            self.header_reported = true;
        }
        self.bump_modifiers();
        let prefix = self
            .peek()
            .is_some_and(|token| self.lexed.token_text(token) == "prefix");
        // The fixity and `operator`.
        self.bump();
        self.bump();
        let complete = self.operator_symbol() && self.operator_rest(prefix);
        if !complete {
            self.skip_import_rest();
        }
        self.finish_node();
    }

    /// Parses the part of an operator declaration after its symbol: the
    /// group and associativity in parentheses, `=`, the transformer and
    /// `;`. Returns `false` after a problem, before the token that caused
    /// it.
    fn operator_rest(&mut self, prefix: bool) -> bool {
        if !self.expect_kind(SyntaxKind::LParen, "`(`") {
            return false;
        }
        if !self.qualified_name("a precedence group") {
            return false;
        }
        let found = self.peek();
        match found.map(Token::kind) {
            Some(SyntaxKind::Comma) if prefix => {
                self.report_expected(
                    Flag::Header,
                    "`)`",
                    found,
                    Some("prefix operators have no associativity"),
                );
                return false;
            }
            Some(SyntaxKind::Comma) => {
                self.bump();
                let found = self.peek();
                let associativity = found.filter(|token| {
                    token.kind() == SyntaxKind::Ident
                        && matches!(self.lexed.token_text(*token), "left" | "right")
                });
                if associativity.is_none() {
                    self.report_expected(Flag::Header, "`left` or `right`", found, None);
                    return false;
                }
                self.bump();
                if !self.expect_kind(SyntaxKind::RParen, "`)`") {
                    return false;
                }
            }
            Some(SyntaxKind::RParen) => self.bump(),
            _ => {
                let expected = if prefix { "`)`" } else { "`,` or `)`" };
                self.report_expected(Flag::Header, expected, found, None);
                return false;
            }
        }
        let found = self.peek();
        if found.is_some_and(|token| is_punct(self.lexed, token, "=")) {
            self.bump();
        } else {
            // Decision 0032, §2: the `=` is matched by its text.
            let help = self.split_help('=', found);
            self.report_expected(Flag::Header, "`=`", found, help.as_deref());
            return false;
        }
        if !self.qualified_name("a transformer") {
            return false;
        }
        self.expect_kind(SyntaxKind::Semicolon, "`;`")
    }

    /// Adds the next token if it has the kind `kind`; otherwise reports
    /// that `expected` was expected (`E0021`) and returns `false`.
    fn expect_kind(&mut self, kind: SyntaxKind, expected: &str) -> bool {
        let found = self.peek();
        if found.map(Token::kind) == Some(kind) {
            self.bump();
            true
        } else {
            self.report_expected(Flag::Header, expected, found, None);
            false
        }
    }

    /// Parses a name or a path, `qualified_name = IDENT , { "::" , IDENT }
    /// ;`, into a [`SyntaxKind::QualifiedName`] node (decision 0032, §5,
    /// §6). Returns `false` after reporting a missing name (`expected` for
    /// the first one).
    fn qualified_name(&mut self, expected: &str) -> bool {
        let found = self.peek();
        if found.map(Token::kind) != Some(SyntaxKind::Ident) {
            self.report_expected(Flag::Header, expected, found, None);
            return false;
        }
        self.start_node(SyntaxKind::QualifiedName);
        self.bump();
        let mut complete = true;
        while self.peek_kind() == Some(SyntaxKind::ColonColon) {
            self.bump();
            let found = self.peek();
            if found.map(Token::kind) == Some(SyntaxKind::Ident) {
                self.bump();
            } else {
                self.report_expected(Flag::Header, "a name", found, None);
                complete = false;
                break;
            }
        }
        self.finish_node();
        complete
    }

    /// Parses the symbol of an operator declaration or an operator import
    /// into a [`SyntaxKind::OperatorSymbol`] node: the next token with
    /// every symbol token directly after it (decision 0032, §5). A symbol
    /// that is not one allowed run is reported (`E0076`) as the first
    /// problem, and parsing continues after it. An identifier (`E0023`, a
    /// word operator) and any other token (`E0021`) are reported without
    /// a node; then `false` is returned.
    pub(super) fn operator_symbol(&mut self) -> bool {
        let found = self.peek();
        let Some((first, index)) = found.zip(self.next_index()) else {
            self.report_expected(Flag::Header, "an operator symbol", None, None);
            return false;
        };
        if first.kind() == SyntaxKind::Ident {
            if !std::mem::replace(&mut self.header_reported, true) {
                self.diagnostics.push(codes::not_supported_yet(
                    "word operators are not supported yet",
                    self.span(first.range()),
                ));
            }
            return false;
        }
        if !is_symbol_token(first.kind()) {
            self.report_expected(Flag::Header, "an operator symbol", found, None);
            return false;
        }
        let tokens = self.lexed.tokens();
        let mut last = index;
        while tokens
            .get(last + 1)
            .is_some_and(|token| is_symbol_token(token.kind()))
        {
            last += 1;
        }
        let symbol: Vec<Token> = tokens.get(index..=last).unwrap_or_default().to_vec();
        self.start_node(SyntaxKind::OperatorSymbol);
        self.bump_through(last);
        self.finish_node();
        if let Some(reason) = self.invalid_symbol_reason(&symbol) {
            let end = symbol.last().unwrap_or(&first).range().end();
            let range = TextRange::new(first.range().start(), end);
            let text: String = symbol
                .iter()
                .map(|token| self.lexed.token_text(*token))
                .collect();
            if !std::mem::replace(&mut self.header_reported, true) {
                self.diagnostics.push(
                    Diagnostic::error(format!("invalid operator symbol {}", quote(&text)))
                        .with_code(codes::INVALID_OPERATOR_SYMBOL)
                        .with_primary_label_message(self.span(range), "not one operator symbol")
                        .with_note(reason)
                        .with_note(RUN_NOTE),
                );
            }
        }
        true
    }

    /// Why the symbol tokens `symbol` are not one allowed run (decision
    /// 0032, §5), as the note of `E0076`, or `None` if they are one.
    fn invalid_symbol_reason(&self, symbol: &[Token]) -> Option<String> {
        if let [token] = symbol
            && token.kind() == SyntaxKind::Punct
            && is_operator_run(self.lexed.token_text(*token))
        {
            return None;
        }
        for &token in symbol {
            let text = self.lexed.token_text(token);
            if token.kind() != SyntaxKind::Punct {
                return Some(format!(
                    "{} is a built-in token and cannot be part of an operator",
                    quote(text)
                ));
            }
            if !text.starts_with(is_run_character) {
                return Some(format!(
                    "{} is reserved for built-in syntax and cannot be part of an operator",
                    quote(text)
                ));
            }
        }
        Some("`=`, `:` and `=>` are reserved for built-in syntax".to_owned())
    }

    /// Parses a precedence-group declaration, `[export] precedence <Name>
    /// [above <groups>] [below <groups>];` (decision 0032, §6); the next
    /// token is `precedence` or an `export` before it.
    ///
    /// Only the first problem is reported (`E0021`); after it, the tokens
    /// up to the next `;` (which is included) or synchronization point are
    /// skipped into an error node.
    fn precedence_decl(&mut self) {
        self.start_node(SyntaxKind::PrecedenceDecl);
        self.header_reported = false;
        self.report_generated(Shape::Precedence);
        self.bump_modifiers();
        // `precedence` and the name, which the shape guarantees.
        self.bump();
        self.bump();
        let mut lists = 0;
        let complete = loop {
            let found = self.peek();
            let word = found
                .filter(|token| token.kind() == SyntaxKind::Ident)
                .map(|token| self.lexed.token_text(token));
            match (found.map(Token::kind), word) {
                (Some(SyntaxKind::Semicolon), _) => {
                    self.bump();
                    break true;
                }
                (_, Some("above")) if lists == 0 => {
                    if !self.relation() {
                        break false;
                    }
                    lists = 1;
                }
                (_, Some("below")) if lists < 2 => {
                    if !self.relation() {
                        break false;
                    }
                    lists = 2;
                }
                (_, Some("above")) if lists == 2 => {
                    self.report_expected(
                        Flag::Header,
                        "`;`",
                        found,
                        Some("write `above` before `below`"),
                    );
                    break false;
                }
                _ => {
                    let expected = match lists {
                        0 => "`above`, `below` or `;`",
                        1 => "`,`, `below` or `;`",
                        _ => "`,` or `;`",
                    };
                    self.report_expected(Flag::Header, expected, found, None);
                    break false;
                }
            }
        };
        if !complete {
            self.skip_import_rest();
        }
        self.finish_node();
    }

    /// Parses `above` or `below`, the next token, and its group list into a
    /// [`SyntaxKind::PrecedenceRelation`] node, `group_list = qualified_name
    /// , { "," , qualified_name } , [ "," ] ;` (decision 0032, §6). A
    /// trailing comma ends the list before `;`, `above` or `below`. Returns
    /// `false` after a problem.
    fn relation(&mut self) -> bool {
        self.start_node(SyntaxKind::PrecedenceRelation);
        self.bump();
        let mut complete = self.qualified_name("a precedence group");
        while complete && self.peek_kind() == Some(SyntaxKind::Comma) {
            self.bump();
            let ends = self.peek().is_some_and(|token| {
                token.kind() == SyntaxKind::Semicolon
                    || (token.kind() == SyntaxKind::Ident
                        && matches!(self.lexed.token_text(token), "above" | "below"))
            });
            if ends {
                break;
            }
            complete = self.qualified_name("a precedence group");
        }
        self.finish_node();
        complete
    }

    /// Parses the prelude directive, `prelude = true|false;` (decision
    /// 0033, §8), whose shape is next.
    ///
    /// A directive after another item of the file (`E0021`, ``the prelude
    /// directive must be the first item of the file``) is still applied; a
    /// second one (`E0021`, ``the prelude directive can appear only
    /// once``) is not. In generated code it is `E0083` (a grammar
    /// declaration in generated code, decision 0034, §9). A value other than `true` or `false`, and a
    /// missing `;`, are reported (`E0021`), and the tokens up to the next
    /// `;` (which is included) or synchronization point are skipped into an
    /// error node.
    pub(super) fn prelude_directive(&mut self) {
        let Some(keyword) = self.peek() else {
            return;
        };
        let span = self.span(keyword.range());
        self.header_reported = false;
        if self.report_generated(Shape::Prelude) {
            // Reported as generated code only.
        } else if let Some(first) = self.first_prelude {
            self.diagnostics.push(
                Diagnostic::error("the prelude directive can appear only once")
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_primary_label_message(span, "second prelude directive")
                    .with_secondary_label(self.span(first.range()), "first written here"),
            );
        } else if self.first_item.is_some() {
            self.diagnostics.push(
                Diagnostic::error("the prelude directive must be the first item of the file")
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_primary_label_message(span, "not the first item")
                    .with_help("move it before the imports"),
            );
        }
        if self.first_prelude.is_none() {
            self.first_prelude = Some(keyword);
        }
        self.start_node(SyntaxKind::PreludeDirective);
        // `prelude` and `=`, which the shape guarantees.
        self.bump();
        self.bump();
        let found = self.peek();
        let complete = if found
            .is_some_and(|token| matches!(token.kind(), SyntaxKind::TrueKw | SyntaxKind::FalseKw))
        {
            self.bump();
            self.expect_kind(SyntaxKind::Semicolon, "`;`")
        } else {
            self.report_expected(Flag::Header, "`true` or `false`", found, None);
            false
        };
        if !complete {
            self.skip_import_rest();
        }
        self.finish_node();
    }

    /// Parses the operator part of an operator import, `"operator" , RUN`,
    /// whose `operator` is the next token, into a
    /// [`SyntaxKind::ImportOperator`] node (decision 0033, §10). Returns
    /// whether the import may continue with its `;`.
    pub(super) fn import_operator(&mut self) -> bool {
        self.start_node(SyntaxKind::ImportOperator);
        self.bump();
        let symbol = self.operator_symbol();
        self.finish_node();
        symbol
    }

    /// Whether the next tokens, right after the `::` of an import, are
    /// `operator` directly followed by a run: an operator import (decision
    /// 0033, §10).
    pub(super) fn at_import_operator(&self) -> bool {
        let mut tokens = self.non_trivia();
        let (Some(word), Some(symbol)) = (tokens.next(), tokens.next()) else {
            return false;
        };
        word.kind() == SyntaxKind::Ident
            && self.lexed.token_text(word) == "operator"
            && symbol.kind() == SyntaxKind::Punct
            && self.lexed.token_text(symbol).starts_with(is_run_character)
    }

    /// Reports an operator or precedence declaration of `shape` among the
    /// members of a class (`E0021`, decision 0032, §5), labeled on its first
    /// word after the modifiers, and skips it up to its `;` (which is
    /// included), the next member keyword or the `}` that closes the
    /// class. In generated code, it is `E0083` instead (a grammar
    /// declaration in generated code, decision 0034, §9).
    pub(super) fn misplaced_declaration(&mut self, shape: Shape) {
        let [word, _] = self.after_modifiers();
        let plural = shape.plural().unwrap_or("declarations");
        if let Some(word) = word {
            let span = self.span(word.range());
            let diagnostic = if self.tokens == Tokens::Injected {
                codes::grammar_in_generated_code(shape.generated_message(), span)
            } else {
                Diagnostic::error(format!(
                    "{plural} are only allowed at the top level of a file"
                ))
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(span, "not at the top level")
            };
            self.diagnostics.push(diagnostic);
        }
        self.start_node(SyntaxKind::ErrorNode);
        self.bump_modifiers();
        self.bump();
        self.skip_member_rest(false);
        self.finish_node();
    }
}

/// Whether a token of `kind` can be part of an operator symbol: a
/// [`SyntaxKind::Punct`] or a fixed symbol token (`::`, `~>`, decision 0032,
/// §5).
const fn is_symbol_token(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Punct | SyntaxKind::ColonColon | SyntaxKind::Arrow
    )
}
