//! Checks of the guarantees of decision 0008, §9, shared by the test targets.

use backseat_base::SourceMap;
use backseat_fmt::{Formatted, OperatorEnvironment};
use backseat_syntax::{SyntaxKind, lex};

/// Formats `text` as the file `test.bs` with the empty operator environment.
pub(crate) fn format(text: &str) -> Formatted {
    format_with(text, &OperatorEnvironment::new())
}

/// Formats `text` as the file `test.bs` with the operator environment `environment`.
pub(crate) fn format_with(text: &str, environment: &OperatorEnvironment) -> Formatted {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    backseat_fmt::format(file, text, environment).unwrap()
}

/// The tokens of `text`: kind and text.
fn tokens(text: &str) -> Vec<(SyntaxKind, String)> {
    let file = SourceMap::new().add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), lexed.token_text(*token).to_owned()))
        .collect()
}

/// The non-trivia tokens of `text` without every `,` that is directly followed by `)`.
fn significant_tokens(text: &str) -> Vec<(SyntaxKind, String)> {
    let tokens: Vec<_> = tokens(text)
        .into_iter()
        .filter(|(kind, _)| !kind.is_trivia())
        .collect();
    tokens
        .iter()
        .enumerate()
        .filter(|(index, (kind, _))| {
            !(*kind == SyntaxKind::Comma
                && tokens
                    .get(index + 1)
                    .is_some_and(|(next, _)| *next == SyntaxKind::RParen))
        })
        .map(|(_, token)| token.clone())
        .collect()
}

/// Whether `text` contains the keyword `import`.
fn has_import(text: &str) -> bool {
    tokens(text)
        .iter()
        .any(|(kind, _)| *kind == SyntaxKind::ImportKw)
}

/// `tokens` with every import, from `import` to its `;`, moved to the end, the imports sorted:
/// equal for two texts whose tokens differ only in the order of their imports.
fn without_import_order(tokens: Vec<(SyntaxKind, String)>) -> Vec<(SyntaxKind, String)> {
    let mut rest = Vec::new();
    let mut imports: Vec<Vec<(SyntaxKind, String)>> = Vec::new();
    let mut in_import = false;
    for token in tokens {
        if token.0 == SyntaxKind::ImportKw {
            imports.push(Vec::new());
            in_import = true;
        }
        if in_import {
            let ends = token.0 == SyntaxKind::Semicolon;
            imports.last_mut().unwrap().push(token);
            in_import = !ends;
        } else {
            rest.push(token);
        }
    }
    imports.sort();
    rest.extend(imports.into_iter().flatten());
    rest
}

