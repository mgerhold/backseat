//! The output writer: it writes tokens, comments and verbatim text, tracks the current column
//! and computes the separators of a **gap**, the comments (and verbatim regions) between two
//! consecutive layout elements (decision 0008, §3 and §5).

use backseat_base::TextRange;
use backseat_syntax::SyntaxKind;

use crate::input::{Element, Input};

/// The number of spaces per indentation level (decision 0008, §1).
const INDENT_WIDTH: usize = 4;

/// What the layout puts between two consecutive non-trivia tokens, before comments are
/// considered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Layout {
    /// Nothing, e.g. between a callee and `(`.
    Tight,
    /// One space, e.g. after `function`.
    Space,
    /// A line break; the second token starts a line at indentation level `level`. With `blank`,
    /// at least one blank line separates the two tokens (between two declarations).
    Break {
        /// The indentation level of the second token's line.
        level: usize,
        /// Whether a blank line is required somewhere in the gap.
        blank: bool,
        /// Whether every comment goes on its own line (a comment-only body, decision 0008, §4).
        comment_lines: bool,
    },
    /// No layout element on one side (start or end of the file, verbatim text): only the
    /// comments' own line breaks and blank lines. The second token, if it starts a line, is at
    /// indentation level `level`.
    Free {
        /// The indentation level of the second token's line.
        level: usize,
    },
}

/// How to lay out a gap: the layout between its two tokens and the rules for the comments in
/// it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gap {
    /// The layout between the two tokens.
    pub(crate) layout: Layout,
    /// The indentation level of lines that start with a comment. Where the layout has no line
    /// break, this is the continuation level, which also applies to the second token if a
    /// comment forces it onto a new line.
    pub(crate) comment_level: usize,
    /// The first token is an opening delimiter (`{` or the `(` of a split call): nothing
    /// follows it on its line.
    pub(crate) x_opening: bool,
    /// The second token is a closing delimiter (`}` or the `)` of a split call): it starts its
    /// line.
    pub(crate) y_closing: bool,
    /// Whether blank lines next to comments are kept (as exactly one), except directly after an
    /// opening and before a closing delimiter (decision 0008, §3).
    pub(crate) keep_blank_lines: bool,
}

impl Gap {
    /// A gap without a line break in the layout (`Tight` or `Space`): comments that force a line
    /// break start continuation lines at `continuation_level`, and blank lines are removed.
    pub(crate) const fn continuation(layout: Layout, continuation_level: usize) -> Self {
        Self {
            layout,
            comment_level: continuation_level,
            x_opening: false,
            y_closing: false,
            keep_blank_lines: false,
        }
    }

    /// A gap with a line break in the layout: the second token starts a line at `level`, and
    /// comments on their own lines are at `comment_level`. Blank lines next to comments are
    /// kept, except after an opening and before a closing delimiter.
    pub(crate) const fn line_break(
        level: usize,
        comment_level: usize,
        x_opening: bool,
        y_closing: bool,
    ) -> Self {
        Self {
            layout: Layout::Break {
                level,
                blank: false,
                comment_lines: false,
            },
            comment_level,
            x_opening,
            y_closing,
            keep_blank_lines: true,
        }
    }

    /// The gap between the braces of a comment-only body (decision 0008, §4): every comment goes
    /// on its own line at `body_level`, and `}` is at `level`.
    pub(crate) const fn comment_only_body(level: usize, body_level: usize) -> Self {
        Self {
            layout: Layout::Break {
                level,
                blank: false,
                comment_lines: true,
            },
            ..Self::line_break(level, body_level, true, true)
        }
    }

    /// The gap after the `;` of a statement (decision 0008, §3 and §4): the next statement or
    /// the tail expression starts a line at `level`, after a blank line if `blank`. Blank lines
    /// next to comments are kept as well.
    pub(crate) const fn between_statements(level: usize, blank: bool) -> Self {
        Self {
            layout: Layout::Break {
                level,
                blank,
                comment_lines: false,
            },
            ..Self::line_break(level, level, false, false)
        }
    }

    /// The gap between two declarations, or between two members of a class of which one is a
    /// static function or a compile-time block, at indentation level `level`: a line break with
    /// at least one blank line (decision 0008, §3; decision 0020, §12).
    pub(crate) const fn between_declarations(level: usize) -> Self {
        Self {
            layout: Layout::Break {
                level,
                blank: true,
                comment_lines: false,
            },
            ..Self::free(level, level)
        }
    }

