//! Before/after tests for the formatting of imports, `export`, qualified names and project
//! files: decision 0025, §18 (`docs/decisions/0025-modules-imports-and-the-scheduler.md`), an
//! amendment of decision 0008, with the owner's answers R9.21 and R9.22 on #371.
//!
//! Every case is also checked against the guarantees of decision 0008, §9, for its input, its
//! expected output and every prefix of its input; so are the companion programs of decision
//! 0025 (Examples), a module with imports and exported declarations, and generated inputs.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/cases.rs"]
mod cases;

#[path = "support/generate.rs"]
mod generate;

use backseat_base::SourceMap;
use backseat_fmt::Formatted;
use cases::{assert_formats, cases};
use generate::{Random, declarations};
use guarantees::{assert_guarantees, format};

cases! {
    // Imports (decision 0025, §18).

    /// The example "Formatting imports" of decision 0025, exactly.
    decision_example:
        "// geometry helpers\n\nimport shapes::Point; // the class\n// counts the points\nimport census::count;\nfunction main() ~> I32 {\n    0\n}\n"
        => "// geometry helpers\n\n// counts the points\nimport census::count;\nimport shapes::Point; // the class\n\nfunction main() ~> I32 {\n    0\n}\n";
    /// Without the blank line after it, the first comment of the example leads its import and
    /// moves with it.
    decision_example_without_the_header:
        "// geometry helpers\nimport shapes::Point; // the class\n// counts the points\nimport census::count;\nfunction main() ~> I32 {\n    0\n}\n"
        => "// counts the points\nimport census::count;\n// geometry helpers\nimport shapes::Point; // the class\n\nfunction main() ~> I32 {\n    0\n}\n";
    /// No spaces around `::` and before `;`, one space after `import`.
    import_layout:
        "import   shapes :: Point ;"
        => "import shapes::Point;\n";
    /// One import per line.
    one_import_per_line:
        "import shapes::Point; import census::count;import derive::add;\n"
        => "import census::count;\nimport derive::add;\nimport shapes::Point;\n";
    /// Blank lines between imports are removed.
    no_blank_lines_between_imports:
        "import a::x;\n\n\nimport b::y;\n\nimport c::z;\n"
        => "import a::x;\nimport b::y;\nimport c::z;\n";
    /// Exactly one blank line after the last import: one is inserted before a declaration.
    blank_line_after_the_imports_is_inserted:
        "import a::x;\nfunction f() ~> I32 { 0 }"
        => "import a::x;\n\nfunction f() ~> I32 {\n    0\n}\n";
    /// Several blank lines after the last import become one.
    blank_lines_after_the_imports_become_one:
        "import a::x;\n\n\n\nclass P { }\n"
        => "import a::x;\n\nclass P { }\n";
    /// The blank line comes before a comment that follows the last import, also directly.
    blank_line_before_a_comment_after_the_imports:
        "import a::x;\n// the program\nfunction f() ~> I32 { 0 }\n"
        => "import a::x;\n\n// the program\nfunction f() ~> I32 {\n    0\n}\n";
    /// Comments after the imports at the end of the file.
    comment_after_the_imports_at_the_end:
        "import a::x;\n// end\n\n\n// really\n"
        => "import a::x;\n\n// end\n\n// really\n";
    /// The sort key is the whole path (owner R9.21).
    sort_key_is_the_whole_path:
        "import shapes::geometry::area;\nimport shapes::Point;\nimport census::count;\n"
        => "import census::count;\nimport shapes::Point;\nimport shapes::geometry::area;\n";
    /// The module-path order: segment by segment, a prefix first (decision 0025, §13).
    module_path_order:
        "import b::x;\nimport a_c::x;\nimport a::c::x;\nimport a::b;\nimport a::b::c;\n"
        => "import a::b;\nimport a::b::c;\nimport a::c::x;\nimport a_c::x;\nimport b::x;\n";
    /// Segments compare by Unicode scalar values: `Z` < `a` < `z` < `é`.
    unicode_scalar_values:
        "import é::x;\nimport z::x;\nimport a::x;\nimport Z::x;\n"
        => "import Z::x;\nimport a::x;\nimport z::x;\nimport é::x;\n";
    /// Equal paths keep their order (a duplicate is `E0004`, which the formatter does not
    /// report).
    equal_paths_keep_their_order:
        "import b::x; // first\nimport a::x;\nimport b::x; // second\n"
        => "import a::x;\nimport b::x; // first\nimport b::x; // second\n";
    /// A sorted section is unchanged.
    sorted_section_is_unchanged:
        "// header\n\n// leads census\nimport census::count; /* trailing */\nimport shapes::Point;\n\nfunction main() ~> I32 {\n    0\n}\n"
        => "// header\n\n// leads census\nimport census::count; /* trailing */\nimport shapes::Point;\n\nfunction main() ~> I32 {\n    0\n}\n";

    // Comments while sorting (owner R9.21).

    /// Own-line comments directly above an import, up to a blank line, move with it.
    leading_comments_move_with_their_import:
        "import b::x;\n// one\n// two\nimport a::y;\n"
        => "// one\n// two\nimport a::y;\nimport b::x;\n";
    /// Leading comments at the start of the file without a blank line move as well.
    leading_comments_at_the_start_move:
        "// b\n/* also b */\nimport b::x;\nimport a::y;\n"
        => "import a::y;\n// b\n/* also b */\nimport b::x;\n";
    /// A comment before an import on its line moves with it.
    comment_before_an_import_on_its_line:
        "/* b */ import b::x;\nimport a::y;\n"
        => "import a::y;\n/* b */ import b::x;\n";
    /// A trailing comment stays on its import's line.
    trailing_comments_stay_on_the_line:
        "import b::x; // b\nimport a::y; /* a */ // a\n"
        => "import a::y; /* a */ // a\nimport b::x; // b\n";
    /// A comment inside an import is in a continuation position and moves with it.
    comment_inside_an_import:
        "import shapes:: /* c */ Point;\nimport census::count;\n"
        => "import census::count;\nimport shapes:: /* c */ Point;\n";
    /// A line comment inside an import continues the import one level deeper.
    line_comment_inside_an_import:
        "import shapes:: // c\nPoint;\nimport census::count;\n"
        => "import census::count;\nimport shapes:: // c\n    Point;\n";
    /// A file header stays at the top, followed by exactly one blank line.
    file_header_stays_at_the_top:
        "// header\n\n\n\nimport b::x;\nimport a::y;\n"
        => "// header\n\nimport a::y;\nimport b::x;\n";
    /// A header of several paragraphs keeps them; the comment directly above the first import
    /// leads it.
    file_header_with_paragraphs:
        "// a\n\n// b\n\n// c\nimport b::x;\nimport a::y;\n"
        => "// a\n\n// b\n\nimport a::y;\n// c\nimport b::x;\n";
    /// A comment between two imports with blank lines on both sides moves with the import after
    /// it, and the blank lines are removed.
    comment_between_blank_lines_moves_with_the_next_import:
        "import b::y;\n\n// about a\n\nimport a::x;\n"
        => "// about a\nimport a::x;\nimport b::y;\n";
    /// A comment between two imports followed by a blank line moves with the import after it.
    comment_after_an_import_moves_with_the_next_import:
        "import b::y;\n// about a\n\nimport a::x;\n"
        => "// about a\nimport a::x;\nimport b::y;\n";
    /// A multi-line block comment moves with its import as a whole.
    multi_line_comment_moves_with_its_import:
        "import b::y;\n/* about\n   a */\nimport a::x;\n"
        => "/* about\n   a */\nimport a::x;\nimport b::y;\n";

    // Syntax errors (owner R9.22).

    /// An erroneous import is kept byte for byte, the others are formatted in place, and
    /// nothing is sorted.
    erroneous_import_prevents_sorting:
        "import c :: z;\nimport  a::*;\nimport b :: y;\n"
        => "import c::z;\nimport  a::*;\nimport b::y;\n";
    /// An import after a declaration is erroneous (`E0021`), so the imports before it are not
    /// sorted either.
    import_after_a_declaration_prevents_sorting:
        "import b::x;\nimport a::y;\nfunction f() ~> I32 { 0 }\nimport  c::z;\n"
        => "import b::x;\nimport a::y;\n\nfunction f() ~> I32 {\n    0\n}\nimport  c::z;\n";
    /// A re-export is erroneous as well.
    re_export_prevents_sorting:
        "import b::x;\nexport  import a::y;\n"
        => "import b::x;\nexport  import a::y;\n";
    /// The leading comments of an erroneous import are part of its verbatim region; the import
    /// before it is formatted in place.
    erroneous_import_with_leading_comment:
        "import b :: x;\n// glob\nimport a::*;\n\n\nfunction f() ~> I32 { 0 }\n"
        => "import b::x;\n// glob\nimport a::*;\n\n\nfunction f() ~> I32 {\n    0\n}\n";

    /// Stray text directly after the last import (here `/`) continues that import's line, so
    /// the imports keep their order; otherwise `/` would follow `// b` (regression test).
    stray_text_after_the_last_import_prevents_sorting:
        "import b::x; // b\nimport a :: y; /"
        => "import b::x; // b\nimport a::y; /";

    // `export` (decision 0025, §18).

    /// `export` on the declaration's line, separated by one space, for each declaration form.
    export_layout:
        "export   function count()~>I32{0}\nexport\nclass Point{x:I32;}\nexport unsafe  extern function putchar(c:I32)~>I32;"
        => "export function count() ~> I32 {\n    0\n}\n\nexport class Point {\n    x: I32;\n}\n\nexport unsafe extern function putchar(c: I32) ~> I32;\n";
    /// Comments between `export` and the next keyword are continuation positions.
    export_with_comments:
        "export /* c */ function f() ~> I32 { 0 }\nexport // d\nclass P { }\n"
        => "export /* c */ function f() ~> I32 {\n    0\n}\n\nexport // d\n    class P { }\n";
    /// The leading comments of an exported declaration stay above `export`.
    export_with_leading_comment:
        "import a::x;\n// counts\nexport function count() ~> I32 { 0 }\n"
        => "import a::x;\n\n// counts\nexport function count() ~> I32 {\n    0\n}\n";

    // Qualified names (decision 0020, §12).

    /// Paths of several segments, without spaces around `::`.
    qualified_names:
        "class B { p : shapes :: Point ; }\nfunction f() ~> I32 { g(shapes :: Point :: seen ( ), geometry::shapes ::area()) }\n"
        => "class B {\n    p: shapes::Point;\n}\n\nfunction f() ~> I32 {\n    g(shapes::Point::seen(), geometry::shapes::area())\n}\n";
}

