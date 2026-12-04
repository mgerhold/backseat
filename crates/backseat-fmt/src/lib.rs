//! The source formatter of the Backseat language: [`format()`] turns a source text into its
//! formatted text, following decision record 0008 (`docs/decisions/0008-formatting-rules.md`),
//! which is authoritative.
//!
//! The formatter works on the lossless CST of `backseat-syntax`, runs no semantic analysis and
//! builds without LLVM. It has no configuration.
//!
//! # Rules in short
//!
//! - Four spaces per indentation level, LF line endings, no trailing whitespace (also inside
//!   comments), exactly one final `\n`; a file without elements becomes a single `\n`.
//! - Exactly one blank line between functions; no blank lines at the start and end of the file;
//!   blank lines next to comments or after the `;` of a statement become exactly one, except
//!   directly after `{` or `(` and before `}` or `)`.
//! - `function name() ~> Type {`, a multi-line body (`{ }` if it is truly empty), `f(a, b)`.
//! - `comptime expression` and `comptime let name = initializer;` (decision 0009): each
//!   statement on its own line at the body's indentation, the tail expression on its own line;
//!   a blank line after a statement is kept as exactly one. Comments inside these constructs
//!   are in continuation positions, as in a header.
//! - Comments keep their position: own-line comments are re-indented, trailing comments follow
//!   their code after one space, inline comments get one space on each side. A comment after
//!   `{` (or after the `(` of a call with arguments) moves to the next line; an inline comment
//!   at a layout line break moves with the next element, except before `}` and `)`. Where a
//!   comment forces a line break that the layout does not have, the code continues on a
//!   continuation line one level deeper; line comments and multi-line block comments always end
//!   their line. The lines of a multi-line block comment move together with its first line. In
//!   a comment-only body, each comment is on its own line.
//! - Lines are at most 100 columns wide (in Unicode scalar values, trailing comments not
//!   counted) where calls can be split: calls are split from the outermost inwards, one argument
//!   per line with a trailing comma and the `)` on its own line. The `,`, `(` or `;` that
//!   follows a call is counted; there is no line break after `comptime` or `=`. An author's
//!   trailing comma, or a comment that forces a line break inside the argument list, keeps the
//!   call split.
//!
//! # Syntax errors
//!
//! Only functions without lexical or syntax diagnostics are formatted. A function is erroneous
//! if a label of a diagnostic overlaps it or its leading comments (the own-line comments
//! directly above it, up to a blank line). Erroneous functions, stray tokens and comments with
//! a diagnostic outside functions are kept byte-for-byte together with the whitespace around
//! them, in **verbatim regions** ([`Formatted::verbatim_regions`]), which are exempt from all
//! rules above.
//!
//! # Guarantees
//!
//! For every input text `x`, with `fmt` the formatted text of `x`:
//!
//! - **Idempotence:** formatting `fmt` gives `fmt` again.
//! - **Tokens:** the non-trivia tokens of `fmt` are those of `x`, except for `,` tokens added
//!   before the `)` of split argument lists.
//! - **Comments:** the comment texts are unchanged except for whitespace at the ends of lines
//!   and at the starts of lines after the first.
//! - **Verbatim regions** of `x` occur unchanged and in order in `fmt`, and the diagnostics of
//!   `fmt` have the same messages as those of `x`.
//! - **No panics.**
//!
//! # Example
//!
//! ```
//! use backseat_base::SourceMap;
//!
//! let text = "function answer()~>I32{42}\nfunction main() ~> I32 { answer( ) }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("answer.bs", text)?;
//!
//! let formatted = backseat_fmt::format(file, text)?;
//! assert!(formatted.diagnostics().is_empty());
//! assert_eq!(
//!     formatted.text(),
//!     "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n"
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod function;
mod input;
mod plan;
mod writer;

use backseat_base::{FileId, TextRange};
use backseat_diagnostics::Diagnostics;
pub use backseat_syntax::TextTooLargeError;

use crate::input::Input;
use crate::plan::TopItem;
use crate::writer::{Gap, GapItem, Writer};

/// The result of formatting a source text: the formatted text, the lexical and syntax
/// diagnostics of the input and the verbatim regions that were kept unchanged.
#[derive(Clone, Debug)]
pub struct Formatted {
    /// The formatted text.
    text: String,
    /// The lexical and syntax diagnostics of the input.
    diagnostics: Diagnostics,
    /// The ranges of the input that were copied unchanged, in order.
    verbatim_regions: Vec<TextRange>,
}

impl Formatted {
    /// The formatted text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The formatted text, consuming the result.
    #[must_use]
    pub fn into_text(self) -> String {
        self.text
    }

    /// The lexical and syntax diagnostics of the input, as reported by the parser. If there are
    /// any, only the functions without errors were formatted.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// The verbatim regions: the byte ranges of the input that were copied unchanged into the
    /// formatted text because of syntax errors, in order. Empty if the input has none.
    #[must_use]
    pub fn verbatim_regions(&self) -> &[TextRange] {
        &self.verbatim_regions
    }
}

/// Formats `text`, the source text of `file` (decision 0008).
///
/// `file` is only used for the spans of the returned diagnostics.
///
/// # Errors
///
/// Returns [`TextTooLargeError`] if `text` is too large to be parsed (more than `u32::MAX`
/// bytes).
pub fn format(file: FileId, text: &str) -> Result<Formatted, TextTooLargeError> {
    let parse = backseat_syntax::parse(file, text)?;
    let root = parse.syntax();
    let input = Input::new(text, &root);
    let items = plan::plan(&input, &root, parse.diagnostics().as_slice());
    let verbatim_regions = items
        .iter()
        .filter_map(|item| match item {
            TopItem::Verbatim(range) => Some(*range),
            TopItem::Comment(_) | TopItem::Function(_) => None,
        })
        .collect();
    Ok(Formatted {
        text: write_file(&input, &items),
        diagnostics: parse.diagnostics().clone(),
        verbatim_regions,
    })
}

/// Writes the top-level items of a file (decision 0008, §2, §3 and §7).
fn write_file(input: &Input<'_>, items: &[TopItem]) -> String {
    let mut writer = Writer::new(input);
    // The comments and verbatim regions since the last function or the start of the file.
    let mut pending: Vec<GapItem> = Vec::new();
    // Whether the last function has been written, or `false` at the start of the file.
    let mut after_function = false;
    for item in items {
        match item {
            TopItem::Comment(index) => pending.push(GapItem::Comment(*index)),
            TopItem::Verbatim(range) => pending.push(GapItem::Verbatim(*range)),
            TopItem::Function(elements) => {
                let has_verbatim = pending
                    .iter()
                    .any(|item| matches!(item, GapItem::Verbatim(_)));
                let gap = if after_function && !has_verbatim {
                    Gap::between_functions()
                } else {
                    Gap::free()
                };
                let y_newlines = input.newlines_before(*elements.start());
                writer.gap(&pending, y_newlines, !after_function, &gap);
                pending.clear();
                function::write_function(&mut writer, *elements.start(), *elements.end());
                after_function = true;
            }
        }
    }
    writer.gap(&pending, None, !after_function, &Gap::free());
    let ends_verbatim = matches!(pending.last(), Some(GapItem::Verbatim(_)));
    if writer.is_empty() || !ends_verbatim {
        writer.final_newline();
    }
    writer.finish()
}