    /// A gap next to the start or end of the file or to verbatim text: the comments keep their
    /// line breaks and (single) blank lines, at `level`; the second token, if it starts a line,
    /// is at `y_level`.
    pub(crate) const fn free(level: usize, y_level: usize) -> Self {
        Self {
            layout: Layout::Free { level: y_level },
            comment_level: level,
            x_opening: false,
            y_closing: false,
            keep_blank_lines: true,
        }
    }

    /// The gap before an operator of a broken operator chain (decision 0032, §17): the operator
    /// starts a line at `level`, own-line comments are at `level` as well, and blank lines are
    /// removed, also next to comments (continuation positions).
    pub(crate) const fn chain_break(level: usize) -> Self {
        Self {
            keep_blank_lines: false,
            ..Self::line_break(level, level, false, false)
        }
    }

    /// The gap between two imports (decision 0025, §18): a line break, and no blank lines, also
    /// not next to comments.
    pub(crate) const fn between_imports() -> Self {
        Self {
            layout: Layout::Break {
                level: 0,
                blank: false,
                comment_lines: false,
            },
            keep_blank_lines: false,
            ..Self::free(0, 0)
        }
    }

    /// The gap after the `]]` of an attribute (decision 0036, §15): a line break, the next
    /// attribute or the declaration at `level`, and no blank lines, also not next to comments;
    /// own-line comments stay on their own lines at `level`, and a comment after `]]` stays
    /// there as a trailing comment.
    pub(crate) const fn after_attribute(level: usize) -> Self {
        Self {
            layout: Layout::Break {
                level,
                blank: false,
                comment_lines: false,
            },
            keep_blank_lines: false,
            ..Self::free(level, level)
        }
    }

    /// A gap like [`Gap::free`] at level `0` in which blank lines are removed: the comments that
    /// move with an import and its trailing comments (decision 0025, §18).
    pub(crate) const fn free_without_blank_lines() -> Self {
        Self {
            keep_blank_lines: false,
            ..Self::free(0, 0)
        }
    }

    /// The indentation level of the second token if it starts a line.
    const fn y_level(&self) -> usize {
        match self.layout {
            Layout::Break { level, .. } | Layout::Free { level } => level,
            Layout::Tight | Layout::Space => self.comment_level,
        }
    }
}

/// An element of a gap.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GapItem {
    /// The comment with this element index.
    Comment(usize),
    /// A verbatim region: this range of the input is copied unchanged.
    Verbatim(TextRange),
}

/// A separator between two consecutive items of a gap.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Separator {
    /// Nothing (next to verbatim text or the start or end of the file).
    Nothing,
    /// One space.
    Space,
    /// A line break.
    Line,
    /// A line break followed by one blank line.
    Blank,
}

impl Separator {
    /// The separator for `newlines` line breaks in the input next to a comment, with or
    /// without keeping a blank line.
    const fn from_input(newlines: usize, keep_blank: bool) -> Self {
        match newlines {
            0 => Self::Space,
            1 => Self::Line,
            _ if keep_blank => Self::Blank,
            _ => Self::Line,
        }
    }

    /// Whether the separator is a line break.
    const fn is_break(self) -> bool {
        matches!(self, Self::Line | Self::Blank)
    }
}

/// Writes the formatted text.
#[derive(Debug)]
pub(crate) struct Writer<'i, 'a> {
    /// The input.
    input: &'i Input<'a>,
    /// The text written so far.
    out: String,
    /// The number of Unicode scalar values on the current line.
    column: usize,
    /// The indentation level of the current line, relative to `base`.
    line_level: usize,
    /// The indentation level added to every line: `0` for a file, the level of the contents for
    /// the contents of a token-sequence literal.
    base: usize,
    /// The number of token-sequence literals whose contents this writer writes: `0` for a file.
    depth: usize,
}

impl<'i, 'a> Writer<'i, 'a> {
    /// Creates a writer for `input` with empty output.
    pub(crate) const fn new(input: &'i Input<'a>) -> Self {
        Self {
            input,
            out: String::new(),
            column: 0,
            line_level: 0,
            base: 0,
            depth: 0,
        }
    }

    /// Creates a writer for `input`, the contents of a token-sequence literal, that continues
    /// the current line of `outer`: its level `0` is the level of `outer`'s current line.
    pub(crate) const fn nested<'j, 'b>(input: &'j Input<'b>, outer: &Self) -> Writer<'j, 'b> {
        Writer {
            input,
            out: String::new(),
            column: outer.column,
            line_level: 0,
            base: outer.base + outer.line_level,
            depth: outer.depth + 1,
        }
    }