/// The comment texts of `text`, normalized as in decision 0008, §9.3.
fn comments(text: &str) -> Vec<String> {
    tokens(text)
        .into_iter()
        .filter(|(kind, _)| matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment))
        .map(|(_, comment)| {
            comment
                .replace("\r\n", "\n")
                .split('\n')
                .enumerate()
                .map(|(index, line)| {
                    let line = line.trim_end_matches([' ', '\t']);
                    if index == 0 {
                        line
                    } else {
                        line.trim_start_matches([' ', '\t'])
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

/// The messages of the diagnostics of `formatted`.
fn messages(formatted: &Formatted) -> Vec<String> {
    formatted
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect()
}

/// Asserts that every `,` before a `)` in `output` outside its verbatim regions ends its line
/// apart from comments (it belongs to a split argument list).
fn assert_added_commas_end_lines(output: &str, verbatim: &Formatted) {
    let tokens = tokens(output);
    let mut offset = 0;
    let mut starts = Vec::new();
    for (_, text) in &tokens {
        starts.push(offset);
        offset += text.len();
    }
    let in_verbatim = |start: usize| {
        verbatim
            .verbatim_regions()
            .iter()
            .any(|region| usize::from(region.start()) <= start && start < usize::from(region.end()))
    };
    for (index, (kind, _)) in tokens.iter().enumerate() {
        if *kind != SyntaxKind::Comma || in_verbatim(starts[index]) {
            continue;
        }
        let mut rest = tokens[index + 1..].iter();
        let next = rest.clone().find(|(kind, _)| !kind.is_trivia());
        if next.is_none_or(|(kind, _)| *kind != SyntaxKind::RParen) {
            continue;
        }
        let ends_line = rest
            .find(|(kind, text)| {
                !(matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment)
                    || (*kind == SyntaxKind::Whitespace && !text.contains('\n')))
            })
            .is_none_or(|(kind, text)| *kind == SyntaxKind::Whitespace && text.contains('\n'));
        assert!(
            ends_line,
            "`,` before `)` does not end its line in:\n{output}"
        );
    }
}

/// Asserts the output form of decision 0008, §9.5 for the output of a file without errors.
fn assert_output_form(output: &str) {
    assert!(output.ends_with('\n'), "no final newline:\n{output:?}");
    assert!(!output.contains('\r'), "CR in:\n{output:?}");
    if output != "\n" {
        assert!(
            !output.starts_with('\n'),
            "blank line at the start:\n{output:?}"
        );
        assert!(
            !output.ends_with("\n\n"),
            "blank line at the end:\n{output:?}"
        );
    }
    for line in output.lines() {
        assert_eq!(
            line,
            line.trim_end_matches([' ', '\t']),
            "trailing whitespace:\n{output:?}"
        );
    }
    // Tabs are allowed in comments and in the contents of token-sequence literals, which are
    // kept as written unless they are formatted (amendment of 2026-12-15 for #204).
    let mut literal_depth = 0_usize;
    for (kind, text) in tokens(output) {
        if kind == SyntaxKind::TokensOpen {
            literal_depth += 1;
        } else if kind == SyntaxKind::TokensClose {
            literal_depth = literal_depth.saturating_sub(1);
        } else if literal_depth == 0
            && !matches!(kind, SyntaxKind::LineComment | SyntaxKind::BlockComment)
        {
            assert!(!text.contains('\t'), "tab outside comments:\n{output:?}");
        }
    }
}

/// Asserts the guarantees of decision 0008, §9 for the input `input` and returns its formatted
/// text, formatted with the empty operator environment.
pub(crate) fn assert_guarantees(input: &str) -> String {
    assert_guarantees_with(input, &OperatorEnvironment::new())
}

/// Asserts the guarantees of decision 0008, §9 for the input `input`, formatted with the
/// operator environment `environment`, and returns its formatted text.
pub(crate) fn assert_guarantees_with(input: &str, environment: &OperatorEnvironment) -> String {
    let first = format_with(input, environment);
    let output = first.text();
    let second = format_with(output, environment);

    // 1. Idempotence.
    assert_eq!(
        second.text(),
        output,
        "not idempotent for input:\n{input:?}"
    );

    // 2. Non-trivia tokens, modulo trailing commas and the order of imports (decision 0025,
    // §18).
    assert_eq!(
        without_import_order(significant_tokens(output)),
        without_import_order(significant_tokens(input)),
        "tokens changed for input:\n{input:?}"
    );
    assert_added_commas_end_lines(output, &second);

    // 3. Comments, in order unless imports were sorted (comments move with their imports).
    let (mut output_comments, mut input_comments) = (comments(output), comments(input));
    if output_comments != input_comments && has_import(input) {
        output_comments.sort();
        input_comments.sort();
    }
    assert_eq!(
        output_comments, input_comments,
        "comments changed for input:\n{input:?}"
    );

    // 4. Verbatim regions and diagnostics.
    let mut search_from = 0;
    for region in first.verbatim_regions() {
        let text = input
            .get(usize::from(region.start())..usize::from(region.end()))
            .unwrap();
        let found = output
            .get(search_from..)
            .unwrap()
            .find(text)
            .unwrap_or_else(|| {
                panic!("verbatim region {text:?} missing in:\n{output:?}\ninput:\n{input:?}")
            });
        search_from += found + text.len();
    }
    assert_eq!(
        messages(&second),
        messages(&first),
        "diagnostics changed for input:\n{input:?}"
    );

    // 5. Output form, unless the input has errors. A body that stops silently at an operator
    // of an error group (decision 0032, §7) is kept as written without a diagnostic.
    if first.diagnostics().is_empty() && first.verbatim_regions().is_empty() {
        assert_output_form(output);
    }
    output.to_owned()
}