#[test]
fn every_case_satisfies_the_guarantees() {
    for (name, input, expected) in CASES {
        assert_eq!(&assert_guarantees(input), expected, "case {name}");
        assert_eq!(
            &assert_guarantees(expected),
            expected,
            "case {name} (expected output)"
        );
    }
}

#[test]
fn every_prefix_of_every_case_satisfies_the_guarantees() {
    for (_, input, _) in CASES {
        for (end, _) in input.char_indices().skip(1) {
            assert_guarantees(input.get(..end).unwrap());
        }
    }
}

/// The texts of the verbatim regions of formatting `input`.
fn regions(input: &str) -> Vec<&str> {
    format(input)
        .verbatim_regions()
        .iter()
        .map(|region| {
            input
                .get(usize::from(region.start())..usize::from(region.end()))
                .unwrap()
        })
        .collect()
}

#[test]
fn erroneous_imports_are_verbatim_regions() {
    assert_eq!(
        regions("import c :: z;\nimport  a::*;\nimport b :: y;\n"),
        ["\nimport  a::*;\n"]
    );
    assert_eq!(
        regions("import b :: x;\n// glob\nimport a::*;\n\n\nfunction f() ~> I32 { 0 }\n"),
        ["\n// glob\nimport a::*;\n\n\n"]
    );
}

