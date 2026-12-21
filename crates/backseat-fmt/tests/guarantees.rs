//! The guarantees of decision 0008, §9 (idempotence, preserved tokens and comments, verbatim
//! regions, output form) over every `.bs` file in the repository, every prefix of the
//! reference program of Milestone 1, of the second reference program of Milestone 2 and of the
//! two reference programs of Milestone 3a, and generated inputs. The before/after cases of
//! `rules.rs` check them for their inputs as well.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

use std::path::{Path, PathBuf};

use guarantees::{assert_guarantees, format};

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The second reference program of Milestone 2 (#118), `examples/comptime-let.bs`, with a
/// compile-time-only binding.
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The first reference program of Milestone 3a (#189), as decision 0016 spells it, with the
/// literal on one line: kept inline on purpose, as the input that the formatter turns into the
/// example file.
const INJECT_ANSWER_PROGRAM: &str = "function main() ~> I32 {
    answer()
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}
";

/// The second reference program of Milestone 3a (#189), as decision 0016 spells it, with the
/// literal on one line: kept inline on purpose, as the input that the formatter turns into the
/// example file.
const INJECT_HELPER_PROGRAM: &str = "function emit() ~> Unit {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
";

/// The first reference program of Milestone 3a, `examples/inject-answer.bs`: the formatted
/// [`INJECT_ANSWER_PROGRAM`].
const INJECT_ANSWER_FORMATTED: &str = include_str!("../../../examples/inject-answer.bs");

/// The second reference program of Milestone 3a, `examples/inject-helper.bs`: the formatted
/// [`INJECT_HELPER_PROGRAM`].
const INJECT_HELPER_FORMATTED: &str = include_str!("../../../examples/inject-helper.bs");

/// Collects the `.bs` files below `dir` into `files`, skipping hidden directories (`.git`,
/// editor and tool state) and `target`.
fn collect_sources(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" {
                collect_sources(&path, files);
            }
        } else if path.extension().is_some_and(|extension| extension == "bs") {
            files.push(path);
        }
    }
}

#[test]
fn every_source_file_in_the_repository_satisfies_the_guarantees() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    collect_sources(&root, &mut files);
    assert!(files.len() > 10, "too few `.bs` files found: {files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        println!("{}", file.display());
        assert_guarantees(&text);
    }
}

#[test]
fn reference_program_is_unchanged() {
    assert_eq!(assert_guarantees(REFERENCE_PROGRAM), REFERENCE_PROGRAM);
}

#[test]
fn every_prefix_of_the_reference_program_satisfies_the_guarantees() {
    for end in 0..=REFERENCE_PROGRAM.len() {
        assert_guarantees(REFERENCE_PROGRAM.get(..end).unwrap());
    }
}

#[test]
fn comptime_let_program_is_unchanged() {
    assert!(format(COMPTIME_LET_PROGRAM).diagnostics().is_empty());
    assert_eq!(
        assert_guarantees(COMPTIME_LET_PROGRAM),
        COMPTIME_LET_PROGRAM
    );
}

#[test]
fn every_prefix_of_the_comptime_let_program_satisfies_the_guarantees() {
    for end in 0..=COMPTIME_LET_PROGRAM.len() {
        assert_guarantees(COMPTIME_LET_PROGRAM.get(..end).unwrap());
    }
}

#[test]
fn milestone_3a_reference_programs_are_formatted_idempotently() {
    for (program, formatted) in [
        (INJECT_ANSWER_PROGRAM, INJECT_ANSWER_FORMATTED),
        (INJECT_HELPER_PROGRAM, INJECT_HELPER_FORMATTED),
    ] {
        assert!(format(program).diagnostics().is_empty());
        assert_eq!(assert_guarantees(program), formatted);
        assert_eq!(assert_guarantees(formatted), formatted);
    }
}

#[test]
fn every_prefix_of_the_milestone_3a_reference_programs_satisfies_the_guarantees() {
    for program in [
        INJECT_ANSWER_PROGRAM,
        INJECT_HELPER_PROGRAM,
        INJECT_ANSWER_FORMATTED,
        INJECT_HELPER_FORMATTED,
    ] {
        for end in 0..=program.len() {
            assert_guarantees(program.get(..end).unwrap());
        }
    }
}

