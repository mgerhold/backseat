//! The layout of the members of a class (decision 0020, §12): the body of a declared or an
//! anonymous class between its braces, and the class members that are the contents of a
//! token-sequence literal (decision 0021, §15).
//!
//! Each member stands on its own line, one level deeper than the line on which the class's
//! `class` stands, and the `}` at that line's level. Exactly one blank line separates a static
//! function or a compile-time block from the member before and after it; between two fields,
//! the author's blank line is kept as one, and none is added. There is no blank line after the
//! `{` or before the `}`. A class without members and comments is `{ }`. Erroneous members of a
//! declared class are kept verbatim ([`plan`](crate::plan)); the separators are not applied at
//! the borders of a verbatim region.

use backseat_syntax::SyntaxKind;

use crate::function;
use crate::plan::Item;
use crate::writer::{Gap, GapItem, Writer};

/// The braces of a class body whose members [`write_members`] writes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Braces {
    /// The element index of the `}`.
    pub(crate) close: usize,
    /// The indentation level of the line on which the class's `class` stands, which is the
    /// level of the `}`.
    pub(crate) level: usize,
}

/// Writes the class body whose `{` has the element index `open` and whose members are `items`
/// ([`plan::plan_members`](crate::plan::plan_members)), with the writer positioned where the
/// `{` goes: `{ }` if it has no members and no comments, otherwise its members one level deeper
/// than `braces.level` and the `}` at that level.
pub(crate) fn write_body(writer: &mut Writer<'_, '_>, open: usize, items: &[Item], braces: Braces) {
    let input = writer.input();
    if let Some(element) = input.element(open) {
        writer.text(element.text);
    }
    if items.is_empty() {
        writer.text(" ");
    } else {
        write_members(writer, items, braces.level + 1, Some(braces));
    }
    if let Some(element) = input.element(braces.close) {
        writer.text(element.text);
    }
}

/// The kind of a member, which decides the blank lines around it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A field.
    Field,
    /// A static function or a compile-time block.
    Other,
}

/// Writes the members `items` at indentation level `level`, with the gaps between them. With
/// `braces`, the writer is positioned after the `{` of a class body, and the gap before its `}`
/// is written; without, the members are the contents of a token-sequence literal, written like
/// the declarations of a file, from the current position.
pub(crate) fn write_members(
    writer: &mut Writer<'_, '_>,
    items: &[Item],
    level: usize,
    braces: Option<Braces>,
) {
    let input = writer.input();
    // The comments and verbatim regions since the last member or the start.
    let mut pending: Vec<GapItem> = Vec::new();
    // The kind of the last member written, or `None` at the start.
    let mut previous: Option<Kind> = None;
    for item in items {
        match item {
            Item::Comment(index) => pending.push(GapItem::Comment(*index)),
            Item::Verbatim(range) => pending.push(GapItem::Verbatim(*range)),
            Item::Declaration(declaration) => {
                let first = *declaration.elements.start();
                let kind = if declaration.node.kind() == SyntaxKind::Field {
                    Kind::Field
                } else {
                    Kind::Other
                };
                let has_verbatim = pending
                    .iter()
                    .any(|item| matches!(item, GapItem::Verbatim(_)));
                let y_newlines = input.newlines_before(first);
                let gap = match previous {
                    _ if has_verbatim => Gap::free(level, level),
                    None if braces.is_some() => Gap::line_break(level, level, true, false),
                    None => Gap::free(level, level),
                    Some(Kind::Field) if kind == Kind::Field => {
                        // Zero or one blank line, as the author wrote it (decision 0020, §12).
                        let blank = pending.is_empty() && y_newlines.is_some_and(|lines| lines > 1);
                        Gap::between_statements(level, blank)
                    }
                    Some(Kind::Field | Kind::Other) => Gap::between_declarations(level),
                };
                let at_start = previous.is_none() && braces.is_none();
                writer.gap(&pending, y_newlines, at_start, &gap);
                pending.clear();
                writer.indented(level, |writer| {
                    function::write_declaration(writer, declaration);
                });
                previous = Some(kind);
            }
        }
    }
    let has_verbatim = pending
        .iter()
        .any(|item| matches!(item, GapItem::Verbatim(_)));
    match braces {
        Some(braces) => {
            let gap = if has_verbatim {
                Gap::free(level, braces.level)
            } else if previous.is_none() {
                // A class with comments only: one comment per line (decision 0020, §12).
                Gap::comment_only_body(braces.level, level)
            } else {
                Gap::line_break(braces.level, level, false, true)
            };
            writer.gap(&pending, input.newlines_before(braces.close), false, &gap);
        }
        None => writer.gap(&pending, None, previous.is_none(), &Gap::free(level, level)),
    }
}
