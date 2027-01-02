//! Attributes in the constructed program (decision 0036; #497, #498, #492): the handlers of class
//! attributes and their runs (§9–§13) in single files and in projects built in memory, and the
//! `intrinsic::` attributes outside `core` (§14; decision 0033, §3), which are `E0080` (an
//! intrinsic declaration outside `core`) in every position that the parser accepts, once per
//! attribute, labeled on its path, also with arguments.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_base::{ModulePath, SourceMap, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_sema::{Database, ExecutionPolicy, Project, ProjectModule, Value};
use common::Analyzed;

/// The message of `E0080` (an intrinsic declaration outside `core`).
const OUTSIDE_CORE: &str = "intrinsic declarations are only allowed in the `core` library";

/// Each diagnostic of `analyzed` in order: its code, message, the one-based line and column of
/// its primary label and the label's text.
fn reported(analyzed: &Analyzed) -> Vec<(String, String, (u32, u32), String)> {
    analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary_label().unwrap().span();
            (
                diagnostic
                    .code()
                    .map_or("", DiagnosticCode::as_str)
                    .to_owned(),
                diagnostic.message().to_owned(),
                analyzed.position(span),
                analyzed.text(span).to_owned(),
            )
        })
        .collect()
}

/// The expected entry of [`reported`] for an `E0080` at `at` on the attribute path `path`.
fn outside_core(at: (u32, u32), path: &str) -> (String, String, (u32, u32), String) {
    (
        "E0080".to_owned(),
        OUTSIDE_CORE.to_owned(),
        at,
        path.to_owned(),
    )
}

/// The expected entry of [`reported`] for an `E0023` with `message` at `at` on `text`.
fn not_supported(
    message: &str,
    at: (u32, u32),
    text: &str,
) -> (String, String, (u32, u32), String) {
    ("E0023".to_owned(), message.to_owned(), at, text.to_owned())
}

#[test]
fn intrinsic_attributes_outside_core_are_e0080_in_every_position() {
    let text = "[[intrinsic::I32]] class P {
    [[intrinsic::x]] x: I32;
    [[intrinsic::make]] function make() ~> I32 { 0 }
    inner: class { [[intrinsic::y]] y: I32; [[intrinsic::g]] function g() ~> I32 { 1 } };
}
[[intrinsic::f]] function main() ~> I32 { 0 }
[[intrinsic::putchar]] unsafe extern function putchar(c: I32) ~> I32;
";
    let analyzed = Analyzed::parse("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            outside_core((1, 3), "intrinsic::I32"),
            outside_core((2, 7), "intrinsic::x"),
            outside_core((3, 7), "intrinsic::make"),
            outside_core((4, 22), "intrinsic::y"),
            outside_core((4, 47), "intrinsic::g"),
            outside_core((6, 3), "intrinsic::f"),
            outside_core((7, 3), "intrinsic::putchar"),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn attributes_with_arguments_and_unsupported_positions_have_only_their_own_diagnostics() {
    // An intrinsic attribute outside `core` is `E0080` also with arguments.
    let text = "[[derive::tag(1)]] [[intrinsic::I32(2)]] class P {
    [[serde::skip]] x: I32;
}
[[log::trace]] function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::parse_allowing_syntax_errors("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            not_supported("attribute arguments are not supported yet", (1, 14), "(1)"),
            outside_core((1, 22), "intrinsic::I32"),
            not_supported("attribute arguments are not supported yet", (1, 36), "(2)"),
            not_supported(
                "attributes on fields are not supported yet",
                (2, 5),
                "[[serde::skip]]"
            ),
            not_supported(
                "attributes on functions are not supported yet",
                (4, 1),
                "[[log::trace]]"
            ),
        ]
    );
}

#[test]
fn intrinsic_attributes_of_injected_classes_and_members_are_e0080() {
    // Labeled on the path of the attribute inside the literal; an intrinsic attribute on a field
    // has no position diagnostic.
    let text = "comptime {
    inject(`{ class Gen { [[intrinsic::a]] a: I32; } }`);
}
class P {
    comptime { inject(`{ [[intrinsic::b]] b: I32; }`); }
}
function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::parse("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            outside_core((2, 29), "intrinsic::a"),
            outside_core((5, 28), "intrinsic::b"),
        ],
        "{}",
        analyzed.rendered()
    );
}

