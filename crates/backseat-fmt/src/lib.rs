//! The source formatter of the Backseat language: [`format()`] turns a source text into its
//! formatted text, following decision record 0008 (`docs/decisions/0008-formatting-rules.md`),
//! which is authoritative, and [`format_project_file()`] does the same for a project file,
//! `project.bs` (decision 0025, §18).
//!
//! The formatter works on the lossless CST of `backseat-syntax`, runs no semantic analysis and
//! builds without LLVM and without the interpreter. It has no configuration.
//!
//! # Operator sets
//!
//! The bodies of a module are parsed with its **operator set** (decision 0033, §11, "The
//! formatter"), which the caller passes to [`format()`]. The sets are built from the modules'
//! texts without executing code, by the operator-set builder of `backseat-library`:
//!
//! - [`project_operator_sets`] for the modules of a project, which the caller discovers and reads
//!   (decision 0025, §2): each module's own operator and precedence declarations, its operator
//!   imports and `core`'s prelude unless it opts out with `prelude = false;`;
//! - [`single_file_operator_set`] for a single file (decision 0025, Q4), also a module formatted
//!   on its own (`backseat fmt src/main.bs`): the prelude, its own operators and its imports from
//!   `core`. An operator import from another module makes its symbol known but unresolved, so a
//!   body that uses it stops silently and is kept as written.
//!
//! The builder's diagnostics are not reported: the formatter reports only lexical and syntax
//! diagnostics (decision 0008, §7). The contents of a token-sequence literal are parsed with the
//! set of the module in which the literal is written (decision 0032, §17, "Literal contents").
//!
//! # Rules in short
//!
//! - Four spaces per indentation level, LF line endings, no trailing whitespace (also inside
//!   comments), exactly one final `\n`; a file without elements becomes a single `\n`.
//! - Exactly one blank line between declarations (functions, extern declarations, compile-time
//!   blocks and initializations); no blank lines at the start and end of the file; blank lines next to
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
//! - The initialization `init {` (decision 0026, §15) like a compile-time block: one
//!   registration per line one level deeper, `}` alone at column 1 (`init { }` if truly empty);
//!   comments between `init` and `{` are continuation positions. It is a declaration for blank
//!   lines: exactly one blank line after the last import before it, and after it before the
//!   next declaration. A misplaced or second `init` has a syntax error whose labels overlap it
//!   (for a second one, also the first `init`), so it is kept verbatim.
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
//!   `$(expression)` and never split. A marked path `#add_i32`, `#shapes::Point` (decision
//!   0035, §8) is one unit where a name or a type name refers to something and as the path of
//!   an attribute (`[[#derive::add_fields]]`), written without spaces; in any other position,
//!   such as a declared name, the contents fail to parse and are kept as written. The contents
//!   are parsed with the operator set of the enclosing text; contents with a diagnostic, or in
//!   which the expression parser stops silently, are kept as written. Other contents are kept as
//!   written, apart from LF line
//!   endings and trailing whitespace. A literal is measured up to its first line break in the
//!   width check. The contents are parsed, never executed; at most 16 nested literals are
//!   formatted.
//! - `comptime expression` and `comptime let name = initializer;` (decision 0009): each
//!   statement on its own line at the body's indentation, the tail expression on its own line;
//!   a blank line after a statement is kept as exactly one. Comments inside these constructs
//!   are in continuation positions, as in a header.
//! - Imports (decision 0025, §18): `import shapes::Point;` with no spaces around `::` and
//!   none before `;`, one import per line, no blank lines between imports and exactly one
//!   blank line after the last import, before the first declaration or comment that follows
//!   it. The imports are **sorted by path** in the module-path order of decision 0025, §13
//!   (segment by segment, each by Unicode scalar values, a prefix first; all segments count,
//!   the declaration's name included); equal paths keep their order. An operator import
//!   `import digits::operator <>;` (decision 0033, §10, §15) is written with one space between
//!   `operator` and the symbol and none elsewhere, and sorts with the others by its path text: the
//!   module path, then `operator <>` as the last segment, compared by Unicode scalar values
//!   (`import digits::join;` before `import digits::operator <>;`). Comments move with the
//!   imports: the comments before an import, after the previous import and its trailing
//!   comments, move with it without blank lines; trailing comments stay on their import's
//!   line; comments inside an import are continuation positions. The comments before the
//!   first import up to the last blank line before it are a **file header**, which stays at
//!   the top, followed by exactly one blank line. The imports are not sorted, only formatted
//!   in place, if any import of the file is erroneous (R9.22), or if a verbatim region lies
//!   among them or directly follows the last one on its line.
//! - `export` (decision 0025, §18) stays on the declaration's line, separated by one space:
//!   `export function count() ~> I32 {`; comments between `export` and the next keyword are
//!   continuation positions, as inside a header. Qualified names such as
//!   `geometry::shapes::area()` and `p: shapes::Point;` have no spaces around `::`.
//! - Attributes (decision 0036, §15): each attribute on its own line directly above its
//!   declaration or member, at its indentation, written `[[derive::add_fields]]` without
//!   spaces; `export` and the declaration's keyword follow on the next line. No blank line
//!   between the attributes or after the last one; the blank line between two declarations
//!   stands before the first leading comment or attribute of the second. Comments keep their
//!   positions: an own-line comment between attributes stays on its own line, a comment after
//!   `]]` stays a trailing comment, a block comment between the brackets stays inline
//!   (`[ /* c */ [a]]`), and a line comment there continues the attribute on a continuation
//!   line. A declaration's extent starts at its first leading comment or attribute; a
//!   declaration or member with an attribute diagnostic (such as attributes after `export` or
//!   on a function) is kept verbatim.
//! - Project files ([`format_project_file()`]): `project shapes_demo;` on one line, with
//!   comments and blank lines by the rules of a file; an erroneous declaration is kept
//!   verbatim.
//! - Comments keep their position: own-line comments are re-indented, trailing comments follow
//!   their code after one space, inline comments get one space on each side. A comment after
//!   `{` (or after the `(` of a call with arguments) moves to the next line; an inline comment
//!   at a layout line break moves with the next element, except before `}` and `)`. Where a
//!   comment forces a line break that the layout does not have, the code continues on a
//!   continuation line one level deeper; line comments and multi-line block comments always end
//!   their line. The lines of a multi-line block comment move together with its first line. In
//!   a comment-only body, each comment is on its own line.
//! - Operators (decision 0032, §17): infix operators with one space on both sides
//!   (`a + b * c`), prefix operators attached to their operand (`-x`, `-(a + b)`), except for
//!   one space before an operand that starts with a run (`- -x`), so that two runs are never
//!   written next to each other. Parentheses `(a + b)` have no space inside and are never
//!   inserted or removed. Positions inside an operator application and inside parentheses are
//!   continuation positions for comments. The bodies are parsed with the operator environment
//!   that [`format()`] is given (see [Operator sets](#operator-sets)); a body with an operator
//!   that is not in it (`E0024`, an operator that is not active),
//!   operators that need parentheses (`E0079`) or a silent stop at an operator of an error
//!   group (decision 0032, §7) or at a known but unresolved operator (decision 0033, §11) is
//!   erroneous and kept as written.
//! - Long operator chains (decision 0032, §17): the **outermost chain** of an expression (the
//!   operator applications at its top, below a `comptime` and through prefix operators, not
//!   inside parentheses, arguments, literals or blocks) is **broken** when a comment at its
//!   top level forces a line break or when its flat text, with the text before it on its line
//!   and the `,`, `)` or `;` that follows it, does not fit in 100 columns (measured up to the
//!   first line break that the output must contain); inside a flat argument list it stays
//!   flat. A broken chain keeps its first operand on the line where the expression starts and
//!   starts a new line, one level deeper, before each operator of its loosest group on its
//!   spine (for a left-associative group the left operands of the same group, for a
//!   right-associative one the right operands); other chains and parentheses are never broken
//!   at operators.
//! - Operator and precedence declarations (decision 0032, §17, "Declarations") on one line,
//!   never split for the width, with a space between the words and around `=`, none inside
//!   the parentheses, before `,` and `;` or around `::`:
//!   `export infix operator <> (Joining, left) = digits::join;`,
//!   `precedence Joining above Additive, below Multiplicative;`. They are declarations for
//!   blank lines.
//! - The preamble (decision 0033, §15): the prelude directive on the first line of the file's
//!   items, after a file header comment, written `prelude = false;` with one space on each side
//!   of `=`, then exactly one blank line, then the sorted imports. A trailing comment stays on
//!   the directive's line.
//! - Lines are at most 100 columns wide (in Unicode scalar values, trailing comments not
//!   counted) where calls and operator chains can be split: calls are split from the outermost inwards, one argument
//!   per line with a trailing comma and the `)` on its own line. The `,`, `(` or `;` that
//!   follows a call is counted; there is no line break after `comptime` or `=`. An author's
//!   trailing comma, or a comment that forces a line break inside the argument list, keeps the
//!   call split.
//!
//! # Syntax errors
//!
//! Only declarations (functions, extern declarations, compile-time blocks, initializations,
//! classes, imports, operator and precedence declarations, the prelude directive and the
//! `project` declaration of a project file) without lexical or syntax
//! diagnostics are
//! formatted. A declaration is erroneous if a label of a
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
//!   before the `)` of split argument and parameter lists, and for the order of the imports,
//!   each of which moves as a whole when the imports are sorted.
//! - **Comments:** the comment texts are unchanged except for whitespace at the ends of lines
//!   and at the starts of lines after the first; their order changes only where they move with
//!   sorted imports. Sorting a sorted import section changes nothing.
//! - **Verbatim regions** of `x` occur unchanged and in order in `fmt`, and the diagnostics of
//!   `fmt` have the same messages as those of `x`.
//! - **No panics.**
//!
//! # Example
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::OperatorEnvironment;
//!
//! let text = "function answer()~>I32{42}\nfunction main() ~> I32 { answer( ) }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("answer.bs", text)?;
//!
//! let formatted = backseat_fmt::format(file, text, &OperatorEnvironment::new())?;
//! assert!(formatted.diagnostics().is_empty());
//! assert_eq!(
//!     formatted.text(),
//!     "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n"
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod class;
mod function;
mod grammar;
mod imports;
mod input;
mod literal;
mod plan;
mod writer;

