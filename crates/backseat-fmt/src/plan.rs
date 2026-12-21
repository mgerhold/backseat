//! The top-level plan of a file: which declarations (functions and compile-time blocks) are
//! formatted, which parts are kept byte-for-byte, and the comments between them (decision 0008,
//! §7).

use std::ops::RangeInclusive;

use backseat_base::{TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::{SyntaxKind, SyntaxNode};

use crate::input::{Element, Input};

/// An item at the top level of a file, in source order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum TopItem {
    /// A comment outside every declaration and verbatim region, by element index.
    Comment(usize),
    /// A verbatim region, copied unchanged.
    Verbatim(TextRange),
    /// A declaration (a function or a compile-time block) without lexical or syntax
    /// diagnostics, by the element indices of its first and last token.
    Declaration(RangeInclusive<usize>),
}

/// Plans the top level of `input`, whose CST is rooted at `root`, given its lexical and syntax
/// diagnostics.
pub(crate) fn plan(
    input: &Input<'_>,
    root: &SyntaxNode,
    diagnostics: &[Diagnostic],
) -> Vec<TopItem> {
    let labels = label_ranges(diagnostics);
    let elements = input.elements();
    let mut in_declaration = vec![false; elements.len()];
    let mut valid_declarations = Vec::new();
    let mut erroneous = Vec::new();

    for node in root.children().filter(|node| {
        matches!(
            node.kind(),
            SyntaxKind::Function | SyntaxKind::ComptimeBlock
        )
    }) {
        let range = node.text_range();
        let first = elements.partition_point(|element| element.range.start() < range.start());
        let Some(last) = elements
            .partition_point(|element| element.range.end() <= range.end())
            .checked_sub(1)
        else {
            continue;
        };
        let Some(members) = in_declaration.get_mut(first..=last) else {
            continue;
        };
        members.fill(true);
        let lead = leading_comments_start(input, first);
        let extent = element_range(input, lead, last);
        if labels.iter().any(|label| overlaps(*label, extent)) || has_unformatted_syntax(&node) {
            erroneous.push(lead..=last);
        } else {
            valid_declarations.push(first..=last);
        }
    }

    // Erroneous text outside declarations: stray tokens and comments with a diagnostic.
    for (index, element) in elements.iter().enumerate() {
        let outside = in_declaration.get(index).is_some_and(|inside| !inside);
        if outside
            && (!element.is_comment() || labels.iter().any(|label| overlaps(*label, element.range)))
        {
            erroneous.push(index..=index);
        }
    }

    let regions = merge(input, erroneous);
    let mut items = Vec::new();
    let mut regions = regions.into_iter().peekable();
    let mut declarations = valid_declarations.into_iter().peekable();
    let mut index = 0;
    while index < elements.len() {
        if let Some(region) = regions.next_if(|region| *region.start() == index) {
            items.push(TopItem::Verbatim(verbatim_range(input, &region)));
            index = region.end() + 1;
        } else if let Some(declaration) =
            declarations.next_if(|declaration| *declaration.start() == index)
        {
            index = declaration.end() + 1;
            items.push(TopItem::Declaration(declaration));
        } else {
            items.push(TopItem::Comment(index));
            index += 1;
        }
    }
    items
}

/// Whether the tree rooted at `node` contains syntax of decision 0017 (parameters, extern
/// declarations and unsafe blocks), for which the formatter has no rules yet (#256). A
/// declaration that contains it is kept verbatim, like an erroneous one; an extern declaration
/// is not a declaration for the formatter yet, so its tokens are kept verbatim as well.
pub(crate) fn has_unformatted_syntax(node: &SyntaxNode) -> bool {
    node.descendants().any(|node| {
        matches!(
            node.kind(),
            SyntaxKind::Parameter | SyntaxKind::ExternDecl | SyntaxKind::UnsafeBlock
        )
    })
}

/// The ranges of all labels, primary and secondary, of `diagnostics`.
fn label_ranges(diagnostics: &[Diagnostic]) -> Vec<TextRange> {
    diagnostics
        .iter()
        .flat_map(|diagnostic| {
            let primary = diagnostic.primary_label().map(|label| label.span().range());
            let secondary = diagnostic
                .secondary_labels()
                .iter()
                .map(|label| label.span().range());
            primary.into_iter().chain(secondary)
        })
        .collect()
}

