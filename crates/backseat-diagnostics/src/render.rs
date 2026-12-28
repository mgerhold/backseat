//! Terminal rendering of diagnostics with annotated source excerpts.
//!
//! This module is the only place that uses Ariadne; no Ariadne type is part of
//! the public API. See [`Renderer`] for the behavior.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::io::{self, Write};
use std::ops::Range;

use ariadne::{Cache, Color, Config, Fmt, Label, Report, ReportKind, Source};
use backseat_base::{FileId, SourceFile, SourceMap, Span, SpanError, TextRange};

use crate::diagnostic::{Diagnostic, Severity};

/// Whether rendered output contains ANSI color escape sequences.
///
/// The choice is always explicit; the renderer never inspects the terminal,
/// environment variables or other global state to decide it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum ColorMode {
    /// Plain text without escape sequences, e.g. for files, pipes and tests.
    Disabled,
    /// Colored output with ANSI escape sequences, for terminals.
    Enabled,
}

impl ColorMode {
    /// Returns `true` for [`ColorMode::Enabled`].
    const fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }

    /// `color` if color is enabled, otherwise `None` (no escape sequences).
    fn filter(self, color: Color) -> Option<Color> {
        self.is_enabled().then_some(color)
    }
}

/// Renders [`Diagnostic`]s as human-readable text with annotated source
/// excerpts, for terminal output.
///
/// The renderer reads file names and source text from a [`SourceMap`]. For
/// every diagnostic it writes:
///
/// - a header line `[code] Severity: message` (`[code] ` only if the
///   diagnostic has a code),
/// - an excerpt of each file referenced by a label, headed by the file name
///   and the one-based `line:column` of the primary label (or of the first
///   label in that file), with the labeled ranges underlined and the label
///   messages attached,
/// - the help messages, then the notes.
///
/// Suggestions ([`Diagnostic::suggestions`]) are not shown: the help
/// messages describe the fix in the terminal.
///
/// # Spans and invalid locations
///
/// Spans are UTF-8 byte ranges; they are converted to character positions
/// before rendering, so underlines are placed correctly in text with
/// multi-byte characters. Line numbers follow the [`SourceMap`] convention
/// (`\n` and `\r\n` end a line, other characters do not).
///
/// The diagnostic model does not validate spans. A label whose span refers to
/// a file that is not in the source map, ends beyond the end of its file or
/// does not lie on UTF-8 character boundaries is not drawn; instead, a note
/// explains that its location cannot be shown. A diagnostic without any
/// drawable label is rendered without a source excerpt. Rendering never
/// panics on such input.
///
/// # Example
///
/// ```
/// use backseat_base::{SourceMap, Span, TextRange, TextSize};
/// use backseat_diagnostics::{ColorMode, Diagnostic, Renderer};
///
/// let mut sources = SourceMap::new();
/// let file = sources.add("main.bs", "let x = y;\n")?;
/// let name = Span::new(file, TextRange::new(TextSize::new(8), TextSize::new(9)));
/// let diagnostic = Diagnostic::error("cannot find `y`")
///     .with_primary_label_message(name, "not found in this scope");
///
/// let mut output = Vec::new();
/// Renderer::new(&sources, ColorMode::Disabled).render(&diagnostic, &mut output)?;
/// let output = String::from_utf8(output)?;
///
/// assert!(output.starts_with("Error: cannot find `y`\n"));
/// assert!(output.contains("main.bs:1:9"));
/// assert!(output.contains("not found in this scope"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Renderer<'a> {
    /// Source of file names and text for the excerpts.
    sources: &'a SourceMap,
    /// Whether the output is colored.
    color: ColorMode,
}

impl<'a> Renderer<'a> {
    /// Creates a renderer that reads files from `sources` and colors its
    /// output according to `color`.
    #[must_use]
    pub const fn new(sources: &'a SourceMap, color: ColorMode) -> Self {
        Self { sources, color }
    }

    /// The color mode of this renderer.
    #[must_use]
    pub const fn color(&self) -> ColorMode {
        self.color
    }