/// The pieces that generated inputs are made of: tokens of the subset, erroneous tokens,
/// comments and whitespace.
const PIECES: &[&str] = &[
    "function",
    "main",
    "f",
    "g",
    "I32",
    "42",
    "0x1F",
    "(",
    ")",
    "(",
    ")",
    "{",
    "}",
    "~>",
    ",",
    ",",
    "+",
    ";",
    ";",
    "=",
    " comptime ",
    " let ",
    " unit ",
    "`{",
    "}`",
    "`",
    " ",
    " ",
    " ",
    "\n",
    "\n",
    "\n\n",
    "\t",
    "\r\n",
    "  ",
    "// c\n",
    "/* c */",
    "/* a\n   b */",
    "/* \u{202E} */",
    "\u{e4}",
];

/// Whitespace and comments without errors.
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
    "\n  /* a\n      b */ ",
];

/// The non-trivia tokens of valid functions, between which the generator inserts trivia.
const TEMPLATES: &[&[&str]] = &[
    &[
        "function", " ", "f", "(", ")", "~>", "I32", "{", "g", "(", "f", "(", ")", ",", "42", ")",
        "}",
    ],
    &["function", " ", "main", "(", ")", "~>", "I32", "{", "}"],
    &[
        "function", " ", "g", "(", ")", "~>", "I32", "{", "f", "(", "1", ",", "g", "(", ")", "(",
        "2", ",", ")", ",", ")", "}",
    ],
    &[
        "function",
        " ",
        "h",
        "(",
        ")",
        "~>",
        "I32",
        "{",
        "combine_all_values",
        "(",
        "first_contribution_value",
        ",",
        "second_contribution_value",
        ",",
        "inner",
        "(",
        "third_contribution_value",
        ")",
        ")",
        "}",
    ],
    &[
        "function", " ", "c", "(", ")", "~>", "I32", "{", "comptime", " ", "let", " ", "x", "=",
        "f", "(", "1", ")", ";", "comptime", " ", "let", " ", "y", "=", "x", ";", "g", "(",
        "comptime", " ", "y", ",", "2", ")", "}",
    ],
    &[
        "comptime", "{", "f", "(", ")", ";", "g", "(", "unit", ")", "}",
    ],
    &[
        "comptime", "{", "inject", "(", "`{", "function", " ", "a", "(", ")", "~>", "I32", "{",
        "f", "(", "1", ",", "`{", "x", "}`", ")", "}", "comptime", "{", "}", "}`", ")", ";", "}",
    ],
    &[
        "function", " ", "p", "(", ")", "~>", "I32", "{", "comptime", " ", "read_env", "(", "`{",
        "PORT", "}`", ")", "}",
    ],
    &[
        "function",
        " ",
        "s",
        "(",
        ")",
        "~>",
        "I32",
        "{",
        "comptime",
        " ",
        "let",
        " ",
        "x",
        "=",
        "combine_all_values",
        "(",
        "first_contribution_value",
        ",",
        "second_contribution_value",
        ")",
        ";",
        "}",
    ],
];

/// A deterministic pseudo-random number generator (a 64-bit linear congruential generator).
struct Random(u64);

impl Random {
    /// The next number below `bound`.
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % bound
    }
}

#[test]
fn generated_inputs_satisfy_the_guarantees() {
    let mut random = Random(83);
    let mut valid_with_comments = 0;
    let mut valid_comptime_with_comments = 0;
    let mut valid_literals_with_comments = 0;
    for _ in 0..3000 {
        let mut input = String::new();
        // Mostly valid functions with random whitespace and comments, and random pieces.
        for _ in 0..random.below(4) {
            for token in TEMPLATES[random.below(TEMPLATES.len())] {
                input.push_str(token);
                if random.below(40) == 0 {
                    input.push_str(PIECES[random.below(PIECES.len())]);
                } else if random.below(3) == 0 {
                    input.push_str(TRIVIA[random.below(TRIVIA.len())]);
                } else if random.below(2) == 0 {
                    input.push(' ');
                }
            }
            input.push_str(["\n", "\n\n", " ", ""][random.below(4)]);
        }
        if random.below(2) == 0 {
            for _ in 0..random.below(12) {
                input.push_str(PIECES[random.below(PIECES.len())]);
            }
        }
        let output = assert_guarantees(&input);
        if format(&input).diagnostics().is_empty() && output.contains("/*") && output != input {
            valid_with_comments += 1;
            if output.contains("comptime let") {
                valid_comptime_with_comments += 1;
            }
            if output.contains("`{\n") {
                valid_literals_with_comments += 1;
            }
        }
    }
    // The generated inputs include many valid ones with comments that are reformatted, also
    // with compile-time syntax.
    assert!(valid_with_comments > 300, "{valid_with_comments}");
    assert!(
        valid_comptime_with_comments > 100,
        "{valid_comptime_with_comments}"
    );
    assert!(
        valid_literals_with_comments > 100,
        "{valid_literals_with_comments}"
    );
}
