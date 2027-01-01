//! The layout of a token-sequence literal `` `{ … }` `` (decision 0008, §4, amended for #204 and
//! by decision 0021, §15).
//!
//! The contents of a literal are unparsed tokens (decision 0016, §1). The formatter parses them
//! on their own with the shared parser, in the parse mode in which each splice `$(…)` of the
//! literal is a unit where an expression, a type or a name may stand
//! ([`backseat_syntax::parse_with_splices`]), with the operator set of the module in which the
//! literal is written (decision 0032, §17, "Literal contents"), the environment of the
//! enclosing text. If they parse as a source file without
//! diagnostics, they are declarations, and they are formatted by the rules of a file, one level
//! deeper than the line that opens the literal, with the `` }` `` on its own line at that
//! line's level; contents without any element give `` `{ }` ``. Imports among them are formatted
//! and sorted like those of a file (decision 0025, §18). Otherwise, if they parse as
//! class members without diagnostics, they are formatted by the rules of a class body, at the
//! same level (decision 0020, §12). Anything else (a fragment such as `` `{ PORT }` ``, contents
//! with syntax errors, a splice in another position) is kept as written, except that line
//! endings become LF and trailing whitespace is removed from its lines (§2). Nothing is
//! executed, and the splices are not evaluated.

use backseat_syntax::{Fragment, SyntaxNode};

use crate::class;
use crate::input::{Element, Input};
use crate::plan;
use crate::writer::Writer;

/// The number of nested literals whose contents are still formatted. The contents of a literal
/// inside this many enclosing literals are kept as written, so that the formatter's recursion
/// stays bounded on hostile input.
pub(crate) const MAX_DEPTH: usize = 16;

/// The opening delimiter of a literal.
const OPEN: &str = "`{";

/// The closing delimiter of a literal.
const CLOSE: &str = "}`";

/// The layout of a literal.
#[derive(Debug)]
pub(crate) enum Literal<'a> {
    /// Contents that parse without diagnostics and contain no element: `` `{ }` ``.
    Empty,
    /// Contents that parse as declarations or as class members without diagnostics; they are
    /// formatted.
    Formatted {
        /// The text of the contents, between `` `{ `` and `` }` ``.
        text: &'a str,
        /// The root of the CST of the contents: a source file, or a class body without braces
        /// for class members.
        root: SyntaxNode,
        /// Whether the contents are class members.
        members: bool,
        /// The column of the input at which the contents start.
        first_column: usize,
    },
    /// Any other contents: the literal's text with LF line endings and without trailing
    /// whitespace on its lines.
    Verbatim(String),
}

impl<'a> Literal<'a> {
    /// Classifies the literal `element` of `input`, inside `depth` enclosing literals.
    ///
    /// The contents are tried as declarations, then as class members (decision 0021, §15);
    /// contents that parse both ways are declarations.
    pub(crate) fn new(input: &Input<'a>, element: &Element<'a>, depth: usize) -> Self {
        let parse = |text: &str, fragment: Fragment| {
            let parse = backseat_syntax::parse_with_splices(
                input.file(),
                text,
                fragment,
                input.environment(),
            )
            .ok()?;
            let root = parse.syntax();
            (parse.diagnostics().is_empty() && plan::silent_stops(&root).next().is_none())
                .then_some(root)
        };
        let parsed = element
            .text
            .strip_prefix(OPEN)
            .and_then(|text| text.strip_suffix(CLOSE))
            .filter(|_| depth < MAX_DEPTH)
            .and_then(|text| {
                parse(text, Fragment::Declarations)
                    .map(|root| (text, root, false))
                    .or_else(|| parse(text, Fragment::Members).map(|root| (text, root, true)))
            });
        match parsed {
            Some((text, _, _)) if text.trim_matches([' ', '\t', '\r', '\n']).is_empty() => {
                Self::Empty
            }
            Some((text, root, members)) => Self::Formatted {
                text,
                root,
                members,
                first_column: input.column(element.start()) + OPEN.chars().count(),
            },
            None => Self::Verbatim(normalize_line_ends(element.text)),
        }
    }

    /// The width of the literal's first output line in columns, and whether a line break
    /// follows it inside the literal.
    pub(crate) fn first_line(&self) -> (usize, bool) {
        match self {
            Self::Empty => (OPEN.len() + 1 + CLOSE.len(), false),
            Self::Formatted { .. } => (OPEN.len(), true),
            Self::Verbatim(text) => match text.split_once('\n') {
                Some((first, _)) => (first.chars().count(), true),
                None => (text.chars().count(), false),
            },
        }
    }

    /// Writes the literal.
    pub(crate) fn write(&self, writer: &mut Writer<'_, '_>) {
        match self {
            Self::Empty => {
                writer.text(OPEN);
                writer.text(" ");
                writer.text(CLOSE);
            }
            Self::Formatted {
                text,
                root,
                members,
                first_column,
            } => {
                let level = writer.line_level();
                writer.text(OPEN);
                writer.line_break(level + 1, false);
                let input = Input::new(
                    writer.input().file(),
                    text,
                    root,
                    *first_column,
                    writer.input().environment(),
                );
                let mut nested = Writer::nested(&input, writer);
                if *members {
                    let items = plan::plan_members(&input, root, &[]);
                    class::write_members(&mut nested, &items, 0, None);
                } else {
                    let plan = plan::plan(&input, root, &[]);
                    crate::write_items(&mut nested, &plan);
                }
                writer.append(&nested);
                writer.line_break(level, false);
                writer.text(CLOSE);
            }
            Self::Verbatim(text) => writer.lines(text),
        }
    }
}

/// `text` with `\r\n` replaced by `\n` and trailing spaces and tabs removed from every line.
fn normalize_line_ends(text: &str) -> String {
    text.split('\n')
        .map(crate::writer::trim_line_end)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends_are_normalized() {
        assert_eq!(
            normalize_line_ends("`{ a \t\r\n\r\n  b }`"),
            "`{ a\n\n  b }`"
        );
        assert_eq!(normalize_line_ends("`{ a }`"), "`{ a }`");
    }
}
