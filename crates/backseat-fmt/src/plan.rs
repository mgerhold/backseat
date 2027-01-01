//! The plan of a file or of the members of a class: which declarations (functions, extern
//! declarations, classes, compile-time blocks, initializations, imports and the `project`
//! declaration) or members (fields, static functions and
//! compile-time blocks) are formatted, which parts are kept byte-for-byte, and the comments
//! between them (decision 0008, §7; decision 0020, §12).

use std::ops::RangeInclusive;

use backseat_base::{TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::{SyntaxKind, SyntaxNode};

use crate::input::{Element, Input};

/// An item of a file or of the members of a class, in source order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Item {
    /// A comment outside every declaration and verbatim region, by element index.
    Comment(usize),
    /// A verbatim region, copied unchanged.
    Verbatim(TextRange),
    /// A declaration or member without lexical or syntax diagnostics, or a class whose
    /// diagnostics all lie in its members.
    Declaration(Declaration),
}

/// A declaration or member that is formatted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Declaration {
    /// The node of the declaration or member: a [`SyntaxKind::Function`],
    /// [`SyntaxKind::ExternDecl`], [`SyntaxKind::ComptimeBlock`], [`SyntaxKind::InitBlock`],
    /// [`SyntaxKind::Class`], [`SyntaxKind::ImportDecl`], [`SyntaxKind::ProjectDecl`] or
    /// [`SyntaxKind::Field`].
    pub(crate) node: SyntaxNode,
    /// The element indices of its first and last token.
    pub(crate) elements: RangeInclusive<usize>,
    /// The plan of the members of a declared class, whose erroneous members are kept verbatim
    /// (decision 0020, §12); empty for other declarations.
    pub(crate) members: Vec<Item>,
}

impl Declaration {
    /// Whether the declaration is an import (decision 0025, §6).
    pub(crate) fn is_import(&self) -> bool {
        self.node.kind() == SyntaxKind::ImportDecl
    }
}

/// The plan of the top level of a file or of the contents of a token-sequence literal.
#[derive(Debug)]
pub(crate) struct FilePlan {
    /// The items in source order.
    pub(crate) items: Vec<Item>,
    /// Whether the imports are sorted (decision 0025, §18): no import of the level is
    /// erroneous.
    pub(crate) sort_imports: bool,
}

/// Plans the top level of `input`, whose CST is rooted at `root`, given its lexical and syntax
/// diagnostics. The declarations are functions, extern declarations, compile-time blocks,
/// initializations (formatted like compile-time blocks, decision 0026, §15), classes and
/// imports, and the `project` declaration of a project file (decision 0025, §1).
pub(crate) fn plan(input: &Input<'_>, root: &SyntaxNode, diagnostics: &[Diagnostic]) -> FilePlan {
    let mut labels = label_ranges(diagnostics);
    // A body in which the expression parser stopped silently, at an operator of an error group
    // (decision 0032, §7), is erroneous without a diagnostic: its error node counts as a label.
    labels.extend(
        root.descendants()
            .filter(|node| {
                node.kind() == SyntaxKind::ErrorNode
                    && node
                        .ancestors()
                        .any(|ancestor| ancestor.kind() == SyntaxKind::TokenGroup)
            })
            .map(|node| node.text_range()),
    );
    let project_file = root.kind() == SyntaxKind::ProjectFile;
    let nodes: Vec<SyntaxNode> = root
        .children()
        .filter(|node| {
            matches!(
                node.kind(),
                SyntaxKind::Function
                    | SyntaxKind::ExternDecl
                    | SyntaxKind::ComptimeBlock
                    | SyntaxKind::InitBlock
                    | SyntaxKind::Class
                    | SyntaxKind::ImportDecl
                    | SyntaxKind::OperatorDecl
                    | SyntaxKind::PrecedenceDecl
                    | SyntaxKind::PreludeDirective
            ) || (project_file && node.kind() == SyntaxKind::ProjectDecl)
        })
        .collect();
    let items = plan_level(input, 0..input.elements().len(), &nodes, &labels).items;
    let imports = nodes
        .iter()
        .filter(|node| node.kind() == SyntaxKind::ImportDecl)
        .count();
    let valid_imports = items
        .iter()
        .filter(|item| matches!(item, Item::Declaration(declaration) if declaration.is_import()))
        .count();
    // Operator imports are kept as written, also in their place, until their layout is
    // decided (task 10, #499).
    let operator_imports = items.iter().any(
        |item| matches!(item, Item::Declaration(declaration) if crate::grammar::is_operator_import(declaration)),
    );
    FilePlan {
        items,
        sort_imports: valid_imports == imports && !operator_imports,
    }
}

