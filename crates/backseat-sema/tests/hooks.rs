//! Hooks of the event "class complete" (decision 0026-initialization-hooks-and-edit-ownership,
//! §3–§13, §16; #403): registrations in module-level blocks and `E0073` elsewhere, the event in
//! the construction walk and at a block's commit, hook runs with their transactions, outcomes,
//! budgets, nesting, requests and cycles, `inject` into the class, the provenance and labels of
//! hook-injected code, kept diagnostics, the signature check of handlers (`E0074`), the
//! incompleteness of a class until its event, `E0059` for late registrations and the note on
//! names in hook-injected code, in single files and in projects built in memory.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_ast::{ClassId, FunctionId, MemberId, ModuleId, Origin, Provenance};
use backseat_base::{ModulePath, SourceMap, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_sema::{
    BlockResult, CheckedBir, Database, Definition, ExecutionPolicy, HookOutcome, HookResult,
    Project, ProjectModule, Value,
};
use common::Analyzed;

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, as a single file.
    fn new(text: &str) -> Self {
        Self::parse("hooks.bs", text)
    }

    /// Parses and lowers `text` with the execution policy `policy`.
    fn with_policy(text: &str, policy: ExecutionPolicy) -> Self {
        let mut analyzed = Self::new(text);
        analyzed.db.set_execution_policy(policy);
        analyzed
    }

    /// The result of interpreting `main`.
    fn main(&self) -> Value {
        self.db.interpret(self.function("main")).unwrap().unwrap()
    }

    /// The class named `name`.
    fn class(&self, name: &str) -> ClassId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Class(class)) => class,
            other => panic!("`{name}` is not a class: {other:?}"),
        }
    }

    /// Each hook run as its unit's name and its outcome in words, in the order they ran.
    fn runs(&self) -> Vec<(String, &'static str)> {
        runs(&self.db)
    }

    /// The names of the program's evaluation units, in order.
    fn unit_names(&self) -> Vec<String> {
        self.db
            .evaluation_units()
            .unwrap()
            .iter()
            .map(|unit| unit.name().to_owned())
            .collect()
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

    /// The diagnostic with the code `code`; fails unless there is exactly one.
    fn with_code(&self, code: &str) -> &Diagnostic {
        let found: Vec<&Diagnostic> = self
            .db
            .diagnostics()
            .unwrap()
            .iter()
            .filter(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str) == Some(code))
            .collect();
        let [diagnostic] = found[..] else {
            panic!("expected one {code}:\n{}", self.rendered());
        };
        diagnostic
    }
}

