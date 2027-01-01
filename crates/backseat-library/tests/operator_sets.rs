//! The operator-set builder (decision 0032, §5–§7; decision 0033, §10,
//! §11): the operator sets of the modules of small programs, the relation,
//! and the builder's diagnostics `E0004` (defined more than once),
//! `E0065`–`E0067` (operator imports), `E0077` (an unknown precedence group)
//! and `E0078` (a cycle among precedence groups), each compared with a
//! reviewed `insta` snapshot or checked directly.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::{ModulePath, SourceMap};
use backseat_diagnostics::Diagnostic;
use backseat_library::{Mode, ModuleSource, OperatorSets, Program, build};
use backseat_syntax::{Associativity, Fixity, GroupOrder, OperatorEnvironment, parse_structure};

/// A built program: its sources, its module paths and its operator sets.
struct Built {
    /// The sources, for rendering.
    sources: SourceMap,
    /// The module paths, in the order given.
    paths: Vec<String>,
    /// The operator sets.
    sets: OperatorSets,
}

impl Built {
    /// The environment of the module `path`.
    fn environment(&self, path: &str) -> &OperatorEnvironment {
        let index = self.paths.iter().position(|known| known == path).unwrap();
        self.sets.environment(index).unwrap()
    }

    /// The rendered diagnostics.
    fn diagnostics(&self) -> String {
        let mut output = String::new();
        for diagnostic in self.sets.diagnostics() {
            render(&self.sources, &mut output, diagnostic);
        }
        output
    }
}

/// Renders `diagnostic`: code, message, the primary label with its file
/// and position, secondary labels, notes, helps and suggested edits.
fn render(sources: &SourceMap, output: &mut String, diagnostic: &Diagnostic) {
    let place = |span: backseat_base::Span| {
        let position = sources.line_col(span.file(), span.range().start()).unwrap();
        format!(
            "{}:{}:{} {:?}",
            sources.get(span.file()).unwrap().name(),
            position.line() + 1,
            position.column() + 1,
            sources.resolve(span).unwrap()
        )
    };
    let label = diagnostic.primary_label().unwrap();
    writeln!(
        output,
        "[{}] {} @ {}",
        diagnostic.code().unwrap().as_str(),
        diagnostic.message(),
        place(label.span())
    )
    .unwrap();
    if let Some(message) = label.message() {
        writeln!(output, "  label: {message}").unwrap();
    }
    for secondary in diagnostic.secondary_labels() {
        writeln!(
            output,
            "  secondary @ {}: {}",
            place(secondary.span()),
            secondary.message()
        )
        .unwrap();
    }
    for note in diagnostic.notes() {
        writeln!(output, "  note: {note}").unwrap();
    }
    for help in diagnostic.help() {
        writeln!(output, "  help: {help}").unwrap();
    }
    for suggestion in diagnostic.suggestions() {
        writeln!(output, "  suggestion: {}", suggestion.message()).unwrap();
        for edit in suggestion.edits() {
            writeln!(
                output,
                "    insert {:?} at {:?}",
                edit.new_text(),
                edit.span().range()
            )
            .unwrap();
        }
    }
}

/// Builds the program of `modules` (module path written `a::b`, text) in
/// `mode`, with the module `core` as the mounted `core` if `core` is set.
fn build_program(modules: &[(&str, &str)], mode: Mode, core: bool) -> Built {
    let mut sources = SourceMap::new();
    let mut parsed = Vec::new();
    for &(path, text) in modules {
        let name = if path.is_empty() {
            "main.bs".to_owned()
        } else {
            format!("src/{}.bs", path.replace("::", "/"))
        };
        let file = sources.add(name, text).unwrap();
        let parse = parse_structure(file, text).unwrap();
        let module_path = if path.is_empty() {
            ModulePath::empty()
        } else {
            ModulePath::new(path.split("::"))
        };
        parsed.push((module_path, file, text, parse));
    }
    let program_modules = parsed
        .iter()
        .map(|(path, file, text, parse)| {
            ModuleSource::new(path.clone(), *file, text, parse.source_file())
        })
        .collect();
    let mut program = Program::new(program_modules, mode);
    if core {
        let index = modules
            .iter()
            .position(|(path, _)| *path == "core")
            .unwrap();
        program = program.with_core(index);
    }
    let sets = build(&program);
    Built {
        sources,
        paths: modules.iter().map(|(path, _)| (*path).to_owned()).collect(),
        sets,
    }
}

