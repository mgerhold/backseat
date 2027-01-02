//! Precedence groups in semantic analysis (decision 0032, §6; decision 0033, §10, §11): a group
//! is a declaration of its module's namespace, imported by name like one (`import
//! digits::Joining;`, with `E0066` and `E0067`), named only by operator and precedence
//! declarations (`E0007` in a type position, `E0008` as a value), and named with an uppercase
//! first letter (`E0055`). `core`'s exported groups are prelude names, and a path names a group
//! (`core::Additive`, decision 0033, §9). Operator imports are left to the operator-set builder of
//! `backseat-library`, whose diagnostics are not part of these tests.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{ModulePath, SourceMap};
use backseat_sema::{Database, Project, ProjectModule};

/// The diagnostics of the project of `modules` (module path written `a::b`, text), each as
/// `code file:line:column message` with its secondary labels and helps.
fn project(modules: &[(&str, &str)]) -> Vec<String> {
    let mut sources = SourceMap::new();
    let mut modules: Vec<(ModulePath, &str)> = modules
        .iter()
        .map(|&(path, text)| (ModulePath::new(path.split("::")), text))
        .collect();
    modules.sort();
    let mut parses = Vec::new();
    for (path, text) in &modules {
        let file = sources
            .add(format!("src/{}.bs", path.segments().join("/")), *text)
            .unwrap();
        parses.push((path.clone(), backseat_syntax::parse(file, text).unwrap()));
    }
    let ast = backseat_ast::lower_project(parses.iter().map(|(path, parse)| (path.clone(), parse)))
        .unwrap();
    let mut input = Project::new(ast);
    for ((path, text), (_, parse)) in modules.iter().zip(&parses) {
        input = input.with_module(ProjectModule::new(
            path.clone(),
            parse.file(),
            *text,
            parse.diagnostics().clone(),
        ));
    }
    render(&sources, &Database::from_project(input))
}

/// The diagnostics of the single file `text`, rendered like those of [`project`].
fn single(text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    let ast = backseat_ast::lower(&parse).unwrap();
    render(
        &sources,
        &Database::new(text, ast, parse.diagnostics().clone()),
    )
}

/// The diagnostics of `db`, rendered.
fn render(sources: &SourceMap, db: &Database) -> Vec<String> {
    let place = |span: backseat_base::Span| {
        let position = sources.line_col(span.file(), span.range().start()).unwrap();
        format!(
            "{}:{}:{}",
            sources.get(span.file()).unwrap().name(),
            position.line() + 1,
            position.column() + 1
        )
    };
    db.diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            let mut line = format!(
                "{} {} {}",
                diagnostic.code().unwrap().as_str(),
                place(diagnostic.primary_label().unwrap().span()),
                diagnostic.message()
            );
            for secondary in diagnostic.secondary_labels() {
                write!(
                    line,
                    " [{} {}]",
                    place(secondary.span()),
                    secondary.message()
                )
                .unwrap();
            }
            for help in diagnostic.help() {
                write!(line, " (help: {help})").unwrap();
            }
            line
        })
        .collect()
}

/// A program whose `main` returns 0, after `rest`.
fn with_main(rest: &str) -> String {
    format!("{rest}\nfunction main() ~> I32 {{\n    0\n}}\n")
}

#[test]
fn a_lowercase_group_name_is_e0055() {
    assert_eq!(
        single(&with_main(
            "precedence additive;\nprecedence Additive_ above additive;"
        )),
        [
            "E0055 test.bs:1:12 precedence group `additive` must start with an uppercase letter \
             (help: rename it to `Additive`)"
        ]
    );
}

#[test]
fn a_group_is_neither_a_type_nor_a_value() {
    assert_eq!(
        single(&with_main(
            "precedence Joining;\nfunction f(x: Joining) ~> I32 {\n    0\n}\nfunction g() ~> I32 \
             {\n    Joining\n}"
        )),
        [
            "E0007 test.bs:2:15 expected a type, found precedence group `Joining`",
            "E0008 test.bs:6:5 precedence group `Joining` is not a value",
        ]
    );
}

#[test]
fn a_group_is_imported_by_name() {
    let digits = "export precedence Joining;\nprecedence Hidden;\n";
    assert_eq!(
        project(&[
            ("digits", digits),
            (
                "main",
                &with_main("import digits::Joining;\n\nprecedence Mine above Joining;"),
            ),
        ]),
        Vec::<String>::new()
    );
    assert_eq!(
        project(&[
            ("digits", digits),
            (
                "main",
                &with_main(
                    "import digits::Hidden;\nimport digits::Nope;\nimport digits::operator <>;"
                ),
            ),
        ]),
        [
            "E0067 src/main.bs:1:16 precedence group `Hidden` of module `digits` is not exported \
             [src/digits.bs:2:12 declared here without `export`] (help: add `export` to its \
             declaration)",
            "E0066 src/main.bs:2:16 no declaration `Nope` in module `digits`",
        ]
    );
}