/// Each hook run of `db` as its unit's name and its outcome in words, in the order they ran.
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

    /// The module with the path `path`, written as `a::b`.
    fn module(&self, path: &str) -> ModuleId {
        let path = ModulePath::new(path.split("::"));
        let ast = self.db.ast();
        ast.modules()
            .find(|&module| ast.module_path(module) == Some(&path))
            .unwrap()
    }

    /// The function `name` of the module `module`.
    fn function(&self, module: &str, name: &str) -> FunctionId {
        match self.db.lookup_in(self.module(module), name).unwrap() {
            Some(Definition::Function(function)) => function,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The codes of the diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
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

/// The decision's example "Registrations in the wrong place and wrong handlers".
const WRONG: &str = "function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

function register() ~> Unit {
    on_class_complete(add_tag);
}

class P {
    comptime {
        on_class_complete(add_tag);
    }
}

comptime {
    on_class_complete(main);
    on_class_complete(add_tag);
    on_class_complete(add_tag);
}

function main() ~> I32 { 0 }
";

#[test]
fn registrations_in_the_wrong_place_and_wrong_handlers() {
    let analyzed = Analyzed::new(WRONG);
    assert_eq!(
        analyzed.codes(),
        ["E0073", "E0073", "E0074", "E0004"],
        "{}",
        analyzed.rendered()
    );
    insta::assert_snapshot!(analyzed.rendered());
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let message = "hooks can only be registered in `init` or in a module-level compile-time block";
    for (diagnostic, at, label) in [
        (&diagnostics[0], (6, 5), "registered in a function body"),
        (
            &diagnostics[1],
            (11, 9),
            "registered in a class-level block",
        ),
    ] {
        assert_eq!(diagnostic.message(), message);
        assert_eq!(analyzed.labels(diagnostic), (at, Vec::new()));
        assert_eq!(diagnostic.primary_label().unwrap().message(), Some(label));
        assert_eq!(diagnostic.help(), Vec::<String>::new());
    }
    let signature = analyzed.with_code("E0074");
    assert_eq!(
        signature.message(),
        "function `main` cannot be a hook handler: its signature is `() ~> I32`, not \
         `(T: Type) ~> Unit`"
    );
    assert_eq!(
        analyzed.all_labels(signature),
        [
            (
                (16, 23),
                "main".to_owned(),
                "expected `(T: Type) ~> Unit`".to_owned()
            ),
            ((21, 10), "main".to_owned(), "declared here".to_owned()),
        ]
    );
    let duplicate = analyzed.with_code("E0004");
    assert_eq!(
        duplicate.message(),
        "the handler `add_tag` is registered more than once"
    );
    assert_eq!(
        analyzed.labels(duplicate),
        (
            (18, 23),
            vec![
                ((17, 23), "first registered here".to_owned()),
                ((15, 1), "evaluated at compile time here".to_owned()),
            ]
        )
    );
    // The block rolled back: neither of its registrations stays, and no hook runs.
    let module = analyzed.db.ast().modules().next().unwrap();
    assert_eq!(analyzed.db.hook_table(module).unwrap(), []);
    assert_eq!(analyzed.runs(), []);
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert!(matches!(
        outcomes.last().unwrap().result(),
        BlockResult::RolledBack { .. }
    ));
}

#[test]
fn a_registration_anywhere_else_is_e0073_with_its_place() {
    let analyzed = Analyzed::new(
        "function add_tag(T: Type) ~> Unit {
    on_class_complete(add_tag);
}

function helper() ~> Unit {
    on_class_complete(add_tag);
}

function value() ~> I32 {
    comptime on_class_complete(add_tag);
    comptime let u = on_class_complete(add_tag);
    0
}

function wrap(u: Unit) ~> Unit { }

comptime {
    helper();
    wrap(on_class_complete(add_tag));
}

function main() ~> I32 { 0 }
",
    );
    let found: Vec<((u32, u32), String)> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .filter(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str) == Some("E0073"))
        .map(|diagnostic| {
            (
                analyzed.labels(diagnostic).0,
                diagnostic
                    .primary_label()
                    .unwrap()
                    .message()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ((2, 5), "registered in a function body".to_owned()),
            ((6, 5), "registered in a function body".to_owned()),
            ((10, 14), "registered in a `comptime` expression".to_owned()),
            ((11, 22), "registered in a `comptime` expression".to_owned()),
            ((19, 10), "registered inside another expression".to_owned()),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_block_registers_in_its_transaction_and_hooks_run_for_later_classes() {
    let analyzed = Analyzed::new(
        "function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { 7 } }`);
}

comptime {
    on_class_complete(add_tag)
}

class Point {
    x: I32;
}

function main() ~> I32 {
    Point::tag()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(7));
    let module = analyzed.db.ast().modules().next().unwrap();
    let table = analyzed.db.hook_table(module).unwrap();
    assert_eq!(table.len(), 1);
    assert_eq!(table[0].handler(), analyzed.function("add_tag"));
    assert_eq!(table[0].init(), None);
    assert_eq!(
        analyzed.runs(),
        [("Point::hook@6:5".to_owned(), "committed")]
    );
    assert_eq!(analyzed.unit_names(), ["comptime@5:1", "Point::hook@6:5"]);
}

#[test]
fn a_failed_block_registers_nothing() {
    let analyzed = Analyzed::new(
        "function add_tag(T: Type) ~> Unit { }

comptime {
    on_class_complete(add_tag);
    read_env(`{ PORT }`);
}

class Point {
    x: I32;
}

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0045"]);
    let module = analyzed.db.ast().modules().next().unwrap();
    assert_eq!(analyzed.db.hook_table(module).unwrap(), []);
    assert_eq!(analyzed.runs(), []);
}

#[test]
fn every_declared_class_raises_its_event_after_its_last_member() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(first);
    on_class_complete(second);
}

function first(T: Type) ~> Unit {
    inject(`{ a: I32; }`);
}

function second(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}

class Empty { }

class Point {
    x: I32;
    comptime {
        inject(`{ y: I32; }`);
    }
}

function Make() ~> Type {
    class { z: I32; }
}

function main() ~> I32 {
    comptime field_count(Make());
    Point::fields()
}
",
    );
    analyzed.assert_builds();
    // `second` sees what the walk left and the injection of `first`: `x`, `y` and `a`.
    assert_eq!(analyzed.main(), Value::I32(3));
    // No event for the anonymous class.
    assert_eq!(
        analyzed.runs(),
        [
            ("Empty::hook@2:5".to_owned(), "committed"),
            ("Empty::hook@3:5".to_owned(), "committed"),
            ("Point::hook@2:5".to_owned(), "committed"),
            ("Point::hook@3:5".to_owned(), "committed"),
        ]
    );
    // The hooks inject at the end of the class, in run order.
    let ast = analyzed.db.program().unwrap();
    let names: Vec<String> = ast
        .class(analyzed.class("Point"))
        .unwrap()
        .members()
        .iter()
        .map(|&member| match member {
            MemberId::Field(field) => ast.field(field).unwrap().name().unwrap().text().to_owned(),
            MemberId::Function(function) => ast
                .function(function)
                .unwrap()
                .name()
                .unwrap()
                .text()
                .to_owned(),
            MemberId::ComptimeBlock(_) => "comptime".to_owned(),
        })
        .collect();
    assert_eq!(names, ["x", "comptime", "y", "a", "fields"]);
    // The hook units are ordered at the class's closing `}`, by registration.
    assert_eq!(
        analyzed.unit_names(),
        [
            "Empty::hook@2:5",
            "Empty::hook@3:5",
            "comptime@18:5",
            "Point::hook@2:5",
            "Point::hook@3:5",
            "comptime@28:5",
        ]
    );
}

#[test]
fn a_class_that_a_block_injects_raises_its_event_when_the_block_commits() {
    let analyzed = Analyzed::new(
        "comptime {
    on_class_complete(add_tag);
    inject(`{ class Made { a: I32; } }`);
}

comptime {
    inject(`{ class Gone { b: I32; } }`);
    read_env(`{ PORT }`);
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { $(field_count(T)) } }`);
}

function main() ~> I32 {
    Made::tag()
}
",
    );
    assert_eq!(analyzed.codes(), ["E0045"], "{}", analyzed.rendered());
    // The block's own registration applies to the class it injects; the rolled-back block's
    // class raises nothing.
    assert_eq!(
        analyzed.runs(),
        [("Made::hook@2:5".to_owned(), "committed")]
    );
    let made = analyzed.class("Made");
    let tag = analyzed
        .db
        .program()
        .unwrap()
        .class(made)
        .unwrap()
        .members()
        .last()
        .copied()
        .unwrap();
    let Some(Provenance::Injected { origin, .. }) = analyzed.db.program().unwrap().provenance(tag)
    else {
        panic!("injected provenance expected");
    };
    assert!(matches!(origin, Origin::Hook { class, .. } if *class == made));
    // The hook unit follows the injecting block's unit.
    assert_eq!(
        analyzed.unit_names(),
        ["comptime@1:1", "Made::hook@2:5", "comptime@6:1"]
    );
}

/// The decision's example "Future events only", with `main` filled in by the test.
fn future_events(main: &str) -> String {
    format!(
        "function add_fields(T: Type) ~> Unit {{
    inject(`{{ function fields() ~> I32 {{ $(field_count(T)) }} }}`);
}}

class Before {{
    a: I32;
}}

comptime {{
    on_class_complete(add_fields);
}}

class After {{
    a: I32;
    b: I32;
}}

function main() ~> I32 {{
    {main}
}}
"
    )
}

#[test]
fn a_registration_applies_to_future_events_only() {
    let analyzed = Analyzed::new(&future_events("After::fields()"));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
    assert_eq!(
        analyzed.runs(),
        [("After::hook@10:5".to_owned(), "committed")]
    );

    let analyzed = Analyzed::new(&future_events("Before::fields()"));
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0059"));
    assert_eq!(
        diagnostic.message(),
        "no static function `fields` in class `Before`"
    );
    assert_eq!(
        analyzed.all_labels(diagnostic),
        [
            (
                (19, 13),
                "fields".to_owned(),
                "not a static function of `Before`".to_owned()
            ),
            (
                (10, 23),
                "add_fields".to_owned(),
                "registered after `Before` was complete".to_owned()
            ),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "hooks apply only to classes completed after their registration: `Before` was \
             complete before `add_fields` was registered"
        ]
    );
    assert_eq!(diagnostic.help(), ["register it in `init`"]);
}

#[test]
fn a_late_registration_of_an_injected_handler_gets_no_help() {
    // An `init` cannot name a handler that a block injected (owner R5.R12).
    let analyzed = Analyzed::new(
        "comptime {
    inject(`{ function add_fields(T: Type) ~> Unit {
        inject(`{ function fields() ~> I32 { 1 } }`);
    } }`);
}

class Before {
    a: I32;
}

comptime {
    on_class_complete(add_fields);
}

class After {
    a: I32;
}

function main() ~> I32 {
    Before::fields()
}
",
    );
    let diagnostic = analyzed.with_code("E0059");
    assert_eq!(diagnostic.notes().len(), 1, "{}", analyzed.rendered());
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn a_class_is_incomplete_until_its_event() {
    // Before `P`'s event, its field count is "so far", also without blocks and hooks.
    let text = |block_first: bool| {
        let block = "comptime {\n    FieldType(P, 4);\n}\n";
        let class = "class P {\n    a: I32;\n}\n";
        let (first, second) = if block_first {
            (block, class)
        } else {
            (class, block)
        };
        format!("{first}{second}function main() ~> I32 {{ 0 }}\n")
    };
    let analyzed = Analyzed::new(&text(true));
    assert_eq!(
        analyzed.single().message(),
        "field index 4 is out of range for `P`, which has 1 field so far"
    );
    let analyzed = Analyzed::new(&text(false));
    assert_eq!(
        analyzed.single().message(),
        "field index 4 is out of range for `P`, which has 1 field"
    );
}

/// Registrations of two handlers that each read the class's field count into a static
/// function, in the order given.
fn ordered(first: &str, second: &str) -> String {
    format!(
        "init {{
    on_class_complete({first});
    on_class_complete({second});
}}

function add_tag(T: Type) ~> Unit {{
    inject(`{{ tag: I32; }}`);
}}

function add_fields(T: Type) ~> Unit {{
    inject(`{{ function fields() ~> I32 {{ $(field_count(T)) }} }}`);
}}

class Point {{
    x: I32;
    y: I32;
}}

function main() ~> I32 {{
    Point::fields()
}}
"
    )
}

#[test]
fn hooks_run_in_registration_order_and_see_earlier_injections() {
    let analyzed = Analyzed::new(&ordered("add_tag", "add_fields"));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(3));
    let analyzed = Analyzed::new(&ordered("add_fields", "add_tag"));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
}

/// A handler that calls a chain of five functions, registered for `classes`.
fn chain(classes: &str) -> String {
    format!(
        "init {{
    on_class_complete(count);
}}

function c1() ~> Unit {{ c2(); }}
function c2() ~> Unit {{ c3(); }}
function c3() ~> Unit {{ c4(); }}
function c4() ~> Unit {{ c5(); }}
function c5() ~> Unit {{ }}

function count(T: Type) ~> Unit {{
    c1();
}}

{classes}
function main() ~> I32 {{ 0 }}
"
    )
}

#[test]
fn each_hook_run_has_fresh_budgets() {
    let with_steps = |classes: &str, max_steps| {
        Analyzed::with_policy(
            &chain(classes),
            ExecutionPolicy {
                max_steps,
                ..ExecutionPolicy::default()
            },
        )
    };
    // The fewest steps with which one run succeeds.
    let steps = (1..1000)
        .find(|&steps| with_steps("class A { }\n", steps).codes().is_empty())
        .unwrap();
    assert_eq!(with_steps("class A { }\n", steps - 1).codes(), ["E0042"]);
    // Three runs with that budget each succeed.
    let analyzed = with_steps("class A { }\nclass B { }\nclass C { }\n", steps);
    analyzed.assert_builds();
    assert_eq!(analyzed.runs().len(), 3);
}

#[test]
fn a_hook_run_fails_with_e0043_and_the_hook_labels_and_the_later_runs_still_run() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(spin);
    on_class_complete(add_tag);
}

function spin(T: Type) ~> Unit {
    spin(T);
}

function add_tag(T: Type) ~> Unit {
    inject(`{ function tag() ~> I32 { 5 } }`);
}

class A {
    x: I32;
}

function main() ~> I32 {
    A::tag()
}
",
    );
    assert_eq!(analyzed.codes(), ["E0043"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.runs(),
        [
            ("A::hook@2:5".to_owned(), "rolled back"),
            ("A::hook@3:5".to_owned(), "committed"),
        ]
    );
    // The class is complete, with the later run's injection.
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("this class is complete here; the hook `spin` runs for it")
    );
}

#[test]
fn a_hook_run_counts_as_one_level_of_nesting() {
    // As for a block (`blocks.rs`): `f0` evaluates `comptime f1()`, which evaluates `comptime 1`:
    // two levels. From the hook run, the chain has three levels.
    let text = "init {
    on_class_complete(nested);
}

function f0() ~> I32 {
    comptime f1()
}

function f1() ~> I32 {
    comptime 1
}

function nested(T: Type) ~> Unit {
    f0();
}

class A { }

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
    assert_eq!(analyzed.runs(), [("A::hook@2:5".to_owned(), "committed")]);
    let analyzed = limit(2);
    assert_eq!(analyzed.codes(), ["E0044"], "{}", analyzed.rendered());
    assert_eq!(analyzed.runs(), [("A::hook@2:5".to_owned(), "rolled back")]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_denied_capability_in_a_hook_run_has_the_hook_labels() {
    let text = "init {
    on_class_complete(add_port);
}

function add_port(T: Type) ~> Unit {
    inject(`{ function port() ~> I32 { $(read_env(`{ PORT }`)) } }`);
}

class Server {
    x: I32;
}

function main() ~> I32 {
    0
}
";
    let analyzed = Analyzed::new(text);
    assert_eq!(analyzed.codes(), ["E0045"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.runs(),
        [("Server::hook@2:5".to_owned(), "rolled back")]
    );
}

#[test]
fn a_mismatching_handler_is_reported_once_and_its_runs_are_not_performed() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(wrong);
}

function wrong(T: Type) ~> I32 {
    0
}

class A { }
class B { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0074"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.single().message(),
        "function `wrong` cannot be a hook handler: its signature is `(T: Type) ~> I32`, not \
         `(T: Type) ~> Unit`"
    );
    assert_eq!(
        analyzed.runs(),
        [
            ("(not built)".to_owned(), "not performed"),
            ("(not built)".to_owned(), "not performed"),
        ]
    );
}

#[test]
fn a_hook_whose_handler_has_errors_keeps_them_with_the_order_hint() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(h);
}

function h(T: Type) ~> Unit {
    later();
}

class Point {
    x: I32;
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
        (2, 23),
        "h".to_owned(),
        "needed when this hook runs for `Point`".to_owned()
    )));
    assert_eq!(diagnostic.help(), ["move that block before `Point`"]);
    // The run failed without a diagnostic of its own.
    let outcomes = analyzed.db.hook_outcomes().unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].diagnostics(), []);
    assert_eq!(outcomes[0].kept_diagnostics().len(), 1);
}

#[test]
fn a_hook_injects_class_members_only_and_self_is_the_class() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(nested);
    on_class_complete(twice);
    on_class_complete(same);
}

function nested(T: Type) ~> Unit {
    inject(`{ class Inner { } }`);
}

function twice(T: Type) ~> Unit {
    inject(`{ function Me() ~> Type { Self } }`);
    inject(`{ function Me() ~> Type { Self } }`);
}

function same(T: Type) ~> Unit {
    inject(`{ function Me() ~> Type { Self } }`);
}

class Point {
    x: I32;
}

function main() ~> I32 {
    comptime field_count(Point::Me())
}
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0023", "E0004"],
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        analyzed.runs(),
        [
            ("Point::hook@2:5".to_owned(), "rolled back"),
            ("Point::hook@3:5".to_owned(), "rolled back"),
            ("Point::hook@4:5".to_owned(), "committed"),
        ]
    );
    let duplicate = analyzed.with_code("E0004");
    let labels = analyzed.all_labels(duplicate);
    assert_eq!(labels[0].0, (20, 7), "{}", analyzed.rendered());
    assert_eq!(
        labels[0].2,
        "this class is complete here; the hook `twice` runs for it"
    );
    assert_eq!(
        labels[1],
        ((3, 23), "twice".to_owned(), "registered here".to_owned())
    );
    assert!(labels.iter().any(|label| label.2 == "first injected here"));
    assert!(labels.iter().any(|label| label.2 == "injected again here"));
}

#[test]
fn self_in_hook_injected_code_is_the_class() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(same);
}

function same(T: Type) ~> Unit {
    inject(`{ function Me() ~> Type { Self } }`);
}

class Point {
    x: I32;
    y: I32;
}

function main() ~> I32 {
    comptime field_count(Point::Me())
}
",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
}

#[test]
fn the_same_tokens_injected_into_several_classes_are_labeled_per_class() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(add_bad);
}

function add_bad(T: Type) ~> Unit {
    inject(`{ function bad() ~> I32 { missing() } }`);
}

class A { }
class B { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0005", "E0005"],
        "{}",
        analyzed.rendered()
    );
    let labels: Vec<String> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .flat_map(|diagnostic| diagnostic.secondary_labels().iter())
        .map(|label| label.message().to_owned())
        .filter(|message| message.starts_with("injected by this hook"))
        .collect();
    assert_eq!(
        labels,
        [
            "injected by this hook into `A`",
            "injected by this hook into `B`"
        ]
    );
}

/// `src/derive.bs` of the reference program (decision 0026, Examples).
const DERIVE: &str = "export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
";

#[test]
fn the_reference_program_runs_the_hooks_of_another_module() {
    let projected = Projected::new(&[
        (
            "main",
            "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::fields()\n}\n",
        ),
        ("derive", DERIVE),
        (
            "shapes",
            "import derive::add_fields;
import derive::add_tag;

init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
}

export class Point {
    x: I32;
    y: I32;
}
",
        ),
    ]);
    assert_eq!(
        projected.codes(),
        Vec::<&str>::new(),
        "{}",
        projected.rendered()
    );
    assert_eq!(
        runs(&projected.db),
        [
            ("shapes::Point::hook@5:5".to_owned(), "committed"),
            ("shapes::Point::hook@6:5".to_owned(), "committed"),
        ]
    );
    let main = projected.function("main", "main");
    assert_eq!(
        projected.db.interpret(main).unwrap().unwrap(),
        Value::I32(3)
    );
    assert!(matches!(projected.db.bir().unwrap(), CheckedBir::Built(_)));
}

#[test]
fn a_failed_hook_run_reports_in_two_files() {
    // The decision's example "A failed hook run", with a later run that still runs.
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("derive", DERIVE),
        (
            "shapes",
            "import derive::add_tag;
import derive::add_fields;
init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
}

export class Point {
    tag: I32;
}
",
        ),
    ]);
    assert_eq!(projected.codes(), ["E0004"], "{}", projected.rendered());
    insta::assert_snapshot!(projected.rendered());
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(
        diagnostic.message(),
        "field `tag` is declared more than once"
    );
    let label = diagnostic.primary_label().unwrap();
    assert_eq!(
        projected.at(label.span()),
        ("src/shapes.bs".to_owned(), 8, 14)
    );
    assert_eq!(
        label.message(),
        Some("this class is complete here; the hook `derive::add_tag` runs for it")
    );
    let secondary: Vec<((String, u32, u32), String)> = diagnostic
        .secondary_labels()
        .iter()
        .map(|label| (projected.at(label.span()), label.message().to_owned()))
        .collect();
    assert_eq!(
        secondary,
        [
            (
                ("src/shapes.bs".to_owned(), 4, 23),
                "registered here".to_owned()
            ),
            (
                ("src/derive.bs".to_owned(), 2, 15),
                "injected again here".to_owned()
            ),
            (
                ("src/shapes.bs".to_owned(), 9, 5),
                "first declared here".to_owned()
            ),
            (
                ("src/derive.bs".to_owned(), 2, 5),
                "injected here".to_owned()
            ),
        ]
    );
    assert_eq!(
        runs(&projected.db),
        [
            ("shapes::Point::hook@4:5".to_owned(), "rolled back"),
            ("shapes::Point::hook@5:5".to_owned(), "committed"),
        ]
    );
}

#[test]
fn a_cycle_through_a_hook_run_names_the_hook_unit() {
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
            "import a::add;

init {
    on_class_complete(add);
}

export function two() ~> I32 { 2 }

class Q {
    x: I32;
}
",
        ),
    ]);
    assert_eq!(projected.codes(), ["E0041"], "{}", projected.rendered());
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(
        diagnostic.notes(),
        ["cycle: a::comptime@6:1 → module b → b::Q::hook@4:5 → module a"]
    );
    // The run that closed the cycle failed without a diagnostic of its own.
    let outcomes: Vec<HookOutcome> = projected.db.hook_outcomes().unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].diagnostics(), []);
    assert!(matches!(
        outcomes[0].result(),
        HookResult::RolledBack { .. }
    ));
}

/// `src/derive.bs` of the decision's example "A name of the handler's module", with `helper`
/// exported or not.
fn names(exported: bool) -> Projected {
    let export = if exported { "export " } else { "" };
    let derive = format!(
        "{export}function helper() ~> I32 {{
    1
}}

export function add_one(T: Type) ~> Unit {{
    inject(`{{ function one() ~> I32 {{ helper() }} }}`);
}}
"
    );
    Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        ("derive", &derive),
        (
            "shapes",
            "import derive::add_one;

init {
    on_class_complete(add_one);
}

export class Point {
    x: I32;
}
",
        ),
    ])
}

#[test]
fn a_name_in_hook_injected_code_is_resolved_where_it_is_inserted() {
    let projected = names(false);
    assert_eq!(projected.codes(), ["E0005"], "{}", projected.rendered());
    insta::assert_snapshot!(projected.rendered());
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected");
    };
    assert_eq!(
        projected.at(diagnostic.primary_label().unwrap().span()),
        ("src/derive.bs".to_owned(), 6, 39)
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "these tokens come from module `derive`; injected code is resolved in module \
             `shapes`, where it is inserted"
        ]
    );
    // A marker at the literal's top level could bind the non-exported `helper` (decision 0035
    // §11, §15 point 3).
    assert_eq!(
        diagnostic.help(),
        ["bind it where the literal is written: `#helper`"]
    );
    let labels: Vec<((String, u32, u32), String)> = diagnostic
        .secondary_labels()
        .iter()
        .map(|label| (projected.at(label.span()), label.message().to_owned()))
        .collect();
    assert!(labels.contains(&(
        ("src/derive.bs".to_owned(), 6, 5),
        "injected here".to_owned()
    )));
    assert!(labels.contains(&(
        ("src/shapes.bs".to_owned(), 4, 23),
        "injected by this hook into `Point`".to_owned()
    )));

    let projected = names(true);
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected:\n{}", projected.rendered());
    };
    assert_eq!(
        diagnostic.help(),
        ["bind it where the literal is written: `#helper`"]
    );
}

