//! Where an import goes in a file (decision 0028-ide-semantic-services,
//! §10; decision 0033, §11): the position and the text of the insertion that
//! the suggested edit of an import help makes, for a name import such as
//! `import shapes::Point;` and for an operator import such as `import
//! digits::operator <>;`.
//!
//! **Where the import goes**: in sorted position by the order of decision
//! 0025-modules-imports-and-the-scheduler, §18, before the first import
//! whose path sorts after it, together with the comments that move with
//! that import when the formatter sorts; otherwise after the last import's
//! line. Without imports, it goes before the first declaration or `init`
//! and the comments that directly touch it, after the file header (the
//! comments up to the last blank line before the first declaration, as the
//! formatter's `backseat-fmt/src/imports.rs` defines it), followed by one
//! blank line (owner answer 1 on #411). A prelude directive at the start of
//! the file (decision 0033, §8) stays before the imports. An operator
//! import sorts with `operator <symbol>` as its last segment (decision
//! 0033, §15). The edit inserts text only; it does not reorder or format
//! anything else.

use std::cmp::Ordering;

use backseat_base::{FileId, TextSize, compare_paths};

use crate::{SyntaxKind, Token, lex};

/// The byte offset in `text`, the text of `file`, at which the import of
/// `path` goes, and the text to insert there.
///
/// The text is `import a::b::Name;` with the line breaks around it. For an
/// operator import, the last segment of
/// `path` is `operator <>`. `None` if the text cannot be lexed or has no
/// import and no declaration.
///
/// ```
/// use backseat_base::SourceMap;
/// use backseat_syntax::import_insertion;
///
/// let mut sources = SourceMap::new();
/// let text = "import a::x;\n\nfunction f() {}\n";
/// let file = sources.add("main.bs", text)?;
/// let (offset, inserted) = import_insertion(file, text, &["digits", "operator <>"]).unwrap();
/// assert_eq!(u32::from(offset), 13);
/// assert_eq!(inserted, "import digits::operator <>;\n");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn import_insertion(file: FileId, text: &str, path: &[&str]) -> Option<(TextSize, String)> {
    insertion(file, text, path).map(|(offset, inserted)| (TextSize::new(offset), inserted))
}

/// An import of the file's import section, as the tokens show it.
struct Written {
    /// The index of its `import` token.
    first: usize,
    /// The index of its last token: the `;`, or the last token of its path
    /// if it has no `;`.
    last: usize,
    /// The names of its path; the operator part of an operator import is
    /// its last segment, `operator <>`.
    path: Vec<String>,
}

/// The byte offset in `text`, the text of `file`, at which the import of
/// `path` goes, and the text to insert there.
fn insertion(file: FileId, text: &str, path: &[&str]) -> Option<(u32, String)> {
    let lexed = lex(file, text).ok()?;
    let tokens = lexed.tokens();
    let token_text = |index: usize| {
        tokens
            .get(index)
            .map_or("", |&token| lexed.token_text(token))
    };
    let (imports, first_item) = import_section(tokens, token_text);
    // The line break of the file: `\r\n` if the file uses it.
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let import = format!("import {};", path.join("::"));
    let start = |index: usize| tokens.get(index).map(|token| token.range().start());
    let next = imports
        .iter()
        .position(|written| compare_paths(&written.path, path) == Ordering::Greater);
    match (next, imports.last()) {
        (Some(index), _) => {
            let block = match index
                .checked_sub(1)
                .and_then(|previous| imports.get(previous))
            {
                Some(previous) => {
                    let first = imports.get(index).map_or(0, |written| written.first);
                    leading_after(tokens, token_text, previous.last, first)
                }
                None => leading_block(tokens, token_text, imports.first()?.first),
            };
            let offset = line_start_before(text, start(block)?);
            Some((offset, format!("{import}{newline}")))
        }
        (None, Some(last)) => Some(after_line(tokens, token_text, last.last, &import, newline)),
        (None, None) => {
            let block = leading_block(tokens, token_text, first_item?);
            let offset = line_start_before(text, start(block)?);
            Some((offset, format!("{import}{newline}{newline}")))
        }
    }
}