    /// Writes `diagnostic` to `out`.
    ///
    /// # Errors
    ///
    /// Returns any error of writing to `out`. Invalid spans in the diagnostic
    /// are not an error (see the [type documentation](Self)).
    pub fn render<W: Write + ?Sized>(
        &self,
        diagnostic: &Diagnostic,
        out: &mut W,
    ) -> io::Result<()> {
        let mut prepared = PreparedDiagnostic::new(self.sources, diagnostic);
        let notes: Vec<&str> = diagnostic
            .notes()
            .iter()
            .chain(&prepared.extra_notes)
            .map(String::as_str)
            .collect();

        self.write_header(diagnostic, out)?;

        let Some(location) = prepared.location() else {
            let help: Vec<&str> = diagnostic.help().iter().map(String::as_str).collect();
            self.write_messages(out, "Help", &help)?;
            return self.write_messages(out, "Note", &notes);
        };

        // Ariadne writes its own header line, which is replaced by
        // `write_header`: Ariadne has no built-in kind for notes, and a custom
        // kind is colored even when color is disabled. The report is built
        // without message and code, so that its header is exactly one line,
        // which `SkipFirstLine` discards.
        let mut builder = Report::build(ReportKind::Error, location)
            .with_config(Config::new().with_color(self.color.is_enabled()))
            .with_labels(
                prepared
                    .excerpt_order()
                    .into_iter()
                    .map(|label| label.to_ariadne(self.color)),
            );
        for help in diagnostic.help() {
            builder.add_help(help);
        }
        for note in notes {
            builder.add_note(note);
        }
        builder.finish().write(
            &mut prepared.cache,
            SkipFirstLine {
                inner: out,
                skipping: true,
            },
        )
    }

    /// Writes all `diagnostics` to `out` in iteration order, separated by an
    /// empty line.
    ///
    /// Accepts a [`Diagnostics`](crate::Diagnostics) collection, a slice or
    /// any other iterator of diagnostic references.
    ///
    /// # Errors
    ///
    /// Returns the first error of writing to `out`; the remaining diagnostics
    /// are not written.
    pub fn render_all<'d, W: Write + ?Sized>(
        &self,
        diagnostics: impl IntoIterator<Item = &'d Diagnostic>,
        out: &mut W,
    ) -> io::Result<()> {
        for (index, diagnostic) in diagnostics.into_iter().enumerate() {
            if index > 0 {
                writeln!(out)?;
            }
            self.render(diagnostic, out)?;
        }
        Ok(())
    }

    /// Writes the header line `[code] Severity: message`, in the same form
    /// and colors as Ariadne's header.
    fn write_header<W: Write + ?Sized>(
        &self,
        diagnostic: &Diagnostic,
        out: &mut W,
    ) -> io::Result<()> {
        let (title, color) = match diagnostic.severity() {
            Severity::Error => ("Error", Color::Red),
            Severity::Warning => ("Warning", Color::Yellow),
            Severity::Note => ("Note", NOTE_COLOR),
        };
        let code = diagnostic
            .code()
            .map(|code| format!("[{}] ", code.as_str()))
            .unwrap_or_default();
        writeln!(
            out,
            "{} {}",
            format!("{code}{title}:").fg(self.color.filter(color)),
            diagnostic.message()
        )
    }

    /// Writes the help messages or notes of a diagnostic without excerpt, in
    /// the same form as Ariadne below an excerpt (`Help: …`, or `Help 1: …`,
    /// `Help 2: …` for several), indented by two spaces. Continuation lines
    /// of multi-line messages are aligned with the text of the first line.
    fn write_messages<W: Write + ?Sized>(
        &self,
        out: &mut W,
        title: &str,
        messages: &[&str],
    ) -> io::Result<()> {
        for (index, message) in messages.iter().enumerate() {
            let prefix = if messages.len() > 1 {
                format!("{title} {}", index + 1)
            } else {
                title.to_owned()
            };
            let indent = prefix.len() + 2;
            let mut lines = message.lines();
            let first = lines.next().unwrap_or_default();
            writeln!(
                out,
                "  {}: {first}",
                prefix.fg(self.color.filter(NOTE_COLOR))
            )?;
            for line in lines {
                writeln!(out, "  {:indent$}{line}", "")?;
            }
        }
        Ok(())
    }
}

/// Color of the note severity and of the `Help`/`Note` prefixes, matching
/// Ariadne's.
const NOTE_COLOR: Color = Color::Fixed(115);