#[test]
fn a_name_that_the_literal_module_cannot_bind_gets_no_help() {
    let projected = Projected::new(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "derive",
            "export function add_one(T: Type) ~> Unit {
    inject(`{ function one() ~> I32 { helper() } }`);
}
",
        ),
        (
            "shapes",
            "import derive::add_one;

init {
    on_class_complete(add_one);
}

export class Point {
    x: I32;
}
",
        ),
    ]);
    let [diagnostic] = projected.db.diagnostics().unwrap() else {
        panic!("one diagnostic expected:\n{}", projected.rendered());
    };
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(diagnostic.notes().len(), 1, "{}", projected.rendered());
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn a_registration_in_a_block_takes_one_argument() {
    let analyzed = Analyzed::new(
        "function add_tag(T: Type) ~> Unit { }

comptime {
    on_class_complete(add_tag, add_tag);
}

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0010"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.single().message(),
        "intrinsic `on_class_complete` takes 1 argument but 2 arguments were supplied"
    );
    // The block is not performed and registers nothing.
    let module = analyzed.db.ast().modules().next().unwrap();
    assert_eq!(analyzed.db.hook_table(module).unwrap(), []);
}

#[test]
fn a_registration_of_a_block_names_the_block() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(first);
}

function first(T: Type) ~> Unit { }
function second(T: Type) ~> Unit { }