use backseat_base::{FileId, ModulePath, TextRange};
use backseat_diagnostics::Diagnostics;
use backseat_library::{Mode, ModuleSource};
pub use backseat_syntax::{OperatorEnvironment, TextTooLargeError};

use backseat_syntax::SyntaxNode;

use crate::input::Input;
use crate::plan::{FilePlan, Item};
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

/// Formats `text`, the source text of `file` (decision 0008): a module or a single file, whose
/// bodies are parsed with the operators of `environment` (decision 0032, §17).
///
/// The environment is the operator set of the module (decision 0033, §11): one of
/// [`project_operator_sets`] for a module of a project, [`single_file_operator_set`] for a single
/// file. It also parses the contents of the token-sequence literals of the text (decision 0032,
/// §17, "Literal contents"). The formatter never executes code.
///
/// `file` is only used for the spans of the returned diagnostics.
///
/// # Errors
///
/// Returns [`TextTooLargeError`] if `text` is too large to be parsed (more than `u32::MAX`
/// bytes).
pub fn format(
    file: FileId,
    text: &str,
    environment: &OperatorEnvironment,
) -> Result<Formatted, TextTooLargeError> {
    let parse = backseat_syntax::parse_with_environment(file, text, environment)?;
    Ok(format_parse(
        file,
        text,
        &parse.syntax(),
        parse.diagnostics(),
        environment,
    ))
}