/// Writer adapter that discards everything up to and including the first
/// `\n` and passes everything after it through to `inner`.
struct SkipFirstLine<'w, W: ?Sized> {
    /// The writer that receives everything after the first line.
    inner: &'w mut W,
    /// Whether the end of the first line has not been written yet.
    skipping: bool,
}

impl<W: Write + ?Sized> Write for SkipFirstLine<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.skipping {
            return self.inner.write(buf);
        }
        if let Some(newline) = buf.iter().position(|&byte| byte == b'\n') {
            self.skipping = false;
            self.inner
                .write_all(buf.get(newline + 1..).unwrap_or_default())?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Location of a label in Ariadne's terms: the file and a range of character
/// (not byte) offsets in its text. The file is an `Option` only to satisfy
/// Ariadne's `Cache` interface conveniently; it is always `Some`.
type CharSpan = (Option<FileId>, Range<usize>);

/// Whether a label is the primary label of its diagnostic.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LabelRole {
    /// The primary label.
    Primary,
    /// A secondary label.
    Secondary,
}

impl LabelRole {
    /// Lowercase name of the role, for messages.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }
}

/// A label whose span was successfully resolved and can be drawn.
#[derive(Debug)]
struct DrawableLabel<'d> {
    /// Primary or secondary.
    role: LabelRole,
    /// The resolved location.
    span: CharSpan,
    /// The label's message, if any.
    message: Option<&'d str>,
}

impl DrawableLabel<'_> {
    /// Converts the label to an Ariadne label. When color is enabled, the
    /// primary label is drawn in red and secondary labels in blue.
    ///
    /// Ariadne underlines only labels with a message, so a label without one
    /// gets an empty message; otherwise its location would only be visible
    /// through color.
    fn to_ariadne(&self, color: ColorMode) -> Label<CharSpan> {
        let mut label =
            Label::new(self.span.clone()).with_message(self.message.unwrap_or_default());
        let label_color = match self.role {
            LabelRole::Primary => Color::Red,
            LabelRole::Secondary => Color::Blue,
        };
        if let Some(label_color) = color.filter(label_color) {
            label = label.with_color(label_color);
        }
        label
    }
}

/// The labels of a diagnostic resolved against the source map, and the
/// source text that Ariadne needs to draw them.
struct PreparedDiagnostic<'d> {
    /// Drawable labels; the primary label (if drawable) comes first.
    labels: Vec<DrawableLabel<'d>>,
    /// Notes explaining labels that cannot be drawn.
    extra_notes: Vec<String>,
    /// Text of every file referenced by a drawable label.
    cache: SourceCache<'d>,
}

impl<'d> PreparedDiagnostic<'d> {
    /// Resolves the labels of `diagnostic` against `sources`.
    fn new(sources: &'d SourceMap, diagnostic: &'d Diagnostic) -> Self {
        let mut prepared = Self {
            labels: Vec::new(),
            extra_notes: Vec::new(),
            cache: SourceCache {
                sources,
                files: HashMap::new(),
            },
        };
        if let Some(label) = diagnostic.primary_label() {
            prepared.add(LabelRole::Primary, label.span(), label.message());
        }
        for label in diagnostic.secondary_labels() {
            prepared.add(LabelRole::Secondary, label.span(), Some(label.message()));
        }
        prepared
    }

    /// Adds a drawable label, or a note explaining why it cannot be drawn.
    fn add(&mut self, role: LabelRole, span: Span, message: Option<&'d str>) {
        match self.cache.resolve(span) {
            Ok(span) => self.labels.push(DrawableLabel {
                role,
                span,
                message,
            }),
            Err(error) => {
                let role = role.as_str();
                let message = message
                    .map(|message| format!(" \"{message}\""))
                    .unwrap_or_default();
                let reason = unresolvable_reason(self.cache.sources, &error);
                self.extra_notes.push(format!(
                    "cannot show the location of the {role} label{message}: {reason}"
                ));
            }
        }
    }

    /// Location for the excerpt headers: the primary label's if it is
    /// drawable, otherwise the first drawable label's, or `None` if no label
    /// can be drawn.
    fn location(&self) -> Option<CharSpan> {
        self.labels.first().map(|label| label.span.clone())
    }