// Handlers of class attributes (#498).

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, with the execution policy
    /// `policy`.
    fn with_policy(text: &str, policy: ExecutionPolicy) -> Self {
        let mut analyzed = Self::parse("attributes.bs", text);
        analyzed.db.set_execution_policy(policy);
        analyzed
    }

    /// Each attribute or hook run as its unit's name and its outcome in words, in run order.
    fn runs(&self) -> Vec<(String, &'static str)> {
        runs(&self.db)
    }

    /// The position, text and message of each label of `diagnostic`, the primary one first.
    fn all_labels(&self, diagnostic: &Diagnostic) -> Vec<((u32, u32), String, String)> {
        let primary = diagnostic.primary_label().unwrap();
        std::iter::once((
            self.position(primary.span()),
            self.text(primary.span()).to_owned(),
            primary.message().unwrap_or_default().to_owned(),
        ))
        .chain(diagnostic.secondary_labels().iter().map(|label| {
            (
                self.position(label.span()),
                self.text(label.span()).to_owned(),
                label.message().to_owned(),
            )
        }))
        .collect()
    }

    /// The result of interpreting `main`.
    fn main(&self) -> Value {
        self.db.interpret(self.function("main")).unwrap().unwrap()
    }
}

/// Each run of the event "class complete" of `db` as its unit's name, or `(not built)`, and its
/// outcome in words, in the order they ran.
fn runs(db: &Database) -> Vec<(String, &'static str)> {
    db.hook_outcomes()
        .unwrap()
        .iter()
        .map(|outcome| {
            (
                outcome
                    .unit()
                    .map_or_else(|| "(not built)".to_owned(), |unit| unit.name().to_owned()),
                outcome.result().description(),
            )
        })
        .collect()
}

/// The pairs of `expected` as owned strings.
fn owned(expected: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    expected
        .iter()
        .map(|&(unit, outcome)| (unit.to_owned(), outcome))
        .collect()
}

/// The decision's example "Order with hooks and duplicates", with `add_tag` injecting `tag`.
fn ordered(add_tag: &str) -> String {
    format!(
        "init {{
    on_class_complete(add_tag);
}}

[[add_fields]]
[[add_tag]]
class Point {{
    x: I32;
}}

function add_fields(T: Type) ~> Unit {{
    inject(`{{ function fields() ~> I32 {{ $(field_count(T)) }} }}`);
}}

function add_tag(T: Type) ~> Unit {{
    {add_tag}
}}

function main() ~> I32 {{
    Point::fields()
}}
"
    )
}

#[test]
fn attributes_run_in_written_order_before_the_hooks_and_duplicates_run_twice() {
    // Decision 0036, Examples, "Order with hooks and duplicates" (§10, owner Q7).
    let analyzed = Analyzed::parse("attributes.bs", &ordered(""));
    analyzed.assert_builds();
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("Point::attribute@5:3", "committed"),
            ("Point::attribute@6:3", "committed"),
            ("Point::hook@2:5", "committed"),
        ])
    );
    // `add_fields` ran first and saw the one written field.
    assert_eq!(analyzed.main(), Value::I32(1));
    // The same attribute twice runs twice.
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "[[h]]\n[[h]]\nclass P { }\nfunction h(T: Type) ~> Unit { }\nfunction main() ~> I32 { 0 }\n",
    );
    analyzed.assert_builds();
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("P::attribute@1:3", "committed"),
            ("P::attribute@2:3", "committed"),
        ])
    );
}

#[test]
fn a_hook_after_an_attribute_with_the_same_handler_fails_on_the_duplicate_member() {
    // With `add_tag` injecting `tag: I32;`, the hook run fails with `E0004` (defined more than
    // once) and the hook labels, and rolls back only its own injection.
    let analyzed = Analyzed::parse("attributes.bs", &ordered("inject(`{ tag: I32; }`);"));
    assert_eq!(analyzed.codes(), ["E0004"], "{}", analyzed.rendered());
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "field `tag` is declared more than once"
    );
    let labels = analyzed.all_labels(diagnostic);
    assert_eq!(
        labels[..2],
        [
            (
                (7, 7),
                "Point".to_owned(),
                "this class is complete here; the hook `add_tag` runs for it".to_owned()
            ),
            ((2, 23), "add_tag".to_owned(), "registered here".to_owned()),
        ]
    );
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("Point::attribute@5:3", "committed"),
            ("Point::attribute@6:3", "committed"),
            ("Point::hook@2:5", "rolled back"),
        ])
    );
    // `Point` keeps the attribute run's `tag`, once.
    let ast = analyzed.db.program().unwrap();
    let dump = ast.dump(&backseat_base::LineIndex::new(analyzed.db.source_text()).unwrap());
    let fields = dump
        .lines()
        .filter(|line| line.trim_start().starts_with("field:") && line.contains("\"tag\""))
        .count();
    assert_eq!(fields, 1, "{dump}");
}