comptime {
    on_class_complete(second);
}

class P { }

function main() ~> I32 { 0 }
",
    );
    analyzed.assert_builds();
    let module = analyzed.db.ast().modules().next().unwrap();
    let table = analyzed.db.hook_table(module).unwrap();
    let (block, _) = analyzed.db.ast().comptime_blocks(module).next().unwrap();
    let registrants: Vec<_> = table
        .iter()
        .map(|registration| (registration.init().is_some(), registration.block()))
        .collect();
    assert_eq!(registrants, [(true, None), (false, Some(block))]);
    let ids: Vec<usize> = table
        .iter()
        .map(|registration| registration.id().index())
        .collect();
    assert_eq!(ids, [0, 1]);
    let outcomes = analyzed.db.hook_outcomes().unwrap();
    let registrations: Vec<usize> = outcomes
        .iter()
        .map(|outcome| outcome.registration().unwrap().index())
        .collect();
    assert_eq!(registrations, [0, 1]);
    assert!(
        outcomes
            .iter()
            .all(|outcome| outcome.class() == analyzed.class("P"))
    );
}

#[test]
fn a_hook_whose_handler_has_errors_fails_without_a_diagnostic_of_its_own() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(h);
}

function broken(x: Missing) ~> Unit { }

function h(T: Type) ~> Unit {
    broken(1);
}