    /// The drawable labels in the order in which Ariadne should draw them:
    /// grouped by file, with files in the order of their first label (so the
    /// primary label's file comes first), and by position within each file.
    ///
    /// Ariadne starts a new excerpt whenever a label is in a different file
    /// or ends on an earlier line than the label before it. This order keeps
    /// all labels of a file in one excerpt, except when a multi-line label
    /// ends after a later label in the same file.
    fn excerpt_order(&self) -> Vec<&DrawableLabel<'d>> {
        let file_rank = |file: Option<FileId>| {
            self.labels
                .iter()
                .position(|label| label.span.0 == file)
                .unwrap_or_default()
        };
        let mut labels: Vec<_> = self.labels.iter().collect();
        labels.sort_by_key(|label| {
            (
                file_rank(label.span.0),
                label.span.1.start,
                label.span.1.end,
            )
        });
        labels
    }
}

/// Ariadne source cache over a [`SourceMap`], holding the files that are
/// referenced by drawable labels.
struct SourceCache<'a> {
    /// The source map that file names and text are read from.
    sources: &'a SourceMap,
    /// Ariadne's line-split copy of every referenced file.
    files: HashMap<FileId, Source<Cow<'a, str>>>,
}

impl SourceCache<'_> {
    /// Validates `span`, converts it to character offsets and loads its file.
    fn resolve(&mut self, span: Span) -> Result<CharSpan, SpanError> {
        let file = span.file();
        let source = self
            .sources
            .get(file)
            .ok_or(SpanError::UnknownFile { file })?;
        // Checks that the range is in bounds and on character boundaries, so
        // the conversion to character offsets below is exact.
        self.sources.resolve(span)?;
        let text = source.text();
        let range = span.range();
        let chars = char_offset(text, range.start().into())..char_offset(text, range.end().into());
        self.files
            .entry(file)
            .or_insert_with(|| Source::from(normalize_line_breaks(text)));
        Ok((Some(file), chars))
    }
}

impl<'a> Cache<Option<FileId>> for SourceCache<'a> {
    type Storage = Cow<'a, str>;

    fn fetch(&mut self, id: &Option<FileId>) -> Result<&Source<Self::Storage>, impl fmt::Debug> {
        id.as_ref()
            .and_then(|file| self.files.get(file))
            .ok_or("file is not referenced by a drawable label")
    }

    fn display<'b>(&self, id: &'b Option<FileId>) -> Option<impl fmt::Display + 'b> {
        id.and_then(|file| self.sources.get(file))
            .map(|file| file.name().to_owned())
    }
}

/// Explains why a span cannot be resolved, naming its file by its display
/// name rather than by its [`FileId`].
///
/// Byte ranges and offsets stay visible, since an unresolvable span is
/// usually a compiler bug that they help to find.
fn unresolvable_reason(sources: &SourceMap, error: &SpanError) -> String {
    let name = |span: Span| sources.get(span.file()).map(SourceFile::name);
    match *error {
        SpanError::UnknownFile { .. } => {
            "the span refers to a file that is not part of the source map".to_owned()
        }
        SpanError::OutOfBounds { span, file_len } => name(span).map_or_else(
            || error.to_string(),
            |name| {
                format!(
                    "span bytes {} exceed the length of `{name}` ({} bytes)",
                    byte_range(span.range()),
                    u32::from(file_len)
                )
            },
        ),
        SpanError::NotCharBoundary { span, offset } => name(span).map_or_else(
            || error.to_string(),
            |name| {
                format!(
                    "offset {} of span bytes {} in `{name}` is not on a UTF-8 character boundary",
                    u32::from(offset),
                    byte_range(span.range())
                )
            },
        ),
        // Future variants: their message does not expose internal
        // representations either.
        _ => error.to_string(),
    }
}

/// Formats a byte range as `start..end`, e.g. `5..6`.
fn byte_range(range: TextRange) -> String {
    format!("{}..{}", u32::from(range.start()), u32::from(range.end()))
}

/// Number of characters in `text` before byte offset `byte`, which must be a
/// character boundary.
fn char_offset(text: &str, byte: usize) -> usize {
    text.char_indices()
        .take_while(|&(index, _)| index < byte)
        .count()
}