#[test]
fn a_handler_whose_signature_does_not_match_is_e0074_once_and_does_not_run() {
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "[[main]]\nclass P { }\n[[main]]\nclass Q { }\nfunction main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0074", "E0074"],
        "{}",
        analyzed.rendered()
    );
    let diagnostic = &analyzed.db.diagnostics().unwrap()[0];
    assert_eq!(
        diagnostic.message(),
        "function `main` cannot be an attribute handler: its signature is `() ~> I32`, not \
         `(T: Type) ~> Unit`"
    );
    assert_eq!(
        analyzed.all_labels(diagnostic),
        [
            (
                (1, 3),
                "main".to_owned(),
                "expected `(T: Type) ~> Unit`".to_owned()
            ),
            ((5, 10), "main".to_owned(), "declared here".to_owned()),
        ]
    );
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("(not built)", "not performed"),
            ("(not built)", "not performed")
        ])
    );
}

#[test]
fn handlers_that_are_no_functions_or_static_functions_are_rejected() {
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "unsafe extern function putchar(c: I32) ~> I32;
[[inject]] class A { }
[[putchar]] class B { }
[[A]] class C {
    function make() ~> I32 { 1 }
}
[[C::make]] class D { }
[[I32]] class E { }
[[nothing::f]] class F { }
function main() ~> I32 { 0 }
",
    );
    assert_eq!(
        reported(&analyzed),
        [
            (
                "E0074".to_owned(),
                "the intrinsic `inject` cannot be an attribute handler".to_owned(),
                (2, 3),
                "inject".to_owned()
            ),
            (
                "E0074".to_owned(),
                "the extern function `putchar` cannot be an attribute handler".to_owned(),
                (3, 3),
                "putchar".to_owned()
            ),
            (
                "E0074".to_owned(),
                "the attribute `A` must name a function".to_owned(),
                (4, 3),
                "A".to_owned()
            ),
            not_supported(
                "paths that are not called are not supported yet",
                (7, 3),
                "C::make"
            ),
            (
                "E0074".to_owned(),
                "the attribute `I32` must name a function".to_owned(),
                (8, 3),
                "I32".to_owned()
            ),
            (
                "E0005".to_owned(),
                "cannot find `nothing` in this file".to_owned(),
                (9, 3),
                "nothing".to_owned()
            ),
        ],
        "{}",
        analyzed.rendered()
    );
    // None of them runs.
    assert!(
        analyzed
            .runs()
            .iter()
            .all(|(_, outcome)| *outcome == "not performed")
    );
}

#[test]
fn a_handler_that_a_later_block_injects_gets_the_order_hint() {
    let text = "[[later]]
class G { }

comptime {
    inject(`{ function later(T: Type) ~> Unit { } }`);
}

[[early]]
class H { }

function main() ~> I32 { 0 }
";
    let text = text.replace(
        "[[early]]",
        "comptime {\n    inject(`{ function early(T: Type) ~> Unit { } }`);\n}\n\n[[early]]",
    );
    let analyzed = Analyzed::parse("attributes.bs", &text);
    assert_eq!(analyzed.codes(), ["E0005"], "{}", analyzed.rendered());
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.message(), "cannot find `later` in this file");
    assert_eq!(diagnostic.help(), ["move that block before `G`"]);
    assert!(analyzed.all_labels(diagnostic).contains(&(
        (4, 1),
        "comptime".to_owned(),
        "injected by this later compile-time block".to_owned()
    )));
    // A function that an earlier block injected can be named (§9).
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("(not built)", "not performed"),
            ("H::attribute@12:3", "committed"),
        ])
    );
}