/// Builds the operator set of every module of a project from the modules' texts, without
/// executing code (decision 0033, §11, "The formatter").
///
/// `modules` are the project's modules, each with its path, its file and its text, as the caller
/// discovered and read them (decision 0025, §2). Returns the environment of each module, in the
/// order given, for [`format()`].
///
/// The sets come from each module's own operator and precedence declarations, its operator
/// imports and the prelude, `core`'s exported operators, unless the module opts out with
/// `prelude = false;`. The builder's diagnostics (such as `E0066`, an operator import that names
/// nothing) are not returned: the formatter reports only lexical and syntax diagnostics
/// (decision 0008, §7). A use of an operator whose import fails is a silent stop of the
/// expression parser, so its body is kept as written.
///
/// # Errors
///
/// Returns [`TextTooLargeError`] if a text is too large to be parsed (more than `u32::MAX`
/// bytes).
pub fn project_operator_sets(
    modules: &[(ModulePath, FileId, &str)],
) -> Result<Vec<OperatorEnvironment>, TextTooLargeError> {
    operator_sets(modules, Mode::Project)
}

/// Builds the operator set of the single file `file` with the text `text`, without executing
/// code (decision 0033, §11, "The formatter"; decision 0025, Q4).
///
/// The set holds the prelude, the file's own operators and its operator imports from `core`.
/// An operator import from any other module
/// makes its symbol known but unresolved, so a body that uses it is kept as written; this is how
/// `backseat fmt src/main.bs` formats a module of a project on its own.
///
/// # Errors
///
/// Returns [`TextTooLargeError`] if `text` is too large to be parsed (more than `u32::MAX`
/// bytes).
pub fn single_file_operator_set(
    file: FileId,
    text: &str,
) -> Result<OperatorEnvironment, TextTooLargeError> {
    let mut environments = operator_sets(&[(ModulePath::empty(), file, text)], Mode::SingleFile)?;
    Ok(environments.pop().unwrap_or_default())
}