/// Builds the project of `modules` without `core`.
fn project(modules: &[(&str, &str)]) -> Built {
    build_program(modules, Mode::Project, false)
}

/// The modules of decision 0032's and 0033's examples.
const DIGITS: &str = "export precedence Joining above Additive;
precedence Additive;

export infix operator <> (Joining, left) = join;
export infix operator ~~ (Chaining, right) = chain;
infix operator ** (Additive) = power;
export prefix operator <> (Additive) = negate;

precedence Chaining below Joining;
";

#[test]
fn a_module_sees_its_own_and_its_imported_operators() {
    let built = project(&[
        ("digits", DIGITS),
        (
            "main",
            "import digits::operator <>;\n\nfunction main() ~> I32 { 0 }\n",
        ),
        ("other", "function f() ~> I32 { 0 }\n"),
    ]);
    assert_eq!(built.diagnostics(), "");
    let digits = built.environment("digits");
    for symbol in ["<>", "~~", "**"] {
        assert!(digits.is_active(symbol, Fixity::Infix), "{symbol}");
    }
    assert!(digits.is_active("<>", Fixity::Prefix));
    let joining = digits.infix("<>").unwrap();
    assert_eq!(joining.associativity(), Associativity::Left);
    let chaining = digits.infix("~~").unwrap();
    assert_eq!(chaining.associativity(), Associativity::Right);
    let additive = digits.infix("**").unwrap();
    assert_eq!(additive.associativity(), Associativity::None);
    // The relation is the transitive closure: Joining > Chaining and
    // Joining > Additive.
    assert_eq!(
        digits.compare(joining.group(), chaining.group()),
        GroupOrder::Greater
    );
    assert_eq!(
        digits.compare(additive.group(), joining.group()),
        GroupOrder::Less
    );
    assert_eq!(
        digits.compare(chaining.group(), additive.group()),
        GroupOrder::Unrelated
    );
    // `import digits::operator <>;` brings both exported fixities, and
    // nothing else; the relation is the same.
    let main = built.environment("main");
    assert!(main.is_active("<>", Fixity::Infix));
    assert!(main.is_active("<>", Fixity::Prefix));
    assert!(!main.is_active("~~", Fixity::Infix));
    assert!(!main.is_active("**", Fixity::Infix));
    assert_eq!(main.exporters("~~", Fixity::Infix), ["digits"]);
    assert_eq!(main.exporters("**", Fixity::Infix).len(), 0);
    let imported = main.infix("<>").unwrap();
    assert_eq!(
        main.group_name(imported.group()),
        Some("Joining"),
        "the group of the declaration"
    );
    let other = built.environment("other");
    assert!(other.is_empty());
    assert_eq!(other.exporters("<>", Fixity::Prefix), ["digits"]);
    // A module is not its own exporter.
    assert_eq!(digits.exporters("<>", Fixity::Infix).len(), 0);
}

#[test]
fn groups_of_two_modules_are_related_through_a_third_module() {
    // `upper::Upper > Middle > lower::Lower` through the declaration of
    // `middle`, which neither `upper` nor `lower` imports: the relation is
    // the transitive closure over the whole program.
    let built = project(&[
        (
            "lower",
            "export precedence Lower;\nexport infix operator --- (Lower) = f;\n",
        ),
        (
            "main",
            "import lower::operator ---;\nimport upper::operator +++;\n\nfunction main() ~> I32 { 0 }\n",
        ),
        (
            "middle",
            "import lower::Lower;\n\nprecedence Middle above Lower, below upper::Upper;\n",
        ),
        (
            "upper",
            "export precedence Upper;\nexport infix operator +++ (Upper) = g;\n",
        ),
    ]);
    assert_eq!(built.diagnostics(), "");
    let main = built.environment("main");
    let upper = main.infix("+++").unwrap().group();
    let lower = main.infix("---").unwrap().group();
    assert_eq!(main.compare(upper, lower), GroupOrder::Greater);
    assert_eq!(main.compare(lower, upper), GroupOrder::Less);
}