#[test]
fn valid_imports_have_no_verbatim_regions() {
    let formatted = format("import b::x;\nimport a::y;\nexport function f() ~> I32 { 0 }\n");
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
}

/// The companion programs of decision 0025 (Examples), each module of them, as the lossless
/// tests of `backseat-syntax` have them, with the program "Formatting imports" last.
const COMPANION_MODULES: &[&str] = &[
    "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::seen()\n}\n",
    "import census::count;

export class Point {
    x: I32;

    comptime {
        inject(`{
            function seen() ~> I32 {
                $(field_count(Self))
            }
        }`);
    }

    y: I32;
}

export function total() ~> I32 {
    count()
}
",
    "import shapes::Point;\n\nexport function count() ~> I32 {\n    Point::seen()\n}\n",
    "import b::two;\n\nexport function one() ~> I32 { 1 }\n\ncomptime {\n    two();\n}\n",
    "import a::one;\n\nexport function two() ~> I32 { 2 }\n\ncomptime {\n    one();\n}\n",
    "import shape::Point;
import shapes::Pointt;
import census::helper;
import census::count;

function count() ~> I32 {
    0
}

function main() ~> I32 {
    count()
}
",
    "function helper() ~> I32 {\n    1\n}\n\nexport function count() ~> I32 {\n    helper()\n}\n",
    "import shapes::*;\nimport shapes::Point as P;\nimport geometry::shapes;\nimport shapes::Point::seen;\n",
    "function shapes() ~> I32 {\n    0\n}\n\nexport function count() ~> I32 {\n    shapes::size()\n}\n",
    "class Hidden {\n    x: I32;\n}\n\nexport class Shape {\n    h: Hidden;\n}\n",
    "export unsafe extern function putchar(c: I32) ~> I32;\n",
    "unsafe extern function putchar(c: I32) ~> Unit;\n",
    "// geometry helpers

import shapes::Point; // the class
// counts the points
import census::count;
function main() ~> I32 {
    0
}
",
];

