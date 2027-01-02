//! The guarantees of decision 0008, §9 (idempotence, preserved tokens and comments, verbatim
//! regions, output form) over every `.bs` file in the repository, every prefix of the
//! reference program of Milestone 1, of the second reference program of Milestone 2 and of the
//! two reference programs of Milestone 3a, and generated inputs. The before/after cases of
//! `rules.rs` check them for their inputs as well.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/generate.rs"]
mod generate;

use std::path::{Path, PathBuf};

use backseat_base::{ModulePath, SourceMap};
use generate::{Random, declarations};
use guarantees::{assert_guarantees, assert_guarantees_with, format};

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

/// The project directory of `file`, the nearest ancestor with a `project.bs`, and the path of
/// `file`'s module, if `file` is a module of a project: a `.bs` file below the project's `src/`
/// (decision 0025, §2, §4).
fn module_of(file: &Path) -> Option<(PathBuf, ModulePath)> {
    let project = file
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("project.bs").is_file())?;
    let relative = file.strip_prefix(project.join("src")).ok()?;
    let segments: Vec<String> = relative
        .with_extension("")
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some((project.to_path_buf(), ModulePath::new(segments)))
}

#[test]
fn every_source_file_in_the_repository_satisfies_the_guarantees_with_its_operator_set() {
    // Decision 0031 §16 (C15): the formatter is idempotent on every fixture and example, also
    // with the operator set that `backseat fmt` uses for it (decision 0033, §11): the set of its
    // project for a module, the single-file set (the prelude and its own operators) otherwise.
    // With the empty environment of the test above, bodies that use operators are kept as
    // written, so this test is the one that formats them.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    collect_sources(&root, &mut files);
    let mut projects: std::collections::BTreeMap<PathBuf, Vec<(ModulePath, PathBuf)>> =
        std::collections::BTreeMap::new();
    let mut single = Vec::new();
    for file in files {
        if file.file_name().is_some_and(|name| name == "project.bs") {
            continue;
        }
        match module_of(&file) {
            Some((project, module)) => projects.entry(project).or_default().push((module, file)),
            None => single.push(file),
        }
    }
    assert!(projects.len() > 10, "too few projects found: {projects:?}");
    let mut formatted_with_operators = 0;
    for file in single {
        let text = std::fs::read_to_string(&file).unwrap();
        let id = SourceMap::new().add("test.bs", &text).unwrap();
        let environment = backseat_fmt::single_file_operator_set(id, &text).unwrap();
        println!("{}", file.display());
        assert_guarantees_with(&text, &environment);
        formatted_with_operators += 1;
    }
    for modules in projects.values() {
        let texts: Vec<String> = modules
            .iter()
            .map(|(_, file)| std::fs::read_to_string(file).unwrap())
            .collect();
        let mut sources = SourceMap::new();
        let inputs: Vec<(ModulePath, backseat_base::FileId, &str)> = modules
            .iter()
            .zip(&texts)
            .map(|((module, file), text)| {
                let id = sources.add(file.display().to_string(), text).unwrap();
                (module.clone(), id, text.as_str())
            })
            .collect();
        let environments = backseat_fmt::project_operator_sets(&inputs).unwrap();
        for (((_, file), text), environment) in modules.iter().zip(&texts).zip(&environments) {
            println!("{}", file.display());
            assert_guarantees_with(text, environment);
            formatted_with_operators += 1;
        }
    }
    assert!(formatted_with_operators > 100, "too few files formatted");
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

#[test]
fn generated_inputs_satisfy_the_guarantees() {
    let mut random = Random(83);
    let mut valid_with_comments = 0;
    let mut valid_comptime_with_comments = 0;
    let mut valid_literals_with_comments = 0;
    for _ in 0..3000 {
        // Mostly valid functions with random whitespace and comments, and random pieces.
        let mut input = declarations(&mut random, TEMPLATES, PIECES, TRIVIA);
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