#[test]
fn a_failed_attribute_run_has_the_attribute_labels_and_later_runs_still_run() {
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "[[spin]]
[[add_tag]]
class A {
    x: I32;
}

function spin(T: Type) ~> Unit {
    spin(T);
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { 5 } }`);
}

function main() ~> I32 {
    A::tag()
}
",
    );
    assert_eq!(analyzed.codes(), ["E0043"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    let labels = analyzed.all_labels(analyzed.single());
    assert_eq!(
        labels[..2],
        [
            (
                (3, 7),
                "A".to_owned(),
                "this class is complete here; the attribute `spin` runs for it".to_owned()
            ),
            ((1, 1), "[[spin]]".to_owned(), "written here".to_owned()),
        ]
    );
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("A::attribute@1:3", "rolled back"),
            ("A::attribute@2:3", "committed"),
        ])
    );
}

#[test]
fn the_step_budget_and_a_denied_capability_in_an_attribute_run_have_the_attribute_labels() {
    let spin = "[[spin]]
class A { }

function spin(T: Type) ~> Unit {
    loop(1000);
}

function loop(n: I32) ~> I32 {
    loop(n)
}

function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::with_policy(
        spin,
        ExecutionPolicy {
            max_steps: 100,
            max_call_depth: 100_000,
            ..ExecutionPolicy::default()
        },
    );
    assert_eq!(analyzed.codes(), ["E0042"], "{}", analyzed.rendered());
    let labels = analyzed.all_labels(analyzed.single());
    assert_eq!(
        labels[..2],
        [
            (
                (2, 7),
                "A".to_owned(),
                "this class is complete here; the attribute `spin` runs for it".to_owned()
            ),
            ((1, 1), "[[spin]]".to_owned(), "written here".to_owned()),
        ]
    );
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "[[add_port]]
class Server {
    x: I32;
}

function add_port(T: Type) ~> Unit {
    inject(`{ function port() ~> I32 { $(read_env(`{ PORT }`)) } }`);
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0045"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.runs(),
        owned(&[("Server::attribute@1:3", "rolled back")])
    );
}

#[test]
fn an_attribute_run_counts_as_one_level_of_nesting() {
    // Decision 0036 §13, §22: an attribute run is one nesting level, as a hook run
    // (`hooks.rs`); `E0044` (evaluations nested too deeply) in it gets the attribute labels,
    // and its chain starts at the attribute's unit.
    let text = "[[nested]]
class A { }

function f0() ~> I32 {
    comptime f1()
}

function f1() ~> I32 {
    comptime 1
}

function nested(T: Type) ~> Unit {
    f0();
}

function main() ~> I32 {
    f0()
}
";
    let limit = |max_evaluation_nesting| {
        Analyzed::with_policy(
            text,
            ExecutionPolicy {
                max_evaluation_nesting,
                ..ExecutionPolicy::default()
            },
        )
    };
    let analyzed = limit(3);
    analyzed.assert_builds();
    assert_eq!(
        analyzed.runs(),
        [("A::attribute@1:3".to_owned(), "committed")]
    );
    let analyzed = limit(2);
    assert_eq!(analyzed.codes(), ["E0044"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.runs(),
        [("A::attribute@1:3".to_owned(), "rolled back")]
    );
    let rendered = analyzed.rendered();
    for text in [
        "this class is complete here; the attribute `nested` runs for it",
        "written here",
        "A::attribute@1:3",
    ] {
        assert!(rendered.contains(text), "{text}\n{rendered}");
    }
}

#[test]
fn an_attribute_run_keeps_the_diagnostics_of_its_handler_with_its_label() {
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "[[h]]
class Point {
    x: I32;
}

function h(T: Type) ~> Unit {
    later();
}

comptime {
    inject(`{ function later() ~> Unit { } }`);
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0005"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    let diagnostic = analyzed.single();
    assert!(analyzed.all_labels(diagnostic).contains(&(
        (1, 3),
        "h".to_owned(),
        "needed when this attribute runs for `Point`".to_owned()
    )));
    assert_eq!(diagnostic.help(), ["move that block before `Point`"]);
    let outcomes = analyzed.db.hook_outcomes().unwrap();
    assert_eq!(outcomes[0].diagnostics(), []);
    assert_eq!(outcomes[0].kept_diagnostics().len(), 1);
}

#[test]
fn an_attribute_after_export_is_applied() {
    let text = "[[a]] export [[b]] class P { }
function a(T: Type) ~> Unit { inject(`{ function one() ~> I32 { 1 } }`); }
function b(T: Type) ~> Unit { inject(`{ function two() ~> I32 { 2 } }`); }
function main() ~> I32 { P::two() }
";
    let analyzed = Analyzed::parse_allowing_syntax_errors("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [(
            "E0021".to_owned(),
            "attributes must come before `export`".to_owned(),
            (1, 14),
            "[[b]]".to_owned()
        )]
    );
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("P::attribute@1:3", "committed"),
            ("P::attribute@1:16", "committed"),
        ])
    );
}

#[test]
fn an_attribute_with_an_error_in_its_path_or_arguments_does_not_run() {
    // An attribute with arguments has only the parser's `E0023`; it is not resolved (§5).
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "attributes.bs",
        "[[h(1)]]\nclass P { }\nfunction h(T: Type) ~> Unit { }\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0023"], "{}", analyzed.rendered());
    assert_eq!(analyzed.runs(), []);
}

#[test]
fn an_attribute_of_an_injected_class_runs_when_the_block_commits_before_the_hooks() {
    // Decision 0036, §13: the attribute is part of the injected class and runs at its event,
    // when the block commits, before the hook table; its position is in the literal.
    let analyzed = Analyzed::parse(
        "attributes.bs",
        "init {
    on_class_complete(add_tag);
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { $(field_count(T)) } }`);
}

