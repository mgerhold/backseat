//! The layout of the grammar declarations (decision 0032, §17, "Declarations"): an operator or
//! precedence declaration on one line as written in §5 and §6, never split for the width. The
//! prelude directive and operator imports (decision 0033, §8, §10) are kept as written until
//! their layout is decided by task 10 (#499).

use backseat_syntax::SyntaxKind;

use crate::plan::Declaration;
use crate::writer::{Gap, GapItem, Layout, Writer};

/// Whether `declaration` is laid out by this module: an operator or precedence declaration, or a
/// prelude directive or operator import, which are kept as written.
pub(crate) fn handles(declaration: &Declaration) -> bool {
    matches!(
        declaration.node.kind(),
        SyntaxKind::OperatorDecl | SyntaxKind::PrecedenceDecl | SyntaxKind::PreludeDirective
    ) || is_operator_import(declaration)
}

/// Whether `declaration` is an operator import, `import digits::operator <>;`.
pub(crate) fn is_operator_import(declaration: &Declaration) -> bool {
    declaration.node.kind() == SyntaxKind::ImportDecl
        && declaration
            .node
            .children()
            .any(|child| child.kind() == SyntaxKind::ImportOperator)
}

/// Writes `declaration`, for which [`handles`] is true.
pub(crate) fn write(writer: &mut Writer<'_, '_>, declaration: &Declaration) {
    let input = writer.input();
    if !matches!(
        declaration.node.kind(),
        SyntaxKind::OperatorDecl | SyntaxKind::PrecedenceDecl
    ) {
        // Kept as written, from its first to its last token.
        let (Some(first), Some(last)) = (
            input.element(*declaration.elements.start()),
            input.element(*declaration.elements.end()),
        ) else {
            return;
        };
        let range = backseat_base::TextRange::new(first.range.start(), last.range.end());
        writer.lines(input.slice(range));
        return;
    }
    let mut previous: Option<&str> = None;
    let mut comments: Vec<GapItem> = Vec::new();
    for index in declaration.elements.clone() {
        let Some(element) = input.element(index) else {
            continue;
        };
        if element.is_comment() {
            comments.push(GapItem::Comment(index));
            continue;
        }
        if let Some(before) = previous {
            let layout = if tight(before, element.kind, element.text) {
                Layout::Tight
            } else {
                Layout::Space
            };
            // Comments inside are continuation positions (decision 0032, §17).
            writer.gap(
                &comments,
                Some(element.newlines_before),
                false,
                &Gap::continuation(layout, 1),
            );
            comments.clear();
        }
        writer.text(element.text);
        previous = Some(element.text);
    }
}

/// Whether nothing separates the token `before` from the next token of kind `kind` with the
/// text `text`: none inside the parentheses, before `,` and `;`, and around `::`; one space
/// everywhere else, also before `(` and around `=`.
fn tight(before: &str, kind: SyntaxKind, text: &str) -> bool {
    before == "("
        || before == "::"
        || matches!(
            kind,
            SyntaxKind::RParen | SyntaxKind::Comma | SyntaxKind::Semicolon | SyntaxKind::ColonColon
        )
        || text == "::"
}