/// Whether a label with range `label` overlaps `extent` (decision 0008, §7): a non-empty label
/// intersects it, an empty label lies within it or at one of its ends.
fn overlaps(label: TextRange, extent: TextRange) -> bool {
    if label.is_empty() {
        extent.contains_inclusive(label.start())
    } else {
        label.start() < extent.end() && extent.start() < label.end()
    }
}

/// The element index where the leading comments of the declaration whose first token
/// (`function` or `comptime`) has element index `first` start (decision 0008, §7): the own-line comments directly above it,
/// walking backwards up to the first blank line, the first non-trivia token or the start of
/// the file. Returns `first` if there are none.
fn leading_comments_start(input: &Input<'_>, first: usize) -> usize {
    let mut lead = first;
    while let Some(previous) = lead.checked_sub(1) {
        let separated_by_one_line_break = input.newlines_before(lead) == Some(1);
        let own_line = input.element(previous).is_some_and(|element| {
            element.is_comment() && (previous == 0 || element.newlines_before > 0)
        });
        if !(separated_by_one_line_break && own_line) {
            break;
        }
        lead = previous;
    }
    lead
}

/// The byte range from the start of element `first` to the end of element `last`.
fn element_range(input: &Input<'_>, first: usize, last: usize) -> TextRange {
    let start = input
        .element(first)
        .map_or_else(TextSize::default, |element| element.range.start());
    let end = input
        .element(last)
        .map_or(start, |element| element.range.end());
    TextRange::new(start, end.max(start))
}

/// Merges the erroneous element ranges `ranges` into verbatim regions (decision 0008, §7):
/// ranges that overlap or are separated only by comments become one region.
fn merge(input: &Input<'_>, mut ranges: Vec<RangeInclusive<usize>>) -> Vec<RangeInclusive<usize>> {
    ranges.sort_by_key(|range| *range.start());
    let mut merged: Vec<RangeInclusive<usize>> = Vec::new();
    for range in ranges {
        if let Some(previous) = merged.last_mut() {
            let only_comments_between = (previous.end() + 1..*range.start())
                .all(|index| input.element(index).is_some_and(Element::is_comment));
            if only_comments_between {
                let end = *previous.end().max(range.end());
                *previous = *previous.start()..=end;
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

/// The byte range of the verbatim region around the elements `elements`: it extends over the
/// adjacent whitespace up to the neighboring elements or the start or end of the file.
fn verbatim_range(input: &Input<'_>, elements: &RangeInclusive<usize>) -> TextRange {
    let start = elements
        .start()
        .checked_sub(1)
        .and_then(|previous| input.element(previous))
        .map_or_else(TextSize::default, |element| element.range.end());
    let end = input
        .element(elements.end() + 1)
        .map_or_else(|| input.end(), |element| element.range.start());
    TextRange::new(start, end.max(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A range from `start` to `end`.
    fn range(start: u32, end: u32) -> TextRange {
        TextRange::new(TextSize::new(start), TextSize::new(end))
    }

    #[test]
    fn non_empty_labels_overlap_when_they_intersect() {
        let extent = range(10, 20);
        assert!(overlaps(range(5, 11), extent));
        assert!(overlaps(range(19, 25), extent));
        assert!(overlaps(range(12, 13), extent));
        assert!(!overlaps(range(5, 10), extent));
        assert!(!overlaps(range(20, 25), extent));
    }

    #[test]
    fn secondary_labels_make_a_function_erroneous() {
        let text = "function a() ~> I32 { 1 }\n\nfunction b() ~> I32 { 2 }\n";
        let file = backseat_base::SourceMap::new()
            .add("test.bs", text)
            .unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let root = parse.syntax();
        let input = Input::new(file, text, &root, 0);
        // The primary label lies between the functions; the secondary label is on `2`.
        let diagnostic = Diagnostic::error("example")
            .with_primary_span(backseat_base::Span::new(file, range(26, 26)))
            .with_secondary_label(backseat_base::Span::new(file, range(49, 50)), "here");
        let items = plan(&input, &root, &[diagnostic]);
        assert_eq!(
            items,
            [
                TopItem::Declaration(0..=8),
                TopItem::Verbatim(range(25, u32::try_from(text.len()).unwrap())),
            ]
        );
    }

    #[test]
    fn empty_labels_overlap_within_and_at_the_ends() {
        let extent = range(10, 20);
        assert!(overlaps(range(10, 10), extent));
        assert!(overlaps(range(15, 15), extent));
        assert!(overlaps(range(20, 20), extent));
        assert!(!overlaps(range(9, 9), extent));
        assert!(!overlaps(range(21, 21), extent));
    }
}