#[test]
fn own_declarations_beat_imports_and_imports_beat_the_prelude() {
    let core = "export precedence Additive;\nexport precedence Low below Additive;\n\
                export infix operator + (Additive, left) = add;\n\
                export infix operator <> (Additive, left) = join;\n";
    let built = build_program(
        &[
            ("core", core),
            (
                "digits",
                "export precedence Joining;\nexport infix operator <> (Joining, right) = j;\n",
            ),
            ("imports", "import digits::operator <>;\n"),
            (
                "own",
                "import digits::operator <>;\n\ninfix operator + (Additive, right) = plus;\n",
            ),
            ("opted", "prelude = false;\n"),
            (
                "grouped",
                "precedence Mine above Additive;\ninfix operator %% (Mine) = m;\n",
            ),
        ],
        Mode::Project,
        true,
    );
    insta::assert_snapshot!(built.diagnostics());
    let imports = built.environment("imports");
    assert_eq!(
        imports.infix("<>").unwrap().associativity(),
        Associativity::Right,
        "the import beats the prelude"
    );
    assert!(imports.is_active("+", Fixity::Infix), "the prelude");
    let own = built.environment("own");
    assert_eq!(
        own.infix("+").unwrap().associativity(),
        Associativity::Right
    );
    let opted = built.environment("opted");
    assert!(opted.is_empty(), "prelude = false;");
    assert_eq!(opted.exporters("+", Fixity::Infix), ["core"]);
    // The prelude's groups are found like names.
    let grouped = built.environment("grouped");
    let mine = grouped.infix("%%").unwrap().group();
    let additive = grouped.infix("+").unwrap().group();
    assert_eq!(grouped.compare(mine, additive), GroupOrder::Greater);
    // `core` has no prelude of its own.
    assert_eq!(
        built
            .environment("core")
            .infix("<>")
            .unwrap()
            .associativity(),
        Associativity::Left
    );
}

#[test]
fn duplicates_are_e0004() {
    let built = project(&[
        (
            "a",
            "infix operator <> (G, left) = f;\nprefix operator <> (G) = g;\n\
             infix operator <> (G, right) = h;\nprecedence G;\nprecedence G above H;\n\
             precedence H;\nclass Point {}\nprecedence Point;\nprecedence Shape;\nclass Shape {}\n\
             function f() ~> I32 { 0 }\nfunction f() ~> I32 { 1 }\n",
        ),
        ("b", "import a::Thing;\n\nprecedence Thing;\n"),
    ]);
    insta::assert_snapshot!(built.diagnostics());
    // The first declaration counts.
    let a = built.environment("a");
    assert_eq!(a.infix("<>").unwrap().associativity(), Associativity::Left);
}

#[test]
fn operator_imports_are_resolved_and_checked() {
    let built = project(&[
        (
            "digits",
            "export precedence Joining;\ninfix operator <<>> (Joining) = f;\n\
             export infix operator <> (Joining, left) = join;\nprefix operator <> (Joining) = n;\n",
        ),
        (
            "joins",
            "export infix operator <> (Joining, left) = join;\nprecedence Joining;\n",
        ),
        ("deep::inner", "export prefix operator ! (G) = f;\n"),
        (
            "main",
            "import digits::operator <>;\nimport joins::operator <>;\nimport digit::operator <>;\n\
             import digits::operator <<>>;\nimport digits::operator ^^;\n\
             import deep::operator <>;\nimport deep::missing::operator <>;\n\
             import digits::operator <>;\nimport main::operator %%;\n\n\
             infix operator %% (G) = f;\n",
        ),
    ]);
    insta::assert_snapshot!(built.diagnostics());
    let main = built.environment("main");
    // Failed imports make their symbols known.
    assert!(main.is_known("<<>>"));
    assert!(main.is_known("^^"));
    // The prefix `<>` of `digits` is not exported: not brought, no error.
    assert!(!main.is_active("<>", Fixity::Prefix));
    assert!(main.is_active("<>", Fixity::Infix));
}