/// Plans the members of the class body `body` of `input` (a [`SyntaxKind::ClassBody`], with or
/// without braces), given the ranges of the labels of the diagnostics of the input.
pub(crate) fn plan_members(
    input: &Input<'_>,
    body: &SyntaxNode,
    labels: &[TextRange],
) -> Vec<Item> {
    member_plan(input, body, labels).map_or_else(Vec::new, |plan| plan.items)
}

/// The plan of the members of `body`, or `None` if `body` has braces and is not closed by a
/// `}`.
fn member_plan(input: &Input<'_>, body: &SyntaxNode, labels: &[TextRange]) -> Option<Plan> {
    let Some(elements) = input.elements_in(body.text_range()) else {
        return Some(Plan::default());
    };
    let braces = input
        .element(*elements.start())
        .is_some_and(|element| element.kind == SyntaxKind::LBrace);
    let span = if braces {
        let closed = input
            .element(*elements.end())
            .is_some_and(|element| element.kind == SyntaxKind::RBrace);
        if !closed || elements.start() == elements.end() {
            return None;
        }
        elements.start() + 1..*elements.end()
    } else {
        *elements.start()..elements.end() + 1
    };
    let nodes: Vec<SyntaxNode> = body
        .children()
        .filter(|node| {
            matches!(
                node.kind(),
                SyntaxKind::Field
                    | SyntaxKind::Function
                    | SyntaxKind::ComptimeBlock
                    | SyntaxKind::ExternDecl
            )
        })
        .collect();
    Some(plan_level(input, span, &nodes, labels))
}

/// The items of a level and which labels overlap its erroneous parts.
#[derive(Default, Debug)]
struct Plan {
    /// The items in source order.
    items: Vec<Item>,
    /// The labels that overlap a declaration or member, or erroneous text, of the level.
    claimed: Vec<TextRange>,
}

/// Plans the elements `span` of `input`, which contain the declarations or members `nodes`,
/// given the label ranges `labels` (decision 0008, §7; decision 0020, §12).
fn plan_level(
    input: &Input<'_>,
    span: std::ops::Range<usize>,
    nodes: &[SyntaxNode],
    labels: &[TextRange],
) -> Plan {
    let elements = input.elements();
    let mut in_declaration = vec![false; elements.len()];
    let mut valid = Vec::new();
    let mut erroneous = Vec::new();
    let mut claimed = Vec::new();

    for node in nodes {
        let Some(range) = input.elements_in(node.text_range()) else {
            continue;
        };
        let (first, last) = (*range.start(), *range.end());
        let Some(members) = in_declaration.get_mut(first..=last) else {
            continue;
        };
        members.fill(true);
        let lead = leading_comments_start(input, first, span.start);
        let extent = element_range(input, lead, last);
        let overlapping: Vec<TextRange> = labels
            .iter()
            .copied()
            .filter(|label| overlaps(*label, extent))
            .collect();
        let members = if node.kind() == SyntaxKind::Class {
            class_members(input, node, &overlapping)
        } else {
            None
        };
        claimed.extend_from_slice(&overlapping);
        match members {
            Some(members) => valid.push(Declaration {
                node: node.clone(),
                elements: first..=last,
                members,
            }),
            None if overlapping.is_empty()
                && (node.kind() != SyntaxKind::Class || is_shorthand_class(node)) =>
            {
                valid.push(Declaration {
                    node: node.clone(),
                    elements: first..=last,
                    members: Vec::new(),
                });
            }
            None => erroneous.push(lead..=last),
        }
    }

    // Erroneous text outside declarations: stray tokens and comments with a diagnostic.
    for index in span.clone() {
        let Some(element) = elements.get(index) else {
            continue;
        };
        let outside = in_declaration.get(index).is_some_and(|inside| !inside);
        let element_labels: Vec<TextRange> = labels
            .iter()
            .copied()
            .filter(|label| overlaps(*label, element.range))
            .collect();
        if outside && (!element.is_comment() || !element_labels.is_empty()) {
            erroneous.push(index..=index);
            claimed.extend(element_labels);
        }
    }

    let regions = merge(input, erroneous);
    let mut items = Vec::new();
    let mut regions = regions.into_iter().peekable();
    let mut declarations = valid.into_iter().peekable();
    let mut index = span.start;
    while index < span.end {
        if let Some(region) = regions.next_if(|region| *region.start() == index) {
            items.push(Item::Verbatim(verbatim_range(input, &region)));
            index = region.end() + 1;
        } else if let Some(declaration) =
            declarations.next_if(|declaration| *declaration.elements.start() == index)
        {
            index = declaration.elements.end() + 1;
            items.push(Item::Declaration(declaration));
        } else {
            items.push(Item::Comment(index));
            index += 1;
        }
    }
    Plan { items, claimed }
}

