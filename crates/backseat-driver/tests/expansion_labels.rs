//! Tests of the expansion labels of decision 0034, §11 through the driver API: a diagnostic in
//! expanded code is traced to the use whose expansion it comes from, also when the operator is
//! used more than once (#534), and the failure of a transformer, hook or attribute run in
//! expanded code gets its labels before it becomes a secondary label (#537).
#![cfg(test)]

use std::path::{Path, PathBuf};

use backseat_base::{ModulePath, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, Renderer};
use backseat_driver::Compilation;
use tempfile::TempDir;

/// A diagnostic as the tests compare it: its code, its primary label as `file:line:col message`,
/// its secondary labels in the same form, in order, and its notes.
#[derive(Debug, PartialEq, Eq)]
struct Labeled {
    /// The code.
    code: String,
    /// The primary label.
    primary: String,
    /// The secondary labels, in order.
    secondary: Vec<String>,
    /// The notes.
    notes: Vec<String>,
}

/// `span` of `compilation` as `file:line:col`, with the last component of the file's name and
/// one-based positions.
fn position(compilation: &Compilation, span: Span) -> String {
    let name = compilation.sources().get(span.file()).unwrap().name();
    let name = Path::new(name).file_name().unwrap().to_string_lossy();
    let at = compilation
        .sources()
        .line_col(span.file(), span.range().start())
        .unwrap();
    format!("{name}:{}:{}", at.line() + 1, at.column() + 1)
}

/// The diagnostic `diagnostic` of `compilation` as the tests compare it.
fn labeled(compilation: &Compilation, diagnostic: &Diagnostic) -> Labeled {
    let primary = diagnostic.primary_label().unwrap();
    Labeled {
        code: diagnostic.code().unwrap().as_str().to_owned(),
        primary: format!(
            "{} {}",
            position(compilation, primary.span()),
            primary.message().unwrap_or_default()
        ),
        secondary: diagnostic
            .secondary_labels()
            .iter()
            .map(|label| {
                format!(
                    "{} {}",
                    position(compilation, label.span()),
                    label.message()
                )
            })
            .collect(),
        notes: diagnostic.notes().to_vec(),
    }
}

/// The diagnostics of `compilation` as the tests compare them.
fn all_labeled(compilation: &Compilation) -> Vec<Labeled> {
    compilation
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| labeled(compilation, diagnostic))
        .collect()
}

/// Writes `text` to `program.bs` in `dir` and loads it.
fn load(dir: &TempDir, text: &str) -> Compilation {
    let path: PathBuf = dir.path().join("program.bs");
    std::fs::write(&path, text).unwrap();
    Compilation::load(&path).unwrap()
}

/// The diagnostics of the single file `text` as the tests compare them.
fn file_labeled(text: &str) -> Vec<Labeled> {
    let dir = TempDir::new().unwrap();
    all_labeled(&load(&dir, text))
}

/// `Labeled` from string slices.
fn expected(code: &str, primary: &str, secondary: &[&str], notes: &[&str]) -> Labeled {
    Labeled {
        code: code.to_owned(),
        primary: primary.to_owned(),
        secondary: secondary.iter().map(|&label| label.to_owned()).collect(),
        notes: notes.iter().map(|&note| note.to_owned()).collect(),
    }
}

/// The label "operator declared here" on `core`'s `+`.
const CORE_PLUS: &str = "core.bs:92:23 operator declared here";
/// The label "operator declared here" on `core`'s `*`.
const CORE_TIMES: &str = "core.bs:100:23 operator declared here";