function add_a(T: Type) ~> Unit {
    inject(`{ a: I32; }`);
}

comptime {
    inject(`{ [[add_a]] class Gen { x: I32; } }`);
}

function main() ~> I32 {
    Gen::tag()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(
        analyzed.runs(),
        owned(&[
            ("Gen::attribute@14:17", "committed"),
            ("Gen::hook@2:5", "committed"),
        ])
    );
    // The hook saw the attribute run's injection.
    assert_eq!(analyzed.main(), Value::I32(2));
}

// Projects.

/// A project built in memory, with its database.
struct Projected {
    /// The source map that holds the modules.
    sources: SourceMap,
    /// The database whose input is the project.
    db: Database,
}

impl Projected {
    /// A project with the modules `modules`, each a module path written as `a::b` and its text.
    fn new(modules: &[(&str, &str)]) -> Self {
        let mut sources = SourceMap::new();
        let mut parses = Vec::new();
        for &(path, text) in modules {
            let path = ModulePath::new(path.split("::"));
            let name = format!("src/{}.bs", path.segments().join("/"));
            let file = sources.add(name, text).unwrap();
            let parse = backseat_syntax::parse(file, text).unwrap();
            assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
            parses.push((path, text, parse));
        }
        let ast = backseat_ast::lower_project(
            parses.iter().map(|(path, _, parse)| (path.clone(), parse)),
        )
        .unwrap();
        let mut project = Project::new(ast);
        for (path, text, parse) in &parses {
            project = project.with_module(ProjectModule::new(
                path.clone(),
                parse.file(),
                *text,
                parse.diagnostics().clone(),
            ));
        }
        Self {
            sources,
            db: Database::from_project(project),
        }
    }

    /// Each diagnostic: its code, message, and the file, line and column of its primary label.
    fn reported(&self) -> Vec<(String, String, (String, u32, u32))> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic
                        .code()
                        .map_or("", DiagnosticCode::as_str)
                        .to_owned(),
                    diagnostic.message().to_owned(),
                    self.at(diagnostic.primary_label().unwrap().span()),
                )
            })
            .collect()
    }

    /// The file, one-based line and column of the start of `span`.
    fn at(&self, span: Span) -> (String, u32, u32) {
        let line_col = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        (
            self.sources.get(span.file()).unwrap().name().to_owned(),
            line_col.line() + 1,
            line_col.column() + 1,
        )
    }

    /// The diagnostics, rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.db.diagnostics().unwrap(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }
}

/// `src/derive.bs` of the decision's examples.
const DERIVE: &str = "export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}

function private_handler(T: Type) ~> Unit {
}
";

/// The location `(file, line, column)`.
fn at(file: &str, line: u32, column: u32) -> (String, u32, u32) {
    (file.to_owned(), line, column)
}