/// Whether `class` is written `class Name;`, the shorthand of `class Name {}` (decision
/// 0033-core-library-and-prelude, §3, §15): it has no body and ends in `;`.
fn is_shorthand_class(class: &SyntaxNode) -> bool {
    class
        .children_with_tokens()
        .any(|element| element.kind() == SyntaxKind::Semicolon)
        && !class
            .children()
            .any(|node| node.kind() == SyntaxKind::ClassBody)
}

/// The plan of the members of the class `class`, given the labels `labels` that overlap it, or
/// `None` if the whole class is erroneous (decision 0020, §12): it has no closed body, or a
/// label overlaps it but none of its erroneous members or erroneous text between them (the
/// header from `class` to `{`, its leading comments or its `}`).
fn class_members(input: &Input<'_>, class: &SyntaxNode, labels: &[TextRange]) -> Option<Vec<Item>> {
    let body = class
        .children()
        .find(|node| node.kind() == SyntaxKind::ClassBody)?;
    let plan = member_plan(input, &body, labels)?;
    labels
        .iter()
        .all(|label| plan.claimed.contains(label))
        .then_some(plan.items)
}

/// All member verbatim regions of `items` and of the classes among them, in order.
pub(crate) fn verbatim_regions(items: &[Item], regions: &mut Vec<TextRange>) {
    for item in items {
        match item {
            Item::Verbatim(range) => regions.push(*range),
            Item::Declaration(declaration) => verbatim_regions(&declaration.members, regions),
            Item::Comment(_) => {}
        }
    }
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

/// The element index where the leading comments of the declaration or member whose first token
/// has element index `first` start (decision 0008, §7; decision 0020, §12): the own-line
/// comments directly above it, walking backwards up to the first blank line, the first
/// non-trivia token (such as the previous member or the `{` of a class) or the element index
/// `lower`. Returns `first` if there are none.
fn leading_comments_start(input: &Input<'_>, first: usize, lower: usize) -> usize {
    let mut lead = first;
    while let Some(previous) = lead.checked_sub(1).filter(|previous| *previous >= lower) {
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
        let input = Input::new(file, text, &root, 0, &crate::input::NO_OPERATORS);
        // The primary label lies between the functions; the secondary label is on `2`.
        let diagnostic = Diagnostic::error("example")
            .with_primary_span(backseat_base::Span::new(file, range(26, 26)))
            .with_secondary_label(backseat_base::Span::new(file, range(49, 50)), "here");
        let items = plan(&input, &root, &[diagnostic]).items;
        let [Item::Declaration(declaration), Item::Verbatim(verbatim)] = items.as_slice() else {
            panic!("unexpected plan: {items:?}");
        };
        assert_eq!(declaration.elements, 0..=8);
        assert_eq!(*verbatim, range(25, u32::try_from(text.len()).unwrap()));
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