#[test]
fn an_invalid_output_used_twice_is_traced_to_each_use() {
    // Regression test for #534: both uses of `<->` expand to `unit` at the same span of the
    // literal, and the span-to-use map traced both `E0012` (mismatched types) to one of them, so
    // `main`'s error had "expanded from this use of `<->`" on `3 <-> 4` in `other`.
    let digits = "export precedence Joining;

export infix operator <-> (Joining, left) = wrong;

function wrong(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ unit }`
}
";
    let main = "import digits::operator <->;

function main() ~> I32 {
    1 <-> 2
}

function other() ~> I32 {
    3 <-> 4
}
";
    let compilation = Compilation::load_project_in_memory(
        "",
        "project invalid_output;\n",
        [("digits", digits), ("main", main)]
            .map(|(path, text)| (ModulePath::new([path]), text.to_owned())),
    )
    .unwrap();
    let message = "digits.bs:6:8 expected `I32`, found `Unit`";
    let declared = "digits.bs:3:23 operator declared here";
    assert_eq!(
        all_labeled(&compilation),
        [
            expected(
                "E0012",
                message,
                &[
                    "main.bs:3:20 return type declared here",
                    "main.bs:4:7 expanded from this use of `<->`",
                    declared
                ],
                &[]
            ),
            expected(
                "E0012",
                message,
                &[
                    "main.bs:7:21 return type declared here",
                    "main.bs:8:7 expanded from this use of `<->`",
                    declared
                ],
                &[]
            ),
        ]
    );
}

#[test]
fn an_overflow_of_cores_plus_is_labeled_at_the_use_that_overflowed() {
    // Regression test for #534: the overflow in `over` had "overflows here" and "expanded from
    // this use of `+`" on `1 + 1` in `a`, the first use of `+` in the file, or another one,
    // depending on the run.
    let text = "function a() ~> I32 {
    1 + 1
}

function over() ~> I32 {
    comptime 2147483647 + 1
}

function pick(x: I32, y: I32) ~> I32 {
    y
}

function same() ~> I32 {
    comptime pick(3 + 3, 2147483647 + 2)
}

function nested() ~> I32 {
    comptime (4 + 4) * (2147483647 + 3)
}

function main() ~> I32 {
    0
}
";
    assert_eq!(
        file_labeled(text),
        [
            expected(
                "E0082",
                "program.bs:6:14 overflows here",
                &[
                    "program.bs:6:5 evaluated at compile time here",
                    "program.bs:6:25 expanded from this use of `+`",
                    CORE_PLUS
                ],
                &[]
            ),
            // Two uses of `+` in one expression.
            expected(
                "E0082",
                "program.bs:14:26 overflows here",
                &[
                    "program.bs:14:5 evaluated at compile time here",
                    "program.bs:14:37 expanded from this use of `+`",
                    CORE_PLUS
                ],
                &[]
            ),
            // A use of `+` in an operand of `*`, next to another one: two levels.
            expected(
                "E0082",
                "program.bs:18:25 overflows here",
                &[
                    "program.bs:18:5 evaluated at compile time here",
                    "program.bs:18:36 expanded from this use of `+`",
                    "program.bs:18:22 expanded from this use of `*`",
                    CORE_TIMES,
                    CORE_PLUS
                ],
                &[]
            ),
        ]
    );
}

#[test]
fn a_nested_expansion_of_an_operator_used_twice_is_traced_through_its_own_use() {
    // Regression test for #534: the output of `<+>` uses `+` and `*` of `core`; both uses of
    // `<+>` expand to nodes with the same spans in the literal, so the outer level of each
    // error must be its own use of `<+>`.
    let text = "precedence Joining;

infix operator <+> (Joining, left) = plus;

function plus(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ ($(lhs) + 1) * (2147483647 + $(rhs)) }`
}

function first() ~> I32 {
    comptime 0 <+> 0
}

function second() ~> I32 {
    comptime 0 <+> 1
}

function main() ~> I32 {
    0
}
";
    let declared = "program.bs:3:16 operator declared here";
    assert_eq!(
        file_labeled(text),
        [
            // Only `second` overflows, in `2147483647 + 1`; `first` computes `1 * 2147483647`.
            // The label moves from `core`'s literal to the use of `+` in the literal of `plus`.
            expected(
                "E0082",
                "program.bs:6:24 overflows here",
                &[
                    "program.bs:14:5 evaluated at compile time here",
                    "program.bs:6:35 expanded from this use of `+`",
                    "program.bs:6:21 expanded from this use of `*`",
                    "program.bs:14:16 expanded from this use of `<+>`",
                    declared,
                    CORE_TIMES,
                    CORE_PLUS
                ],
                &[]
            ),
        ]
    );
}

#[test]
fn an_error_in_expanded_code_of_a_created_type_names_the_function_of_its_use() {
    // Regression test for #534 with the note of #533: `other` uses `+` too, and the trace by span
    // could name it, "in `other` of `class@2:5`", instead of `get`.
    let text = "function Make() ~> Type {
    class {
        function other() ~> I32 {
            1 + 1
        }

        function get() ~> I32 {
            comptime 2147483647 + 1
        }
    }
}

function user() ~> I32 {
    Make()::get()
}

function main() ~> I32 {
    0
}
";
    assert_eq!(
        file_labeled(text),
        [expected(
            "E0082",
            "program.bs:8:22 overflows here",
            &[
                "program.bs:8:13 evaluated at compile time here",
                "program.bs:8:33 expanded from this use of `+`",
                CORE_PLUS
            ],
            &["in `get` of `class@2:5`"]
        )]
    );
}