class Point { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0006"], "{}", analyzed.rendered());
    let outcomes = analyzed.db.hook_outcomes().unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].diagnostics(), []);
    // The handler's BIR has errors, so the run fails through `HasErrors` (decision 0026, §16):
    // the `E0006` is reported once, where it is, and the run rolls back.
    assert_eq!(
        outcomes[0].result(),
        &HookResult::RolledBack {
            failure: backseat_sema::BlockFailure::Failed
        }
    );
    assert!(outcomes[0].unit().is_some());
}

/// The handler of the example "A hook handler" of decision 0029-parameter-dependent-paths, with
/// the statement `T::register();` before the injection.
const DEPENDENT_DERIVE: &str = "export function add_tag(T: Type) ~> Unit {
    T::register();
    inject(T::tokens());
}
";

#[test]
fn a_hook_handler_with_a_dependent_path_fails_once_per_class_whose_lookup_fails_a_check() {
    // Decision 0029-parameter-dependent-paths, §9, §11, example "A hook handler": `Point` and
    // `Line` return `I32` from `tokens`, so their runs fail with one `E0012` (mismatched types)
    // each and roll back; `Circle`'s run injects its tokens.
    let projected = Projected::new(&[
        (
            "main",
            "import shapes::Circle;\n\nfunction main() ~> I32 {\n    Circle::tag()\n}\n",
        ),
        ("derive", DEPENDENT_DERIVE),
        (
            "shapes",
            "import derive::add_tag;

init {
    on_class_complete(add_tag);
}

export class Point {
    function tokens() ~> I32 { 0 }
    function register() ~> Unit { }
}

export class Line {
    function tokens() ~> I32 { 1 }
    function register() ~> Unit { }
}

export class Circle {
    function tokens() ~> TokenSequence { `{ function tag() ~> I32 { 2 } }` }
    function register() ~> Unit { }
}
",
        ),
    ]);
    assert_eq!(
        projected.codes(),
        ["E0012", "E0012"],
        "{}",
        projected.rendered()
    );
    insta::assert_snapshot!(projected.rendered());
    let diagnostics = projected.db.diagnostics().unwrap();
    let labels = |diagnostic: &Diagnostic| -> Vec<((String, u32, u32), String)> {
        let primary = diagnostic.primary_label().unwrap();
        std::iter::once((
            projected.at(primary.span()),
            primary.message().unwrap_or_default().to_owned(),
        ))
        .chain(
            diagnostic
                .secondary_labels()
                .iter()
                .map(|label| (projected.at(label.span()), label.message().to_owned())),
        )
        .collect()
    };
    for (diagnostic, (line, class)) in diagnostics.iter().zip([(7, "Point"), (12, "Line")]) {
        assert_eq!(
            diagnostic.message(),
            "mismatched types: expected `TokenSequence`, found `I32`"
        );
        assert_eq!(
            labels(diagnostic),
            [
                (
                    ("src/shapes.bs".to_owned(), line, 14),
                    "this class is complete here; the hook `derive::add_tag` runs for it"
                        .to_owned()
                ),
                (
                    ("src/shapes.bs".to_owned(), 4, 23),
                    "registered here".to_owned()
                ),
                (
                    ("src/derive.bs".to_owned(), 3, 12),
                    "expected `TokenSequence`".to_owned()
                ),
                (
                    ("src/derive.bs".to_owned(), 3, 12),
                    format!("`T::tokens()` returns `I32` here (`T` is `shapes::{class}`)")
                ),
            ]
        );
    }
    assert_eq!(
        runs(&projected.db),
        [
            ("shapes::Point::hook@4:5".to_owned(), "rolled back"),
            ("shapes::Line::hook@4:5".to_owned(), "rolled back"),
            ("shapes::Circle::hook@4:5".to_owned(), "committed"),
        ]
    );
    let main = projected.function("main", "main");
    assert_eq!(
        projected.db.interpret(main).unwrap().unwrap(),
        Value::I32(2)
    );
}

#[test]
fn a_hook_handler_with_a_dependent_path_calls_a_static_function_of_each_class() {
    // `T::register();` is a statement, so nothing is checked for its value; the run of each
    // class looks up its own `register` and `tokens` and injects (decision
    // 0029-parameter-dependent-paths, §5).
    let projected = Projected::new(&[
        (
            "main",
            "import shapes::Point;\n\nfunction main() ~> I32 {\n    Point::tag()\n}\n",
        ),
        ("derive", DEPENDENT_DERIVE),
        (
            "shapes",
            "import derive::add_tag;

init {
    on_class_complete(add_tag);
}

export class Point {
    function tokens() ~> TokenSequence { `{ function tag() ~> I32 { 5 } }` }
    function register() ~> Unit { }
}
",
        ),
    ]);
    assert_eq!(
        projected.codes(),
        Vec::<&str>::new(),
        "{}",
        projected.rendered()
    );
    assert_eq!(
        runs(&projected.db),
        [("shapes::Point::hook@4:5".to_owned(), "committed")]
    );
    let main = projected.function("main", "main");
    assert_eq!(
        projected.db.interpret(main).unwrap().unwrap(),
        Value::I32(5)
    );
}
