//! The imports of a file or of the contents of a token-sequence literal (decision 0025, §18,
//! amending decision 0008).
//!
//! The **import section** runs from the start of the level to the last import with the
//! trailing comments of that import. If it contains no verbatim region, its comments are divided
//! among the imports, each import is written on its own line with the comments that belong to
//! it, and the imports are sorted by their paths unless an import of the level is erroneous:
//!
//! - the **header** is the comments before the first import up to the last blank line before
//!   it; it stays at the top, followed by exactly one blank line;
//! - the other comments before an import, after the previous import and its trailing comments,
//!   are its **leading comments**; they move with it, without blank lines;
//! - the comments on the line of an import after its `;` are its **trailing comments**; they
//!   stay on its line;
//! - comments inside an import are written with it, in continuation positions.
//!
//! An import section with a verbatim region is written in source order by
//! [`crate::write_items`], which keeps the verbatim regions where they are.

use std::borrow::Cow;

use backseat_base::compare_paths;
use backseat_syntax::SyntaxKind;

use crate::function;
use crate::input::Input;
use crate::plan::{Declaration, Item};
use crate::writer::{Gap, GapItem, Writer};

/// An import with the comments that move with it.
#[derive(Debug)]
struct Group<'p, 'a> {
    /// The comments before the import that move with it.
    leading: Vec<GapItem>,
    /// The import.
    import: &'p Declaration,
    /// The comments on the line of the import after its `;`.
    trailing: Vec<GapItem>,
    /// The segments of the import's path, the sort key.
    path: Vec<Cow<'a, str>>,
}

/// The import section of a level without verbatim regions.
#[derive(Debug)]
pub(crate) struct Section<'p, 'a> {
    /// The comments before the first import that a blank line separates from it.
    header: Vec<GapItem>,
    /// The imports with their comments, in source order.
    groups: Vec<Group<'p, 'a>>,
    /// The index of the first item after the section.
    end: usize,
}

impl Section<'_, '_> {
    /// The index of the first item after the section.
    pub(crate) const fn end(&self) -> usize {
        self.end
    }
}

/// The import section of `items`, the items of a level of `input`, or `None` if the level has
/// no formatted import or a verbatim region or another declaration comes before its last
/// formatted import.
pub(crate) fn section<'p, 'a>(input: &Input<'a>, items: &'p [Item]) -> Option<Section<'p, 'a>> {
    let last = items.iter().rposition(is_import)?;
    let mut header = Vec::new();
    let mut comments: Vec<usize> = Vec::new();
    let mut groups: Vec<Group<'p, 'a>> = Vec::new();
    let mut index = 0;
    while index <= last {
        match items.get(index)? {
            Item::Comment(comment) => {
                comments.push(*comment);
                index += 1;
            }
            Item::Declaration(import) if import.is_import() => {
                let first = *import.elements.start();
                if groups.is_empty() {
                    let lead = lead_start(input, &comments, first);
                    header = comments.drain(..lead).map(GapItem::Comment).collect();
                }
                let leading = std::mem::take(&mut comments)
                    .into_iter()
                    .map(GapItem::Comment)
                    .collect();
                index += 1;
                let mut trailing = Vec::new();
                while let Some(Item::Comment(comment)) = items.get(index)
                    && input.newlines_before(*comment) == Some(0)
                {
                    trailing.push(GapItem::Comment(*comment));
                    index += 1;
                }
                groups.push(Group {
                    leading,
                    import,
                    trailing,
                    path: path(input, import),
                });
            }
            Item::Declaration(_) | Item::Verbatim(_) => return None,
        }
    }
    Some(Section {
        header,
        groups,
        end: index,
    })
}

/// Writes the import section `section`, with the imports sorted by their paths if `sort`.
pub(crate) fn write_section(writer: &mut Writer<'_, '_>, section: Section<'_, '_>, sort: bool) {
    let input = writer.input();
    let mut groups = section.groups;
    if sort {
        // A stable sort: equal paths keep their order.
        groups.sort_by(|left, right| compare_paths(&left.path, &right.path));
    }
    if !section.header.is_empty() {
        writer.gap(&section.header, None, true, &Gap::free(0, 0));
        writer.line_break(0, true);
    }
    for (position, group) in groups.iter().enumerate() {
        if position > 0 {
            writer.line_break(0, false);
        }
        let y_newlines = input.newlines_before(*group.import.elements.start());
        writer.gap(
            &group.leading,
            y_newlines,
            true,
            &Gap::free_without_blank_lines(),
        );
        function::write_declaration(writer, group.import);
        writer.gap(
            &group.trailing,
            None,
            false,
            &Gap::free_without_blank_lines(),
        );
    }
}

/// Whether `item` is a formatted import.
fn is_import(item: &Item) -> bool {
    matches!(item, Item::Declaration(declaration) if declaration.is_import())
}

/// The index into `comments`, the comments before the first import of a level whose first
/// element has index `first`, where its leading comments start: the comments before it that no
/// blank line separates from it. The comments before that index are the header.
fn lead_start(input: &Input<'_>, comments: &[usize], first: usize) -> usize {
    let mut start = comments.len();
    let mut next = first;
    while let Some(previous) = start.checked_sub(1)
        && input
            .newlines_before(next)
            .is_some_and(|newlines| newlines <= 1)
        && let Some(comment) = comments.get(previous)
    {
        start = previous;
        next = *comment;
    }
    start
}

/// The segments of the path of `import`: the texts of its names. The last segment of an operator
/// import is `operator <>`, the word and the symbol separated by one space, as written by the
/// formatter (decision 0033, §15), so that `import digits::join;` sorts before
/// `import digits::operator <>;`.
fn path<'a>(input: &Input<'a>, import: &Declaration) -> Vec<Cow<'a, str>> {
    let mut segments: Vec<Cow<'a, str>> = Vec::new();
    let mut symbol: Option<String> = None;
    for element in import
        .elements
        .clone()
        .filter_map(|index| input.element(index))
        .filter(|element| !element.is_comment())
    {
        if let Some(symbol) = &mut symbol {
            if element.kind == SyntaxKind::Punct {
                symbol.push_str(element.text);
            }
        } else if element.kind == SyntaxKind::Ident {
            segments.push(Cow::Borrowed(element.text));
        } else if element.kind == SyntaxKind::Punct && crate::grammar::is_operator_import(import) {
            symbol = Some(String::from(element.text));
        }
    }
    if let Some(symbol) = symbol
        && let Some(word) = segments.pop()
    {
        segments.push(Cow::Owned(format!("{word} {symbol}")));
    }
    segments
}