#[test]
fn an_error_in_expanded_code_of_a_block_is_traced_to_its_use() {
    // Regression test for #534: a block's run that fails in the expansion of its second use of
    // `+`.
    let text = "comptime {
    1 + 1;
    2147483647 + 2;
}

function main() ~> I32 {
    3 + 3
}
";
    assert_eq!(
        file_labeled(text),
        [expected(
            "E0082",
            "program.bs:3:5 overflows here",
            &[
                "program.bs:1:1 evaluated at compile time here",
                "program.bs:3:16 expanded from this use of `+`",
                CORE_PLUS
            ],
            &[]
        )]
    );
}

#[test]
fn a_failed_transformer_run_in_expanded_code_is_labeled_at_the_use_in_the_transformer() {
    // Regression test for #537: the overflow of `core`'s `+` in the transformer stayed in
    // `core`'s literal, without "expanded from this use of `+`"; the transformer and a function
    // it does not call use `+` too.
    let text = "precedence Joining;

infix operator <+> (Joining, left) = plus;

function helper() ~> I32 {
    1 + 1
}

function plus(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    comptime 3 + 3;
    comptime 2147483647 + 1;
    lhs
}

function get() ~> I32 {
    0 <+> 1
}

function main() ~> I32 {
    4 + 4
}
";
    assert_eq!(
        file_labeled(text),
        [expected(
            "E0082",
            "program.bs:16:7 while expanding this use of `<+>`",
            &[
                "program.bs:11:14 overflows here",
                "program.bs:11:25 expanded from this use of `+`",
                CORE_PLUS,
                "program.bs:3:16 operator declared here"
            ],
            &[]
        )]
    );
}

#[test]
fn a_failed_hook_or_attribute_run_in_expanded_code_is_labeled_at_the_use() {
    // Regression test for #537 in the runs of hooks and attributes, which wrap the failure like
    // a transformer run: "overflows here" stayed in `core`'s literal.
    let text = "function on_done(T: Type) ~> Unit {
    1 + 1;
    2147483647 + 3;
}

comptime {
    on_class_complete(on_done);
}

function mark(T: Type) ~> Unit {
    2 + 2;
    2147483647 + 4;
}

[[mark]]
class Point {
    x: I32;
}

function main() ~> I32 {
    1 + 2
}
";
    let complete = "program.bs:16:7 this class is complete here;";
    assert_eq!(
        file_labeled(text),
        [
            expected(
                "E0082",
                &format!("{complete} the attribute `mark` runs for it"),
                &[
                    "program.bs:15:1 written here",
                    "program.bs:12:5 overflows here",
                    "program.bs:12:16 expanded from this use of `+`",
                    CORE_PLUS
                ],
                &[]
            ),
            expected(
                "E0082",
                &format!("{complete} the hook `on_done` runs for it"),
                &[
                    "program.bs:7:23 registered here",
                    "program.bs:3:5 overflows here",
                    "program.bs:3:16 expanded from this use of `+`",
                    CORE_PLUS
                ],
                &[]
            ),
        ]
    );
}

#[test]
fn expansion_labels_are_the_same_in_every_analysis() {
    // Regression test for #534: which use a diagnostic was traced to depended on the order of the
    // expansions, which varied between runs. Each load is a fresh analysis.
    let text = "function a() ~> I32 {
    1 + 1
}

function b() ~> I32 {
    2 * 2 + 3 * 3
}

function over() ~> I32 {
    comptime 2147483647 + 1
}

function c() ~> I32 {
    -(4 + 4) * 5
}

function main() ~> I32 {
    0
}
";
    let dir = TempDir::new().unwrap();
    let rendered = || {
        let compilation = load(&dir, text);
        let mut output = Vec::new();
        Renderer::new(compilation.sources(), ColorMode::Disabled)
            .render_all(compilation.diagnostics().unwrap(), &mut output)
            .unwrap();
        (
            String::from_utf8(output).unwrap(),
            all_labeled(&compilation),
        )
    };
    let (first, labels) = rendered();
    assert_eq!(
        labels,
        [expected(
            "E0082",
            "program.bs:10:14 overflows here",
            &[
                "program.bs:10:5 evaluated at compile time here",
                "program.bs:10:25 expanded from this use of `+`",
                CORE_PLUS
            ],
            &[]
        )]
    );
    for _ in 0..16 {
        assert_eq!(rendered().0, first);
    }
}
