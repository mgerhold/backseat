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
//! - Exactly one blank line between declarations (functions, extern declarations and
//!   compile-time blocks); no blank lines at the start and end of the file; blank lines next to
//!   comments or after the `;` of a statement become exactly one, except directly after `{` or
//!   `(` and before `}` or `)`.
//! - `function name() ~> Type {`, a multi-line body (`{ }` if it is truly empty), `f(a, b)`.
//! - Parameters `name: Type` (decision 0017, §9), laid out like the arguments of a call:
//!   `function f(a: I32, b: Unit) ~> I32 {`, or split with one parameter per line, a trailing
//!   comma and `) ~> Type {` at the declaration's level. A header is split only in its
//!   parameter list, measured with the whole header line up to its `{` or `;`; an empty list is
//!   never split.
//! - Extern declarations `unsafe extern function name(c: I32) ~> I32;`, a declaration like a
//!   function for blank lines, leading comments and syntax errors.
//! - Unsafe blocks `unsafe {` with contents laid out like a body, one level deeper than the
//!   line on which `unsafe` stands, and `}` at that line's level (`unsafe { }` if truly empty).
//!   The block stays where it is in an argument list and after `comptime` (`f(unsafe {`,
//!   `})`), is measured up to `unsafe {` in the width check, and does not force a call into
//!   the split layout.
//! - `comptime {` with contents laid out like a body (`comptime { }` if truly empty) and
//!   expression statements `expression;` (decision 0013, §8): whatever follows a `;` starts a
//!   new line.
//! - Classes (decision 0020, §12): `class Point {` with each member on its own line one level
//!   deeper and `}` alone at the class's level (`class P { }` if truly empty); the header is
//!   never split. Exactly one blank line around static functions and blocks in a class; between
//!   two fields, zero or one blank line as written. Fields `x: I32;`, never aligned; static
//!   functions and blocks are formatted like their module-level forms, one level deeper.
//! - Paths `Point::seen()` and `Outer(I32)::Make()::get()`, without spaces around `::`; the
//!   width of a call on the left of `::` counts everything up to the token after the path's
//!   last call. Calls in type positions are written like calls; in a field they are split by
//!   the width with the field's `;` following, in a header only when a trailing comma or a
//!   comment forces it.
//! - Anonymous classes `class { … }` have the class layout, one level deeper than the line on
//!   which `class` stands (also in a header and in a split parameter list), with `}` at that
//!   line's level followed directly by `)`, `,` or `;`. In the width check they are measured
//!   up to `class {` (`class { }` if truly empty), like an unsafe block.
//! - A token-sequence literal `` `{ … }` `` (decision 0016) whose contents parse as
//!   declarations without errors has them formatted by these rules, one level deeper than the
//!   line that opens it, with `` }` `` on its own line at that line's level (`` `{ }` `` if
//!   there are none); contents that parse as class members instead are formatted by the
//!   class-body rules (decision 0021, §15). The contents are parsed with each splice `$(…)` as
//!   one unit where an expression, a type or a name may stand; a splice is written
//!   `$(expression)` and never split. Other contents are kept as written, apart from LF line
//!   endings and trailing whitespace. A literal is measured up to its first line break in the
//!   width check. The contents are parsed, never executed; at most 16 nested literals are
//!   formatted.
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
//! Only declarations (functions, extern declarations, compile-time blocks and classes) without
//! lexical or syntax diagnostics are formatted. A declaration is erroneous if a label of a
//! diagnostic overlaps it or its leading comments (the own-line comments directly above it, up
//! to a blank line). Erroneous declarations, stray tokens and comments with a diagnostic outside
//! declarations are kept byte-for-byte together with the whitespace around them, in **verbatim
//! regions** ([`Formatted::verbatim_regions`]), which are exempt from all
//! rules above.
//!
//! In a class, only the erroneous members stay verbatim, with their leading comments, and the
//! rest of the class is formatted (decision 0020, §12); a stray-token run between members is
//! erroneous text. A diagnostic that overlaps only the class header (from `class` to `{`) or its
//! closing `}`, and an unclosed class, keep the whole class verbatim.
//!
//! # Guarantees
//!
//! For every input text `x`, with `fmt` the formatted text of `x`:
//!
//! - **Idempotence:** formatting `fmt` gives `fmt` again.
//! - **Output form** of an input without errors: LF line endings, no trailing whitespace, no
//!   tab outside comments and outside literal contents kept as written.
//! - **Tokens:** the non-trivia tokens of `fmt` are those of `x`, except for `,` tokens added
//!   before the `)` of split argument and parameter lists.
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

mod class;
mod function;
mod input;
mod literal;
mod plan;
mod writer;

use backseat_base::{FileId, TextRange};
use backseat_diagnostics::Diagnostics;
pub use backseat_syntax::TextTooLargeError;

use crate::input::Input;
use crate::plan::Item;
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
    /// any, only the declarations without errors were formatted.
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
    let input = Input::new(file, text, &root, 0);
    let items = plan::plan(&input, &root, parse.diagnostics().as_slice());
    let mut verbatim_regions = Vec::new();
    plan::verbatim_regions(&items, &mut verbatim_regions);
    Ok(Formatted {
        text: write_file(&input, &items),
        diagnostics: parse.diagnostics().clone(),
        verbatim_regions,
    })
}

/// Writes the top-level items of a file (decision 0008, §2, §3 and §7).
fn write_file(input: &Input<'_>, items: &[Item]) -> String {
    let mut writer = Writer::new(input);
    let ends_verbatim = matches!(items.last(), Some(Item::Verbatim(_)));
    write_items(&mut writer, items);
    if writer.is_empty() || !ends_verbatim {
        writer.final_newline();
    }
    writer.finish()
}

/// Writes the top-level items of a file or of the contents of a token-sequence literal, without
/// a final newline (decision 0008, §3 and §7).
pub(crate) fn write_items(writer: &mut Writer<'_, '_>, items: &[Item]) {
    let input = writer.input();
    // The comments and verbatim regions since the last declaration or the start of the file.
    let mut pending: Vec<GapItem> = Vec::new();
    // Whether the last declaration has been written, or `false` at the start of the file.
    let mut after_declaration = false;
    for item in items {
        match item {
            Item::Comment(index) => pending.push(GapItem::Comment(*index)),
            Item::Verbatim(range) => pending.push(GapItem::Verbatim(*range)),
            Item::Declaration(declaration) => {
                let has_verbatim = pending
                    .iter()
                    .any(|item| matches!(item, GapItem::Verbatim(_)));
                let gap = if after_declaration && !has_verbatim {
                    Gap::between_declarations(0)
                } else {
                    Gap::free(0, 0)
                };
                let y_newlines = input.newlines_before(*declaration.elements.start());
                writer.gap(&pending, y_newlines, !after_declaration, &gap);
                pending.clear();
                function::write_declaration(writer, declaration);
                after_declaration = true;
            }
        }
    }
    writer.gap(&pending, None, !after_declaration, &Gap::free(0, 0));
}