/// A module with imports, comments and exported declarations of every form.
const MODULE: &str = "// The shapes of the demo.

// Counting.
import census::count; // the census
import derive::add_fields;
/* geometry */ import shapes::geometry::area;

export class Point {
    x: I32;
    p: shapes::Point;
}

export unsafe extern function putchar(c: I32) ~> I32;

export /* why */ function total() ~> I32 {
    add(count(), shapes::geometry::area())
}

comptime {
    add_fields(Point);
}
";

#[test]
fn companion_programs_are_formatted_idempotently() {
    // Only the one-line bodies of the cross-module cycle are reformatted, and the imports of
    // "Imports and names" are sorted; the unsupported forms are kept.
    for module in COMPANION_MODULES {
        assert_guarantees(module);
    }
    assert_formats(
        COMPANION_MODULES[5],
        "import census::count;
import census::helper;
import shape::Point;
import shapes::Pointt;

function count() ~> I32 {
    0
}

function main() ~> I32 {
    count()
}
",
    );
    let unsupported = COMPANION_MODULES[7];
    assert_eq!(format(unsupported).text(), unsupported);
    assert_eq!(assert_guarantees(MODULE), MODULE);
}

#[test]
fn every_prefix_of_the_companion_programs_and_a_module_satisfies_the_guarantees() {
    for module in COMPANION_MODULES.iter().chain([&MODULE]) {
        for (end, _) in module.char_indices().skip(1) {
            assert_guarantees(module.get(..end).unwrap());
        }
    }
}

/// Formats `text` as the project file `project.bs`.
fn format_project(text: &str) -> Formatted {
    let mut sources = SourceMap::new();
    let file = sources.add("project.bs", text).unwrap();
    backseat_fmt::format_project_file(file, text).unwrap()
}