#[test]
fn a_group_is_named_by_a_path_like_a_class() {
    // A group is a declaration of its module (decision 0032, §6), so a path names it in every
    // position (#526): as a value it is `E0008` like the plain name, also at compile time and in
    // its own module; in a type position, and as the left side of a longer path, `E0007`;
    // without `export`, `E0067`, except in its own module.
    let digits = "export precedence Joining;\nprecedence Hidden;\nfunction own() ~> I32 {\n    \
                  digits::Hidden;\n    0\n}\n";
    assert_eq!(
        project(&[
            ("digits", digits),
            (
                "main",
                "function f(x: digits::Joining) ~> I32 {\n    0\n}\nfunction main() ~> I32 {\n    \
                 digits::Joining;\n    comptime digits::Joining;\n    digits::Hidden;\n    \
                 digits::Joining::x();\n    0\n}\n",
            ),
        ]),
        [
            "E0008 src/digits.bs:4:5 precedence group `digits::Hidden` is not a value",
            "E0007 src/main.bs:1:15 expected a type, found precedence group `digits::Joining`",
            "E0008 src/main.bs:5:5 precedence group `digits::Joining` is not a value",
            "E0008 src/main.bs:6:14 precedence group `digits::Joining` is not a value",
            "E0067 src/main.bs:7:13 precedence group `Hidden` of module `digits` is not exported \
             [src/digits.bs:2:12 declared here without `export`] (help: add `export` to its \
             declaration)",
            "E0007 src/main.bs:8:5 expected a type, found precedence group `digits::Joining`",
        ]
    );
}

#[test]
fn a_group_is_no_attribute_handler() {
    // Decision 0036, §9: a class attribute names a function; a precedence group is none (E0074).
    let diagnostics = single(&with_main("precedence Joining;\n[[Joining]]\nclass P { }"));
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0]
            .starts_with("E0074 test.bs:2:3 the attribute `Joining` must name a function"),
        "{diagnostics:?}"
    );
}

#[test]
fn the_groups_of_core_are_prelude_names() {
    // Decision 0033, §4, §9: the prelude holds `core`'s exported groups as well, with the lowest
    // priority, so they are neither types nor values here either.
    assert_eq!(
        single(&with_main(
            "function f(x: Additive) ~> I32 {\n    0\n}\nfunction g() ~> I32 {\n    Pipeline\n}"
        )),
        [
            "E0007 test.bs:1:15 expected a type, found precedence group `Additive`",
            "E0008 test.bs:5:5 precedence group `Pipeline` is not a value",
        ]
    );
    // A group of the file shadows the prelude's silently, and a group of the file can be
    // declared above a group of the prelude.
    assert_eq!(
        single(&with_main(
            "precedence Additive;\nprecedence Joining above Multiplicative;"
        )),
        Vec::<String>::new()
    );
    // Under `prelude = false;`, the groups are gone with the other prelude names, and an import
    // brings one back (§8).
    assert_eq!(
        single(
            "prelude = false;\n\nimport core::I32;\n\nfunction main() ~> I32 {\n    Additive\n}\n"
        ),
        ["E0005 test.bs:6:5 cannot find `Additive` in this file"]
    );
    assert_eq!(
        single(
            "prelude = false;\n\nimport core::Additive;\nimport core::I32;\n\nfunction main() ~> \
             I32 {\n    Additive\n}\n"
        ),
        ["E0008 test.bs:7:5 precedence group `Additive` is not a value"]
    );
}

#[test]
fn a_path_names_a_group() {
    // Decision 0033, §9: `core::Additive` is always available, with or without the prelude; a
    // path to a group of another module is checked for `export` like a path to a declaration
    // (decision 0025, §7).
    assert_eq!(
        single(
            "prelude = false;\n\nimport core::I32;\n\nfunction f(x: core::Negation) ~> I32 {\n    \
             0\n}\n\nfunction main() ~> I32 {\n    core::Additive\n}\n"
        ),
        [
            "E0007 test.bs:5:15 expected a type, found precedence group `core::Negation`",
            "E0008 test.bs:10:5 precedence group `core::Additive` is not a value",
        ]
    );
    assert_eq!(
        single(&with_main("function f() ~> I32 {\n    core::Additiv\n}")),
        ["E0066 test.bs:2:11 no declaration `Additiv` in module `core`"]
    );
    let digits = "export precedence Joining;\nprecedence Hidden;\n";
    assert_eq!(
        project(&[
            ("digits", digits),
            (
                "main",
                &with_main(
                    "function f() ~> I32 {\n    digits::Joining\n}\nfunction g() ~> I32 {\n    \
                     digits::Hidden\n}"
                ),
            ),
        ]),
        [
            "E0008 src/main.bs:2:5 precedence group `digits::Joining` is not a value",
            "E0067 src/main.bs:5:13 precedence group `Hidden` of module `digits` is not exported \
             [src/digits.bs:2:12 declared here without `export`] (help: add `export` to its \
             declaration)",
        ]
    );
}