/// The imports before the first declaration of the file with the tokens
/// `tokens`, and the index of the first token of that declaration (or of
/// `init`); `None` if the file has none.
fn import_section<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
) -> (Vec<Written>, Option<usize>) {
    let significant = |index: usize| {
        (index..tokens.len()).find(|&at| {
            tokens
                .get(at)
                .is_some_and(|token| !token.kind().is_trivia())
        })
    };
    let mut imports = Vec::new();
    let mut index = 0;
    // A prelude directive at the start stays before the imports (decision
    // 0033, §8, §15).
    if let Some(first) = significant(0)
        && tokens.get(first).map(|token| token.kind()) == Some(SyntaxKind::Ident)
        && token_text(first) == "prelude"
        && significant(first + 1).is_some_and(|at| token_text(at) == "=")
    {
        index = first + 1;
        while let Some(at) = significant(index) {
            index = at + 1;
            if tokens.get(at).map(|token| token.kind()) == Some(SyntaxKind::Semicolon) {
                break;
            }
        }
    }
    loop {
        let Some(first) = significant(index) else {
            return (imports, None);
        };
        if tokens.get(first).map(|token| token.kind()) != Some(SyntaxKind::ImportKw) {
            return (imports, Some(first));
        }
        let mut written = Written {
            first,
            last: first,
            path: Vec::new(),
        };
        index = first + 1;
        while let Some(at) = significant(index) {
            let operator = token_text(at) == "operator"
                && significant(at + 1).is_some_and(|symbol| {
                    tokens.get(symbol).map(|token| token.kind()) == Some(SyntaxKind::Punct)
                });
            match tokens.get(at).map(|token| token.kind()) {
                Some(SyntaxKind::Ident) if operator => {
                    // An operator import: `operator <>` is its last segment.
                    if let Some(symbol) = significant(at + 1) {
                        written
                            .path
                            .push(format!("operator {}", token_text(symbol)));
                        written.last = symbol;
                        index = symbol + 1;
                        continue;
                    }
                }
                Some(SyntaxKind::Ident) => written.path.push(token_text(at).to_owned()),
                Some(SyntaxKind::ColonColon) => {}
                Some(SyntaxKind::Semicolon) => {
                    written.last = at;
                    index = at + 1;
                    break;
                }
                // An erroneous import ends before the token that does not
                // belong to it.
                _ => break,
            }
            written.last = at;
            index = at + 1;
        }
        imports.push(written);
    }
}

/// The index of the first token of the comments that move with the item
/// starting at the token `item`, the first import or the first declaration:
/// the comments before it that no blank line separates from it (the rest is
/// the file header). The item itself if there are none.
fn leading_block<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    item: usize,
) -> usize {
    let mut block = item;
    let mut index = item;
    while let Some(previous) = index.checked_sub(1) {
        match tokens.get(previous).map(|token| token.kind()) {
            Some(SyntaxKind::Whitespace) if newlines(token_text(previous)) >= 2 => break,
            Some(SyntaxKind::Whitespace) => {}
            Some(SyntaxKind::LineComment | SyntaxKind::BlockComment) => block = previous,
            _ => break,
        }
        index = previous;
    }
    block
}

/// The index of the first token of the comments that move with the import
/// starting at the token `item`, whose previous import ends with the token
/// `previous`: the comments after the line of the previous import, which
/// keeps the comments on its line. The import itself if there are none.
fn leading_after<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    previous: usize,
    item: usize,
) -> usize {
    let line_end = (previous + 1..item).find(|&index| {
        tokens.get(index).map(|token| token.kind()) == Some(SyntaxKind::Whitespace)
            && newlines(token_text(index)) > 0
    });
    line_end
        .and_then(|end| {
            (end..item).find(|&index| {
                matches!(
                    tokens.get(index).map(|token| token.kind()),
                    Some(SyntaxKind::LineComment | SyntaxKind::BlockComment)
                )
            })
        })
        .unwrap_or(item)
}

/// Where `import` goes after the import ending with the token `last`, and
/// the text to insert: at the start of the next line, after the comments on
/// the import's line; directly after the import, on a line of its own, if
/// no line break follows before the next token or the end.
fn after_line<'a>(
    tokens: &[Token],
    token_text: impl Fn(usize) -> &'a str,
    last: usize,
    import: &str,
    newline: &str,
) -> (u32, String) {
    for index in last + 1..tokens.len() {
        let Some(token) = tokens.get(index) else {
            break;
        };
        if !token.kind().is_trivia() {
            break;
        }
        if token.kind() == SyntaxKind::Whitespace
            && let Some(at) = token_text(index).find('\n')
        {
            let offset = u32::from(token.range().start()) + to_u32(at) + 1;
            return (offset, format!("{import}{newline}"));
        }
    }
    let end = tokens
        .get(last)
        .map_or(0, |token| u32::from(token.range().end()));
    (end, format!("{newline}{import}"))
}

/// The number of line breaks in the whitespace `text`.
fn newlines(text: &str) -> usize {
    text.matches('\n').count()
}

/// The start of the line of `offset` in `text` if only spaces and tabs
/// precede it on its line, else `offset`.
fn line_start_before(text: &str, offset: TextSize) -> u32 {
    let offset = u32::from(offset);
    let before = text.get(..offset as usize).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let indentation = before.get(line_start..).unwrap_or_default();
    if indentation.chars().all(|c| c == ' ' || c == '\t') {
        to_u32(line_start)
    } else {
        offset
    }
}

/// `value` as `u32`; offsets of a lexed text fit (it is at most `u32::MAX`
/// bytes long).
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