#[test]
fn unknown_groups_are_e0077() {
    let built = project(&[
        ("digits", "export precedence Joining;\nprecedence Hidden;\n"),
        ("joins", "export precedence Wide;\n"),
        ("wider", "export precedence Wide;\n"),
        (
            "main",
            "import digits::Joining;\nimport digits::Hidden;\nimport digits::Missing;\n\
             import shapes::Point;\nimport digits::Hidden2;\n\n\
             class Point {}\n\
             precedence A above Additiv, Point, Joining, Hidden, Missing;\n\
             precedence B above digits::Hidden, digits::Joining, digits::Nope, nowhere::X;\n\
             precedence C above Wide, main::A;\n\
             infix operator <> (Unknown, left) = f;\n\
             infix operator ~~ (Joining, left) = f;\n",
        ),
        ("shapes", "export class Point {}\n"),
    ]);
    insta::assert_snapshot!(built.diagnostics());
    let main = built.environment("main");
    let unknown = main.infix("<>").unwrap().group();
    assert!(main.is_error_group(unknown));
    assert_eq!(main.group_name(unknown), Some("Unknown"));
    let joining = main.infix("~~").unwrap().group();
    assert!(!main.is_error_group(joining));
}

#[test]
fn the_import_help_of_e0077_names_the_one_exporter() {
    let built = project(&[
        ("digits", "export precedence Joining;\n"),
        (
            "main",
            "// Header.\n\nimport a::b;\n\nprecedence A above Joining;\n",
        ),
        ("a", "export function b() ~> I32 { 0 }\n"),
    ]);
    insta::assert_snapshot!(built.diagnostics());
}

#[test]
fn cycles_are_e0078_and_their_edge_is_dropped() {
    // Decision 0032's example: `a` comes first in module-path order.
    let built = project(&[
        ("b", "import a::A;\n\nexport precedence B above A;\n"),
        ("a", "export precedence A above b::B;\n"),
    ]);
    insta::assert_snapshot!(built.diagnostics());
    let built = project(&[(
        "m",
        "precedence A above A;\nprecedence B above C below C;\nprecedence C;\n\
         precedence D above E;\nprecedence E above F;\nprecedence F above D, G;\n\
         precedence G;\ninfix operator <> (D) = f;\ninfix operator >< (G) = f;\n",
    )]);
    insta::assert_snapshot!(built.diagnostics());
    let m = built.environment("m");
    let d = m.infix("<>").unwrap().group();
    let g = m.infix("><").unwrap().group();
    // `F above G` stays; `F above D` was dropped.
    assert_eq!(m.compare(d, g), GroupOrder::Greater);
}

#[test]
fn single_files_import_operators_only_from_core() {
    let built = build_program(
        &[(
            "",
            "import digits::operator <>;\n\nfunction main() ~> I32 { 0 }\n",
        )],
        Mode::SingleFile,
        false,
    );
    insta::assert_snapshot!(built.diagnostics());
    assert!(built.environment("").is_known("<>"));
    let built = build_program(
        &[
            ("", "prelude = false;\nimport core::operator +;\n"),
            (
                "core",
                "export precedence Additive;\nexport infix operator + (Additive, left) = add;\n",
            ),
        ],
        Mode::SingleFile,
        true,
    );
    assert_eq!(built.diagnostics(), "");
    assert!(built.environment("").is_active("+", Fixity::Infix));
}

#[test]
fn build_with_core_mounts_core_and_returns_the_sets_of_the_given_modules() {
    let mut sources = SourceMap::new();
    let text = "import core::operator <>;\n\nprecedence Joining;\n\ninfix operator <> (Joining, \
                left) = join;\n";
    let file = sources.add("main.bs", text).unwrap();
    let core = backseat_library::add_core(&mut sources).unwrap();
    let structure = parse_structure(file, text).unwrap();
    let modules = vec![ModuleSource::new(
        ModulePath::empty(),
        file,
        text,
        structure.source_file(),
    )];
    let sets = backseat_library::build_with_core(modules, Mode::SingleFile, core).unwrap();
    // One environment, the module's; `core`'s is not returned.
    assert!(sets.environment(1).is_none());
    let environment = sets.environment(0).unwrap();
    assert!(environment.infix("<>").is_some());
    // The import resolves against the mounted `core`, which declares no `<>`: `E0066` (a path
    // that names no module or declaration), not `E0065` (an import in a single file).
    let codes: Vec<&str> = sets
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| {
            diagnostic
                .code()
                .map(backseat_diagnostics::DiagnosticCode::as_str)
        })
        .collect();
    assert!(codes.contains(&"E0066"), "{codes:?}");
    assert!(!codes.contains(&"E0065"), "{codes:?}");
}