/// Asserts idempotence and the verbatim regions of decision 0008, §9 for the project file
/// `input`, and returns its formatted text.
fn assert_project_guarantees(input: &str) -> String {
    let first = format_project(input);
    let output = first.text().to_owned();
    let second = format_project(&output);
    assert_eq!(second.text(), output, "not idempotent for {input:?}");
    let mut search_from = 0;
    for region in first.verbatim_regions() {
        let text = input
            .get(usize::from(region.start())..usize::from(region.end()))
            .unwrap();
        let found = output
            .get(search_from..)
            .unwrap()
            .find(text)
            .unwrap_or_else(|| panic!("verbatim region {text:?} missing in {output:?}"));
        search_from += found + text.len();
    }
    let messages = |formatted: &Formatted| {
        formatted
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(messages(&second), messages(&first), "for {input:?}");
    if first.diagnostics().is_empty() {
        assert_eq!(first.verbatim_regions(), []);
    }
    output
}

#[test]
fn project_files_are_formatted() {
    for (input, expected) in [
        ("project   shapes_demo ;", "project shapes_demo;\n"),
        (
            "// project.bs\nproject shapes_demo;\n",
            "// project.bs\nproject shapes_demo;\n",
        ),
        (
            "\n\n// The project.\n\n\n\nproject\nshapes_demo; /* the name */\n\n// end\n\n\n",
            "// The project.\n\nproject shapes_demo; /* the name */\n\n// end\n",
        ),
        (
            "project /* c */ shapes_demo // d\n;",
            "project /* c */ shapes_demo // d\n    ;\n",
        ),
        ("", "\n"),
        ("// nothing yet\n", "// nothing yet\n"),
    ] {
        let formatted = format_project(input);
        assert_eq!(formatted.text(), expected, "for {input:?}");
        assert_eq!(assert_project_guarantees(expected), expected);
    }
    assert!(
        format_project("project shapes_demo;\n")
            .diagnostics()
            .is_empty()
    );
}

#[test]
fn erroneous_project_files_are_kept_verbatim() {
    for input in [
        "project  shapes-demo;",
        "project ;\n",
        "project  ShapesDemo ;\n",
        "project a; project b;\n",
        "project a;\nfunction main() ~> I32 { 0 }\n",
        "import a::b;\nproject a;\n",
    ] {
        let formatted = format_project(input);
        assert!(!formatted.diagnostics().is_empty(), "{input:?}");
        assert!(!formatted.verbatim_regions().is_empty(), "{input:?}");
        assert_project_guarantees(input);
    }
    // An extra token after a valid declaration keeps only the extra text verbatim.
    assert_eq!(
        format_project("project   a;\n\n42\n").text(),
        "project a;\n\n42\n"
    );
}

#[test]
fn every_prefix_of_project_files_satisfies_the_guarantees() {
    for input in [
        "// The project.\n\nproject shapes_demo; /* the name */\n",
        "project a; € project b;",
    ] {
        for (end, _) in input.char_indices().skip(1) {
            assert_project_guarantees(input.get(..end).unwrap());
        }
    }
}

/// The non-trivia tokens of imports and exported declarations for generated inputs.
const TEMPLATES: &[&[&str]] = &[
    &["import", " ", "shapes", "::", "Point", ";"],
    &["import", " ", "census", "::", "count", ";"],
    &["import", " ", "a", "::", "b", "::", "c", ";"],
    &["import", " ", "a", "::", "b", ";"],
    &[
        "export", " ", "function", " ", "f", "(", ")", "~>", "I32", "{", "shapes", "::", "f", "(",
        ")", "}",
    ],
    &[
        "export", " ", "class", " ", "P", "{", "x", ":", "a", "::", "B", ";", "}",
    ],
];

/// Pieces of erroneous or unusual input inserted into generated inputs.
const PIECES: &[&str] = &[
    "import", "export", "::", "*", ";", "as", "{", "}", "\n", "// c\n", "/* c */", "project",
];

/// Whitespace and comments without errors inserted into generated inputs.
const TRIVIA: &[&str] = &[
    " ",
    "\n",
    "\n\n",
    "\t",
    "\r\n",
    "// c\n",
    "  // c \n\n",
    "/* c */",
    "/* a\n   b */",
    "\n/* own line */\n",
    "\n\n// paragraph\n\n",
];

#[test]
fn generated_inputs_satisfy_the_guarantees() {
    let mut random = Random(393);
    let mut sorted_with_comments = 0;
    for _ in 0..3000 {
        let input = declarations(&mut random, TEMPLATES, PIECES, TRIVIA);
        let output = assert_guarantees(&input);
        if format(&input).diagnostics().is_empty()
            && output.contains("import")
            && output.contains("/*")
            && output != input
        {
            sorted_with_comments += 1;
        }
    }
    // Many generated inputs are valid, have imports and comments, and are reformatted.
    assert!(sorted_with_comments > 300, "{sorted_with_comments}");
}