    /// Runs `write` with every indentation level `levels` deeper: level `0` of `write` is level
    /// `levels` of this writer, as for the members of a class (decision 0020, §12).
    pub(crate) fn indented(&mut self, levels: usize, write: impl FnOnce(&mut Self)) {
        self.base += levels;
        self.line_level = self.line_level.saturating_sub(levels);
        write(self);
        self.base = self.base.saturating_sub(levels);
        self.line_level += levels;
    }

    /// Appends the output of `nested`, a writer created by [`Writer::nested`] for this one.
    pub(crate) fn append(&mut self, nested: &Writer<'_, '_>) {
        self.out.push_str(&nested.out);
        self.column = nested.column;
    }

    /// The number of token-sequence literals whose contents this writer writes.
    pub(crate) const fn depth(&self) -> usize {
        self.depth
    }

    /// The input.
    pub(crate) const fn input(&self) -> &'i Input<'a> {
        self.input
    }

    /// The current column: the number of Unicode scalar values on the current line.
    pub(crate) const fn column(&self) -> usize {
        self.column
    }

    /// The indentation level of the current line.
    pub(crate) const fn line_level(&self) -> usize {
        self.line_level
    }

    /// Whether nothing has been written yet.
    pub(crate) const fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// The text written so far.
    pub(crate) fn finish(self) -> String {
        self.out
    }

    /// Writes `text`, which contains no line break.
    pub(crate) fn text(&mut self, text: &str) {
        self.out.push_str(text);
        self.column += text.chars().count();
    }

    /// Writes `text`, which may contain line breaks; the indentation level of the current line
    /// is unchanged.
    pub(crate) fn lines(&mut self, text: &str) {
        self.out.push_str(text);
        match text.rfind('\n') {
            Some(newline) => {
                self.column = text.get(newline + 1..).unwrap_or_default().chars().count();
            }
            None => self.column += text.chars().count(),
        }
    }

    /// Writes a single `\n` (the final newline of the file).
    pub(crate) fn final_newline(&mut self) {
        self.out.push('\n');
        self.column = 0;
    }

    /// Writes a line break, a blank line if `blank`, and the indentation of `level`.
    pub(crate) fn line_break(&mut self, level: usize, blank: bool) {
        self.out.push('\n');
        if blank {
            self.out.push('\n');
        }
        let indent = (self.base + level) * INDENT_WIDTH;
        self.out.extend(std::iter::repeat_n(' ', indent));
        self.column = indent;
        self.line_level = level;
    }

    /// Writes `separator`; a line break starts a line at `level`.
    fn separator(&mut self, separator: Separator, level: usize) {
        match separator {
            Separator::Nothing => {}
            Separator::Space => self.text(" "),
            Separator::Line => self.line_break(level, false),
            Separator::Blank => self.line_break(level, true),
        }
    }

    /// Writes the text of `range` of the input unchanged.
    fn verbatim(&mut self, range: TextRange) {
        let text = self.input.slice(range);
        self.lines(text);
        if text.contains('\n') {
            self.line_level = 0;
        }
    }

    /// Writes a comment (decision 0008, §2 and §5): trailing whitespace is removed from each of
    /// its lines, `\r\n` becomes `\n`, and the lines after the first move by as many columns as
    /// the first line moves, never below column 1.
    fn comment(&mut self, comment: &Element<'_>) {
        if comment.kind == SyntaxKind::LineComment {
            self.text(trim_line_end(comment.text));
            return;
        }
        let input_column = self.input.column(comment.start());
        let output_column = self.column;
        let mut lines = comment.text.split('\n');
        if let Some(first) = lines.next() {
            self.text(trim_line_end(first));
        }
        for line in lines {
            self.out.push('\n');
            self.column = 0;
            let line = trim_line_end(line);
            if line.is_empty() {
                continue;
            }
            if output_column >= input_column {
                let shift = output_column - input_column;
                self.out.extend(std::iter::repeat_n(' ', shift));
                self.column = shift;
                self.text(line);
            } else {
                self.text(remove_indentation(line, input_column - output_column));
            }
        }
    }

    /// Writes the items of a gap and the separator before its second token (decision 0008,
    /// §3–§5). `y_newlines` is the number of line breaks in the input before the second token,
    /// or `None` if there is none (end of the file); `x_is_start` says that the gap starts at
    /// the start of the file.
    pub(crate) fn gap(
        &mut self,
        items: &[GapItem],
        y_newlines: Option<usize>,
        x_is_start: bool,
        gap: &Gap,
    ) {
        if items.is_empty() {
            match gap.layout {
                Layout::Tight | Layout::Free { .. } => {}
                Layout::Space => self.text(" "),
                Layout::Break { level, blank, .. } => self.line_break(level, blank),
            }
            return;
        }
        let separators = self.separators(items, y_newlines, x_is_start, gap);
        for (separator, item) in separators.iter().zip(items) {
            self.separator(*separator, gap.comment_level);
            match *item {
                GapItem::Comment(index) => {
                    if let Some(comment) = self.input.element(index) {
                        self.comment(comment);
                    }
                }
                GapItem::Verbatim(range) => self.verbatim(range),
            }
        }
        if let Some(last) = separators.last() {
            self.separator(*last, gap.y_level());
        }
    }