#[test]
fn the_reference_programs_attribute_runs_a_handler_of_another_module_before_the_hooks() {
    // Decision 0036, Examples, "The reference program's attribute", without the arithmetic in
    // the block, and with a hook of `shapes`.
    let projected = Projected::new(&[
        (
            "main",
            "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::fields()\n}\n",
        ),
        ("derive", DERIVE),
        (
            "shapes",
            "init {
    on_class_complete(derive::add_tag);
}

[[derive::add_fields]]
export class Point {
    x: I32;
    y: I32;

    comptime {
        inject(`{ function sum() ~> I32 { $(field_count(Self)) } }`);
    }
}
",
        ),
    ]);
    assert_eq!(projected.reported(), [], "{}", projected.rendered());
    assert_eq!(
        runs(&projected.db),
        owned(&[
            ("shapes::Point::attribute@5:3", "committed"),
            ("shapes::Point::hook@2:5", "committed"),
        ])
    );
    let main = match projected.db.lookup_in(
        projected
            .db
            .ast()
            .modules()
            .find(|&module| {
                projected.db.ast().module_path(module) == Some(&ModulePath::new(["main"]))
            })
            .unwrap(),
        "main",
    ) {
        Ok(Some(backseat_sema::Definition::Function(main))) => main,
        other => panic!("no `main`: {other:?}"),
    };
    // `add_fields` saw the two written fields and the static function of the block, before the
    // hook injected `tag`.
    assert_eq!(
        projected.db.interpret(main).unwrap().unwrap(),
        Value::I32(2)
    );
}

#[test]
fn paths_of_another_module_that_do_not_resolve_are_reported_on_the_path() {
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("derive", DERIVE),
        (
            "shapes",
            "function derive() ~> I32 { 0 }
[[derive::private_handler]]
export class A { }
[[nothing::handler]]
export class B { }
[[sub::handler]]
export class C { }
[[derive]]
export class D { }
",
        ),
        ("sub", "export function other() ~> I32 { 0 }\n"),
    ]);
    let reported: Vec<(String, (String, u32, u32))> = projected
        .reported()
        .into_iter()
        .map(|(code, _, at)| (code, at))
        .collect();
    assert_eq!(
        reported,
        [
            ("E0068".to_owned(), at("src/shapes.bs", 2, 3)),
            ("E0005".to_owned(), at("src/shapes.bs", 4, 3)),
            ("E0066".to_owned(), at("src/shapes.bs", 6, 8)),
            ("E0074".to_owned(), at("src/shapes.bs", 8, 3)),
        ],
        "{}",
        projected.rendered()
    );
}

#[test]
fn a_private_handler_of_another_module_is_e0067_and_a_module_is_no_handler() {
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("derive", DERIVE),
        (
            "shapes",
            "[[derive::private_handler]]\nexport class A { }\n[[derive::add_tag::x]]\nexport \
             class B { }\n",
        ),
        ("tools::inner", "export function f(T: Type) ~> Unit { }\n"),
        ("other", "[[tools::inner]]\nexport class C { }\n"),
    ]);
    let reported: Vec<(String, String, (String, u32, u32))> = projected.reported();
    assert_eq!(
        reported,
        [
            (
                "E0023".to_owned(),
                "modules are not values or types".to_owned(),
                at("src/other.bs", 1, 3)
            ),
            (
                "E0067".to_owned(),
                "function `private_handler` of module `derive` is not exported".to_owned(),
                at("src/shapes.bs", 1, 11)
            ),
            (
                "E0023".to_owned(),
                "paths that are not called are not supported yet".to_owned(),
                at("src/shapes.bs", 3, 3)
            ),
        ],
        "{}",
        projected.rendered()
    );
}

#[test]
fn a_cycle_through_an_attribute_run_names_the_attribute_unit() {
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "a",
            "import b::two;

export function add(T: Type) ~> Unit {
}

comptime {
    two();
}
",
        ),
        (
            "b",
            "export function two() ~> I32 { 2 }

[[a::add]]
class Q {
    x: I32;
}
",
        ),
    ]);
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected:\n{}", projected.rendered());
    };
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0041"));
    assert_eq!(
        diagnostic.notes(),
        ["cycle: a::comptime@6:1 → module b → b::Q::attribute@3:3 → module a"]
    );
    let outcomes = projected.db.hook_outcomes().unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].diagnostics(), []);
    assert_eq!(outcomes[0].result().description(), "rolled back");
}