/// Replaces the characters that Ariadne treats as line breaks but the
/// [`SourceMap`] does not (a lone `\r`, vertical tab, form feed, U+0085,
/// U+2028 and U+2029) with spaces, so that rendered line numbers agree with
/// [`SourceMap::line_col`].
///
/// Each replaced character is a single character, so character offsets are
/// unchanged; Ariadne draws these whitespace characters as spaces anyway.
fn normalize_line_breaks(text: &str) -> Cow<'_, str> {
    let is_extra_break = |(index, c): (usize, char)| match c {
        '\r' => text.as_bytes().get(index + 1) != Some(&b'\n'),
        '\x0B' | '\x0C' | '\u{0085}' | '\u{2028}' | '\u{2029}' => true,
        _ => false,
    };
    if !text.char_indices().any(is_extra_break) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.char_indices()
            .map(|(index, c)| if is_extra_break((index, c)) { ' ' } else { c })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use backseat_base::TextSize;

    use super::*;

    /// Span of the byte range `start..end` in `file`.
    fn span(file: FileId, start: u32, end: u32) -> Span {
        Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    }

    #[test]
    fn unresolvable_reason_names_known_files() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "ä").unwrap();
        let error = |span| sources.resolve(span).unwrap_err();

        assert_eq!(
            unresolvable_reason(&sources, &error(span(file, 0, 5))),
            "span bytes 0..5 exceed the length of `main.bs` (2 bytes)"
        );
        assert_eq!(
            unresolvable_reason(&sources, &error(span(file, 1, 2))),
            "offset 1 of span bytes 1..2 in `main.bs` is not on a UTF-8 character boundary"
        );
    }

    #[test]
    fn unresolvable_reason_does_not_expose_unknown_file_ids() {
        let mut other = SourceMap::new();
        let file = other.add("main.bs", "ä").unwrap();
        let error = |span| other.resolve(span).unwrap_err();
        let sources = SourceMap::new();

        assert_eq!(
            unresolvable_reason(&sources, &SpanError::UnknownFile { file }),
            "the span refers to a file that is not part of the source map"
        );
        // Range errors of a file that is missing from the given map fall back
        // to the error's own message, which names the file by number.
        assert_eq!(
            unresolvable_reason(&sources, &error(span(file, 0, 5))),
            "span bytes 0..5 exceed the length of file #0 (2 bytes)"
        );
        assert_eq!(
            unresolvable_reason(&sources, &error(span(file, 1, 2))),
            "offset 1 of span bytes 1..2 in file #0 is not on a UTF-8 character boundary"
        );
    }

    #[test]
    fn char_offset_counts_characters_before_a_byte_offset() {
        let text = "aä€😀b";
        assert_eq!(char_offset(text, 0), 0);
        assert_eq!(char_offset(text, 1), 1);
        assert_eq!(char_offset(text, 3), 2);
        assert_eq!(char_offset(text, 6), 3);
        assert_eq!(char_offset(text, 10), 4);
        assert_eq!(char_offset(text, 11), 5);
    }

    #[test]
    fn normalize_line_breaks_keeps_lf_and_crlf() {
        assert!(matches!(
            normalize_line_breaks("a\nb\r\nc"),
            Cow::Borrowed("a\nb\r\nc")
        ));
    }

    #[test]
    fn normalize_line_breaks_replaces_other_breaks_with_spaces() {
        let text = "a\rb\x0Bc\x0Cd\u{85}e\u{2028}f\u{2029}g\r\nh\r";
        let normalized = normalize_line_breaks(text);
        assert_eq!(normalized, "a b c d e f g\r\nh ");
        assert_eq!(normalized.chars().count(), text.chars().count());
    }

    #[test]
    fn skip_first_line_discards_the_first_line_across_writes() {
        let mut output = Vec::new();
        let mut writer = SkipFirstLine {
            inner: &mut output,
            skipping: true,
        };
        writer.write_all(b"header ").unwrap();
        writer.write_all(b"line\nfirst").unwrap();
        writer.write_all(b" kept\nsecond kept\n").unwrap();
        writer.flush().unwrap();

        assert_eq!(output, b"first kept\nsecond kept\n");
    }
}
