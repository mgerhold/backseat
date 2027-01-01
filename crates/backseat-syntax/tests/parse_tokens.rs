//! The entry point for injected tokens (decision 0016 §5): `parse_tokens` parses the tokens of
//! a token-sequence literal, as lexed with their file, as a source file with both stages, and
//! reports its diagnostics at the tokens' places in the file.
#![cfg(test)]

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_syntax::{SyntaxKind, lex, parse, parse_tokens};

/// The file `text` and the contents of its first token-sequence literal: the offset of the
/// first token and the kinds and texts of the tokens between `` `{ `` and the `` }` `` that
/// closes it.
fn contents(sources: &mut SourceMap, text: &str) -> (Span, TextSize, Vec<(SyntaxKind, String)>) {
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let mut tokens = lexed.tokens().iter().copied();
    let open = tokens
        .find(|token| token.kind() == SyntaxKind::TokensOpen)
        .unwrap();
    let mut depth = 1_usize;
    let mut contents = Vec::new();
    for token in tokens {
        if token.kind() == SyntaxKind::TokensOpen {
            depth += 1;
        } else if token.kind() == SyntaxKind::TokensClose {
            depth -= 1;
        }
        if depth == 0 {
            break;
        }
        contents.push((token.kind(), lexed.token_text(token).to_owned()));
    }
    let span = Span::new(file, TextRange::default());
    (span, open.range().end(), contents)
}

/// The message and labeled text of each diagnostic of parsing the first literal of `text`.
fn diagnostics(text: &str) -> Vec<(String, String)> {
    let mut sources = SourceMap::new();
    let (span, start, tokens) = contents(&mut sources, text);
    let parse = parse_tokens(
        span.file(),
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    parse
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let label = diagnostic.primary_label().unwrap().span();
            (
                diagnostic.message().to_owned(),
                sources.resolve(label).unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn valid_declarations_parse_like_the_same_text_in_a_file() {
    let text = "comptime { inject(`{ function answer() ~> I32 { comptime 42 }\n// c\nfunction b() ~> Unit { } }`); }";
    let mut sources = SourceMap::new();
    let (span, start, tokens) = contents(&mut sources, text);
    let parse = parse_tokens(
        span.file(),
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert_eq!(parse.offset(), start);
    assert_eq!(parse.file(), span.file());
    assert!(parse.diagnostics().is_empty());
    // The CST is the CST of the same text parsed as a file, trivia included.
    let inner: String = tokens.iter().map(|(_, text)| text.as_str()).collect();
    let mut other = SourceMap::new();
    let file = other.add("inner.bs", inner.as_str()).unwrap();
    assert_eq!(parse.dump(), parse_with_file(file, &inner));
    assert_eq!(parse.syntax().to_string(), inner);
}

/// The CST dump of `text` parsed as the file `file`.
fn parse_with_file(file: backseat_base::FileId, text: &str) -> String {
    parse(file, text).unwrap().dump()
}

#[test]
fn syntax_errors_are_labeled_at_the_tokens_in_the_file() {
    // Structural stage.
    assert_eq!(
        diagnostics(
            "function emit() ~> Unit {\n    inject(`{ function answer() I32 { 42 } }`);\n}"
        ),
        [("expected `~>`, found `I32`".to_owned(), "I32".to_owned())]
    );
    // Expression stage.
    assert_eq!(
        diagnostics("comptime { inject(`{ function f() ~> I32 { 1 2 } }`); }"),
        [("expected `;` or `}`, found `2`".to_owned(), "2".to_owned())]
    );
    // Stray tokens at the top level.
    assert_eq!(
        diagnostics("comptime { inject(`{ 42 }`); }"),
        [(
            "expected a declaration, found `42`".to_owned(),
            "42".to_owned()
        )]
    );
}

/// The helps of each diagnostic of parsing the first literal of `text`.
fn helps(text: &str) -> Vec<Vec<String>> {
    let mut sources = SourceMap::new();
    let (span, start, tokens) = contents(&mut sources, text);
    let parse = parse_tokens(
        span.file(),
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.help().to_vec())
        .collect()
}

#[test]
fn helps_in_injected_tokens_do_not_suggest_a_compile_time_block() {
    // An injected compile-time block is not supported (decision 0016, §5), so the helps leave it
    // out (#373); in a file, they name it.
    assert_eq!(
        helps("comptime { inject(`{ 42 }`); }"),
        [vec![
            "a declaration starts with `function`, `unsafe extern function`, `class` or an \
             attribute `[[…]]`"
                .to_owned()
        ]]
    );
    assert_eq!(
        helps("comptime { inject(`{ comptime 42 }`); }"),
        [Vec::<String>::new()]
    );
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "42\ncomptime 42").unwrap();
    let parse = parse(file, "42\ncomptime 42").unwrap();
    let file_helps: Vec<Vec<String>> = parse
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.help().to_vec())
        .collect();
    assert_eq!(
        file_helps,
        [
            vec![
                "a declaration starts with `function`, `unsafe extern function`, `class`, \
                 `comptime` or an attribute `[[…]]`"
                    .to_owned()
            ],
            vec![
                "compile-time code among the declarations is a block: `comptime { … }`".to_owned()
            ],
        ]
    );
}

#[test]
fn secondary_labels_are_in_the_file_too() {
    let mut sources = SourceMap::new();
    let text = "comptime { inject(`{ function f() ~> I32 { comptime comptime 1 } }`); }";
    let (span, start, tokens) = contents(&mut sources, text);
    let parse = parse_tokens(
        span.file(),
        start,
        tokens.iter().map(|(kind, text)| (*kind, text.as_str())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    let [diagnostic] = parse.diagnostics().as_slice() else {
        panic!("one diagnostic expected: {:?}", parse.diagnostics());
    };
    assert_eq!(diagnostic.message(), "nested `comptime` is not allowed");
    let primary = diagnostic.primary_label().unwrap().span();
    assert_eq!(u32::from(primary.range().start()), 52);
    let [secondary] = diagnostic.secondary_labels() else {
        panic!("one secondary label expected");
    };
    assert_eq!(u32::from(secondary.span().range().start()), 43);
    assert_eq!(sources.resolve(primary).unwrap(), "comptime");
}

#[test]
fn no_tokens_parse_as_an_empty_file() {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "").unwrap();
    let parse = parse_tokens(
        file,
        TextSize::new(7),
        [],
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert!(parse.diagnostics().is_empty());
    assert_eq!(parse.syntax().to_string(), "");
}

#[test]
fn tokens_that_end_beyond_the_largest_file_are_rejected() {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "").unwrap();
    let error = parse_tokens(
        file,
        TextSize::new(u32::MAX - 1),
        [(SyntaxKind::Ident, "abc")],
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap_err();
    assert_eq!(error.text_len(), usize::try_from(u32::MAX).unwrap() + 2);
}