#[test]
fn code_injected_by_an_attribute_run_is_labeled_with_the_attribute() {
    // Decision 0036, §12: "injected here" on the `inject` call and "injected by this attribute
    // into `Point`" on the attribute's path.
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "derive",
            "export function add_one(T: Type) ~> Unit {\n    inject(`{ function one() ~> I32 { \
             helper() } }`);\n}\n",
        ),
        (
            "shapes",
            "[[derive::add_one]]\nexport class Point {\n    x: I32;\n}\n",
        ),
    ]);
    insta::assert_snapshot!(projected.rendered());
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected:\n{}", projected.rendered());
    };
    let secondary: Vec<((String, u32, u32), String)> = diagnostic
        .secondary_labels()
        .iter()
        .map(|label| (projected.at(label.span()), label.message().to_owned()))
        .collect();
    assert_eq!(
        secondary,
        [
            (at("src/derive.bs", 2, 5), "injected here".to_owned()),
            (
                at("src/shapes.bs", 1, 3),
                "injected by this attribute into `Point`".to_owned()
            ),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "these tokens come from module `derive`; injected code is resolved in module \
             `shapes`, where it is inserted"
        ]
    );
}

/// The module `derive` whose literal puts an attribute with the path `path`
/// before an injected class `Gen`, at 10:10.
fn bound_literal(path: &str) -> String {
    format!(
        "export function add_tag(T: Type) ~> Unit {{
    inject(`{{ function tag() ~> I32 {{ 7 }} }}`);
}}

function helper() ~> I32 {{
    1
}}

export function generated() ~> TokenSequence {{
    `{{ [[{path}]] class Gen {{ a: I32; }} }}`
}}

class Holder {{
    function make(T: Type) ~> Unit {{ }}
}}
"
    )
}

/// A project whose module `shapes` inserts the class of `derive`'s literal.
fn inserted(derive: &str) -> Projected {
    Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("derive", derive),
        (
            "shapes",
            "import derive::generated;\n\ncomptime {\n    inject(generated());\n}\n",
        ),
    ])
}

#[test]
fn bound_attribute_paths_run_their_referent_and_check_it() {
    // Decision 0035 §6, §15 point 1 and decision 0036 §13 (#494, #498).
    let shapes = "import derive::generated;

comptime {
    inject(generated());
}

export function tag() ~> I32 {
    Gen::tag()
}
";
    let main = "import shapes::tag;\n\nfunction main() ~> I32 {\n    tag()\n}\n";
    let bound = bound_literal("#add_tag");
    let projected = Projected::new(&[("main", main), ("derive", &bound), ("shapes", shapes)]);
    assert_eq!(projected.reported(), [], "{}", projected.rendered());
    assert_eq!(
        runs(&projected.db),
        owned(&[("shapes::Gen::attribute@10:10", "committed")])
    );
    let projected = inserted(&bound_literal("#helper"));
    assert_eq!(
        projected.reported(),
        [(
            "E0074".to_owned(),
            "function `helper` cannot be an attribute handler: its signature is `() ~> I32`, not \
             `(T: Type) ~> Unit`"
                .to_owned(),
            at("src/derive.bs", 10, 10)
        )],
        "{}",
        projected.rendered()
    );
    // The plain name is resolved in `shapes`, where the class is inserted.
    insta::assert_snapshot!(inserted(&bound_literal("add_tag")).rendered());
}

#[test]
fn bound_attribute_paths_to_a_static_function_or_to_nothing_do_not_run() {
    // Decision 0036 §9: a bound static function is not called.
    let projected = inserted(&bound_literal("#Holder::make"));
    assert_eq!(
        projected.reported(),
        [(
            "E0023".to_owned(),
            "paths that are not called are not supported yet".to_owned(),
            at("src/derive.bs", 10, 10)
        )],
        "{}",
        projected.rendered()
    );
    assert_eq!(
        runs(&projected.db),
        owned(&[("(not built)", "not performed")])
    );
    // A marked name without a referent is reported only where it is
    // written; the literal's function has an error, so the block injects no
    // class and no attribute runs.
    let projected = inserted(&bound_literal("#nope"));
    let reported = projected.reported();
    assert_eq!(
        reported
            .iter()
            .map(|(code, ..)| code.as_str())
            .collect::<Vec<_>>(),
        ["E0005"],
        "{}",
        projected.rendered()
    );
    assert_eq!(
        reported.first().map(|r| r.2.clone()),
        Some(at("src/derive.bs", 10, 10))
    );
    assert_eq!(runs(&projected.db), []);
}