    /// The separators of a non-empty gap: one before each item and one before the second
    /// token.
    fn separators(
        &self,
        items: &[GapItem],
        y_newlines: Option<usize>,
        x_is_start: bool,
        gap: &Gap,
    ) -> Vec<Separator> {
        let count = items.len();
        let comment_lines = matches!(
            gap.layout,
            Layout::Break {
                comment_lines: true,
                ..
            }
        );
        let mut separators = Vec::with_capacity(count + 1);
        let mut left_is_boundary = x_is_start;
        // Whether the item before the current separator forces a line break after it: a
        // multi-line block comment always does (decision 0008, §5), and in a comment-only body
        // every comment does (§4).
        let mut left_forces_break = false;
        for position in 0..=count {
            let right = items.get(position);
            let newlines = match right {
                Some(GapItem::Comment(index)) => self.input.newlines_before(*index),
                Some(GapItem::Verbatim(_)) => None,
                None => y_newlines,
            };
            let keep_blank = gap.keep_blank_lines
                && !(position == 0 && gap.x_opening)
                && !(position == count && gap.y_closing);
            separators.push(match newlines {
                Some(0) if !left_is_boundary && left_forces_break => Separator::Line,
                Some(newlines) if !left_is_boundary => Separator::from_input(newlines, keep_blank),
                Some(_) | None => Separator::Nothing,
            });
            left_is_boundary = matches!(right, Some(GapItem::Verbatim(_)));
            left_forces_break = match right {
                Some(GapItem::Comment(index)) => {
                    comment_lines
                        || self
                            .input
                            .element(*index)
                            .is_some_and(|comment| comment.text.contains('\n'))
                }
                Some(GapItem::Verbatim(_)) | None => false,
            };
        }
        if let Layout::Break { blank, .. } = gap.layout {
            enforce_line_break(&mut separators, gap, blank);
        }
        separators
    }
}

/// Puts the line break of a `Break` layout into `separators` (decision 0008, §5): after an
/// opening delimiter, before a closing delimiter, and otherwise before the first comment if
/// the comments have no line break of their own (an inline comment moves with the following
/// element). With `blank`, the first line break becomes a blank line if there is none yet
/// (decision 0008, §3: directly after the first declaration and its trailing comments).
fn enforce_line_break(separators: &mut [Separator], gap: &Gap, blank: bool) {
    if gap.x_opening
        && let Some(first) = separators.first_mut()
        && !first.is_break()
    {
        *first = Separator::Line;
    }
    if gap.y_closing
        && let Some(last) = separators.last_mut()
        && !last.is_break()
    {
        *last = Separator::Line;
    }
    if !separators.iter().any(|separator| separator.is_break())
        && let Some(first) = separators.first_mut()
    {
        *first = Separator::Line;
    }
    if blank
        && !separators.contains(&Separator::Blank)
        && let Some(first_break) = separators.iter_mut().find(|separator| separator.is_break())
    {
        *first_break = Separator::Blank;
    }
}

/// `line` without a final `\r` (of a `\r\n`) and without trailing spaces and tabs.
pub(crate) fn trim_line_end(line: &str) -> &str {
    line.strip_suffix('\r')
        .unwrap_or(line)
        .trim_end_matches([' ', '\t'])
}

/// `line` without up to `columns` leading spaces and tabs.
fn remove_indentation(line: &str, columns: usize) -> &str {
    let cut = line
        .char_indices()
        .take(columns)
        .take_while(|(_, character)| matches!(character, ' ' | '\t'))
        .last()
        .map_or(0, |(offset, character)| offset + character.len_utf8());
    line.get(cut..).unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_carriage_return_and_trailing_whitespace() {
        assert_eq!(trim_line_end("/* a \t\r"), "/* a");
        assert_eq!(trim_line_end("   "), "");
        assert_eq!(trim_line_end("x */"), "x */");
    }

    #[test]
    fn removes_at_most_the_available_indentation() {
        assert_eq!(remove_indentation("    x", 2), "  x");
        assert_eq!(remove_indentation("  x", 4), "x");
        assert_eq!(remove_indentation("\t x", 1), " x");
        assert_eq!(remove_indentation("x", 3), "x");
    }
}