/// The operator sets of `modules`, a program given in `mode`, with `core` mounted in a file after
/// theirs.
fn operator_sets(
    modules: &[(ModulePath, FileId, &str)],
    mode: Mode,
) -> Result<Vec<OperatorEnvironment>, TextTooLargeError> {
    let structures = modules
        .iter()
        .map(|(_, file, text)| backseat_syntax::parse_structure(*file, text))
        .collect::<Result<Vec<_>, _>>()?;
    let sources = modules
        .iter()
        .zip(&structures)
        .map(|((path, file, text), structure)| {
            ModuleSource::new(path.clone(), *file, text, structure.source_file())
        })
        .collect();
    // `core`'s file only labels the builder's diagnostics, which are dropped; it differs from
    // the modules' files.
    let core = modules
        .iter()
        .map(|(_, file, _)| *file)
        .max()
        .and_then(FileId::next)
        .unwrap_or(FileId::FIRST);
    let (environments, _) = backseat_library::build_with_core(sources, mode, core)?.into_parts();
    Ok(environments)
}

/// Formats `text`, the source text of the project file `file` (`project.bs`, decision 0025).
///
/// The text is parsed with [`backseat_syntax::parse_project_file`] and formatted by §18:
/// `project shapes_demo;` on one line, with comments and blank lines by the rules of a file.
///
/// `file` is only used for the spans of the returned diagnostics.
///
/// # Errors
///
/// Returns [`TextTooLargeError`] if `text` is too large to be parsed (more than `u32::MAX`
/// bytes).
pub fn format_project_file(file: FileId, text: &str) -> Result<Formatted, TextTooLargeError> {
    let parse = backseat_syntax::parse_project_file(file, text, None)?;
    Ok(format_parse(
        file,
        text,
        &parse.syntax(),
        parse.diagnostics(),
        &input::NO_OPERATORS,
    ))
}

/// Formats `text`, the source text of `file`, whose CST is rooted at `root` and was parsed with
/// `environment`, given its lexical and syntax diagnostics.
fn format_parse(
    file: FileId,
    text: &str,
    root: &SyntaxNode,
    diagnostics: &Diagnostics,
    environment: &OperatorEnvironment,
) -> Formatted {
    let input = Input::new(file, text, root, 0, environment);
    let plan = plan::plan(&input, root, diagnostics.as_slice());
    let mut verbatim_regions = Vec::new();
    plan::verbatim_regions(&plan.items, &mut verbatim_regions);
    Formatted {
        text: write_file(&input, &plan),
        diagnostics: diagnostics.clone(),
        verbatim_regions,
    }
}

/// Writes the top-level items of a file (decision 0008, §2, §3 and §7).
fn write_file(input: &Input<'_>, plan: &FilePlan) -> String {
    let mut writer = Writer::new(input);
    let ends_verbatim = matches!(plan.items.last(), Some(Item::Verbatim(_)));
    write_items(&mut writer, plan);
    if writer.is_empty() || !ends_verbatim {
        writer.final_newline();
    }
    writer.finish()
}

/// What was written last by [`write_items`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Previous {
    /// Nothing: the start of the file.
    Start,
    /// An import.
    Import,
    /// Another declaration.
    Declaration,
}

/// Writes the top-level items of a file or of the contents of a token-sequence literal, without
/// a final newline (decision 0008, §3 and §7; decision 0025, §18).
pub(crate) fn write_items(writer: &mut Writer<'_, '_>, plan: &FilePlan) {
    let input = writer.input();
    let mut previous = Previous::Start;
    let mut rest = plan.items.as_slice();
    if let Some((directive, after)) = split_directive(rest) {
        // The prelude directive on the first line of the items, after the comments before it
        // (decision 0033, §15), with the comments on its line.
        let comments: Vec<GapItem> = rest.iter().map_while(comment).collect();
        let y_newlines = input.newlines_before(*directive.elements.start());
        write_gap(writer, &comments, y_newlines, Previous::Start, false);
        function::write_declaration(writer, directive);
        previous = Previous::Declaration;
        rest = after;
        let trailing = rest
            .iter()
            .take_while(|item| {
                matches!(item, Item::Comment(index) if input.newlines_before(*index) == Some(0))
            })
            .count();
        if let Some(section) = rest
            .get(trailing..)
            .and_then(|after_trailing| imports::section(input, after_trailing))
        {
            // Exactly one blank line between the directive and the sorted imports.
            let (line, after_line) = rest.split_at(trailing);
            let line: Vec<GapItem> = line.iter().filter_map(comment).collect();
            writer.gap(&line, None, false, &Gap::free_without_blank_lines());
            writer.line_break(0, true);
            rest = after_line.get(section.end()..).unwrap_or_default();
            let sort = plan.sort_imports && !matches!(rest.first(), Some(Item::Verbatim(_)));
            imports::write_section(writer, section, sort);
            previous = Previous::Import;
        }
    } else if let Some(section) = imports::section(input, rest) {
        rest = plan.items.get(section.end()..).unwrap_or_default();
        // A verbatim region directly after the section continues the line of the last import
        // in the input (with stray tokens such as `/`), so that import stays last.
        let sort = plan.sort_imports && !matches!(rest.first(), Some(Item::Verbatim(_)));
        imports::write_section(writer, section, sort);
        previous = Previous::Import;
    }
    // The comments and verbatim regions since the last declaration or the start of the file.
    let mut pending: Vec<GapItem> = Vec::new();
    for item in rest {
        match item {
            Item::Comment(index) => pending.push(GapItem::Comment(*index)),
            Item::Verbatim(range) => pending.push(GapItem::Verbatim(*range)),
            Item::Declaration(declaration) => {
                let y_newlines = input.newlines_before(*declaration.elements.start());
                write_gap(
                    writer,
                    &pending,
                    y_newlines,
                    previous,
                    declaration.is_import(),
                );
                pending.clear();
                function::write_declaration(writer, declaration);
                previous = if declaration.is_import() {
                    Previous::Import
                } else {
                    Previous::Declaration
                };
            }
        }
    }
    let has_verbatim = pending
        .iter()
        .any(|item| matches!(item, GapItem::Verbatim(_)));
    if previous == Previous::Import && !has_verbatim {
        after_imports(writer, &pending, None);
    } else {
        writer.gap(
            &pending,
            None,
            previous == Previous::Start,
            &Gap::free(0, 0),
        );
    }
}

/// The prelude directive of `items` if it is their first declaration with only comments before
/// it, and the items after it.
fn split_directive(items: &[Item]) -> Option<(&plan::Declaration, &[Item])> {
    let position = items
        .iter()
        .position(|item| !matches!(item, Item::Comment(_)))?;
    match items.get(position)? {
        Item::Declaration(declaration)
            if declaration.node.kind() == backseat_syntax::SyntaxKind::PreludeDirective =>
        {
            Some((declaration, items.get(position + 1..).unwrap_or_default()))
        }
        Item::Declaration(_) | Item::Comment(_) | Item::Verbatim(_) => None,
    }
}

/// The gap item of `item` if it is a comment.
const fn comment(item: &Item) -> Option<GapItem> {
    match item {
        Item::Comment(index) => Some(GapItem::Comment(*index)),
        Item::Declaration(_) | Item::Verbatim(_) => None,
    }
}

/// Writes the gap `pending` after `previous` and before a declaration, an import if `import`,
/// whose first element has `y_newlines` line breaks before it.
fn write_gap(
    writer: &mut Writer<'_, '_>,
    pending: &[GapItem],
    y_newlines: Option<usize>,
    previous: Previous,
    import: bool,
) {
    let has_verbatim = pending
        .iter()
        .any(|item| matches!(item, GapItem::Verbatim(_)));
    match previous {
        Previous::Start => writer.gap(pending, y_newlines, true, &Gap::free(0, 0)),
        _ if has_verbatim => writer.gap(pending, y_newlines, false, &Gap::free(0, 0)),
        Previous::Import if import => {
            writer.gap(pending, y_newlines, false, &Gap::between_imports());
        }
        Previous::Import => after_imports(writer, pending, y_newlines),
        Previous::Declaration => {
            writer.gap(pending, y_newlines, false, &Gap::between_declarations(0));
        }
    }
}

/// Writes the comments `pending` after the last import, before a declaration whose first
/// element has `y_newlines` line breaks before it or before the end of the file if `None`
/// (decision 0025, §18): the trailing comments of the import stay on its line, and exactly one
/// blank line follows, before the first declaration or comment.
fn after_imports(writer: &mut Writer<'_, '_>, pending: &[GapItem], y_newlines: Option<usize>) {
    let input = writer.input();
    let trailing = pending
        .iter()
        .take_while(|item| {
            matches!(item, GapItem::Comment(index) if input.newlines_before(*index) == Some(0))
        })
        .count();
    let (trailing, rest) = pending.split_at(trailing);
    writer.gap(trailing, None, false, &Gap::free_without_blank_lines());
    if rest.is_empty() && y_newlines.is_none() {
        return;
    }
    writer.line_break(0, true);
    writer.gap(rest, y_newlines, true, &Gap::free(0, 0));
}
