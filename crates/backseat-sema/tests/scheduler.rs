//! Tests of the scheduler (decision 0025-modules-imports-and-the-scheduler,
//! §10 and §14–§15): the fixed construction order, construction on demand,
//! requests and non-requests, nested construction with its own transactions
//! and the nesting limit, cross-module cycles, cancellation during a nested
//! construction, and qualified unit and created-type names. Projects are
//! built in memory from the texts of their modules.
#![cfg(test)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::rc::Rc;

use backseat_ast::ModuleId;
use backseat_base::{ModulePath, SourceMap, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_interpreter::TypeHandle;
use backseat_sema::{
    BlockFailure, BlockResult, Canceled, CancellationFlag, Capability, Database, Definition,
    Environment, ExecutionPolicy, Project, ProjectModule, Value,
};

/// A project built in memory, with its database.
struct Analyzed {
    /// The source map that holds the modules.
    sources: SourceMap,
    /// The database whose input is the project.
    db: Database,
}

impl Analyzed {
    /// A project `demo` with the modules `modules`, each a module path
    /// written as `a::b` and its text, added in module-path order as the
    /// driver adds them.
    fn new(modules: &[(&str, &str)]) -> Self {
        let mut sources = SourceMap::new();
        let mut modules: Vec<(ModulePath, &str)> = modules
            .iter()
            .map(|&(path, text)| (ModulePath::new(path.split("::")), text))
            .collect();
        modules.sort();
        let mut parses = Vec::new();
        for (path, text) in &modules {
            let name = format!("src/{}.bs", path.segments().join("/"));
            let file = sources.add(name, *text).unwrap();
            let parse = backseat_syntax::parse(file, text).unwrap();
            assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
            parses.push((path.clone(), parse));
        }
        let ast =
            backseat_ast::lower_project(parses.iter().map(|(path, parse)| (path.clone(), parse)))
                .unwrap();
        let mut project = Project::new(ast);
        for ((path, text), (_, parse)) in modules.iter().zip(&parses) {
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

    /// The diagnostics of the project.
    fn diagnostics(&self) -> &[Diagnostic] {
        self.db.diagnostics().unwrap()
    }

    /// The codes of the diagnostics.
    fn codes(&self) -> Vec<&str> {
        self.diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
            .collect()
    }

    /// The only diagnostic; fails if there is not exactly one.
    fn single(&self) -> &Diagnostic {
        let [diagnostic] = self.diagnostics() else {
            panic!("expected one diagnostic:\n{}", self.rendered());
        };
        diagnostic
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

    /// The position and message of the primary label of `diagnostic`, then
    /// those of its secondary labels.
    fn labels(&self, diagnostic: &Diagnostic) -> Vec<(String, u32, u32, String)> {
        let primary = diagnostic.primary_label().unwrap();
        std::iter::once((primary.span(), primary.message().unwrap_or_default()))
            .chain(
                diagnostic
                    .secondary_labels()
                    .iter()
                    .map(|label| (label.span(), label.message())),
            )
            .map(|(span, message)| {
                let (file, line, column) = self.at(span);
                (file, line, column, message.to_owned())
            })
            .collect()
    }

    /// The names of the units of the blocks, in the order in which the
    /// blocks finished, with their results.
    fn finished(&self) -> Vec<(String, BlockResult)> {
        self.db
            .block_outcomes()
            .unwrap()
            .iter()
            .map(|outcome| {
                let name = outcome
                    .unit()
                    .map_or_else(|| "?".to_owned(), |unit| unit.name().to_owned());
                (name, outcome.result().clone())
            })
            .collect()
    }

    /// The names of the units of the blocks, in the order in which the
    /// blocks finished.
    fn finished_names(&self) -> Vec<String> {
        self.finished().into_iter().map(|(name, _)| name).collect()
    }

    /// The module with the path `path`, written as `a::b`.
    fn module(&self, path: &str) -> ModuleId {
        let path = ModulePath::new(path.split("::"));
        let ast = self.db.ast();
        ast.modules()
            .find(|&module| ast.module_path(module) == Some(&path))
            .unwrap()
    }

    /// Whether the module `module` declares a function named `name` in the
    /// constructed program.
    fn declares(&self, module: &str, name: &str) -> bool {
        matches!(
            self.db.lookup_in(self.module(module), name).unwrap(),
            Some(Definition::Function(_))
        )
    }

    /// The names of the evaluation units, in the fixed order.
    fn units(&self) -> Vec<String> {
        self.db
            .evaluation_units()
            .unwrap()
            .iter()
            .map(|unit| unit.name().to_owned())
            .collect()
    }

    /// The printed names of the types that anonymous class expressions
    /// created.
    fn created_types(&self) -> Vec<String> {
        (0..64)
            .filter_map(|index| self.db.type_name(TypeHandle::new(index)))
            .filter(|name| name.contains("class@"))
            .collect()
    }

    /// The result of running the entry point with the interpreter.
    fn run_main(&self) -> Value {
        let main = self.db.entry_function().unwrap().unwrap();
        self.db.interpret(main).unwrap().unwrap()
    }

    /// The diagnostics, rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.diagnostics(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }
}

/// The trivial entry module.
const MAIN: (&str, &str) = ("main", "function main() ~> I32 {\n    0\n}\n");

/// The result of a block that failed and rolled back without injecting.
const FAILED: BlockResult = BlockResult::RolledBack {
    detached: Vec::new(),
    failure: BlockFailure::Failed,
};

/// A module whose only block calls a function of its own.
const PLAIN: &str = "function local() ~> I32 {\n    0\n}\n\ncomptime {\n    local();\n}\n";

/// A pinned label: file, line, column and message.
fn label(file: &str, line: u32, column: u32, message: &str) -> (String, u32, u32, String) {
    (file.to_owned(), line, column, message.to_owned())
}

/// The owned strings of `names`.
fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn modules_are_constructed_in_module_path_order_and_on_demand() {
    // `a` requests `c` (its block calls `three`), so `c` is constructed
    // inside that request and skipped when its turn comes; `d`, which no
    // module imports, is constructed too. Every block runs once.
    let analyzed = Analyzed::new(&[
        MAIN,
        ("a", "import c::three;\n\ncomptime {\n    three();\n}\n"),
        ("b", PLAIN),
        (
            "c",
            "export function three() ~> I32 {\n    3\n}\n\ncomptime {\n    three();\n}\n",
        ),
        ("d", PLAIN),
    ]);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        analyzed.finished(),
        [
            ("c::comptime@5:1".to_owned(), BlockResult::Committed),
            ("a::comptime@3:1".to_owned(), BlockResult::Committed),
            ("b::comptime@5:1".to_owned(), BlockResult::Committed),
            ("d::comptime@5:1".to_owned(), BlockResult::Committed),
        ]
    );
    // The units are listed in the fixed order, module path then position,
    // not in the order in which the blocks ran.
    assert_eq!(
        analyzed.units(),
        [
            "a::comptime@3:1",
            "b::comptime@5:1",
            "c::comptime@5:1",
            "d::comptime@5:1"
        ]
    );
}

/// The module `b` of [`requests_by_example`]: a class with a block that
/// injects a static function, two functions and a block of its own.
const REQUESTED: &str = "export class Point {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { 1 } }`);
    }
}

export function count() ~> I32 {
    1
}

export function Make() ~> Type {
    I32
}
";

#[test]
fn requests_by_example() {
    // The table of decision 0025, §15: each row is written in `a`, followed
    // by a block of `a`. A request constructs `b` before `a`'s walk reaches
    // its last block; otherwise `b` is constructed after `a`.
    let rows = [
        ("import b::Point;\nimport b::count;\n", false),
        ("class Holder {\n    p: b::Point;\n}\n", false),
        ("comptime {\n    same_type(b::Point, I32);\n}\n", false),
        ("comptime {\n    b::count();\n}\n", true),
        ("comptime {\n    field_count(b::Point);\n}\n", true),
        ("comptime {\n    b::Point::seen();\n}\n", true),
        ("class Holder {\n    q: b::Make();\n}\n", true),
        ("function f() ~> I32 {\n    b::count()\n}\n", false),
    ];
    for (row, request) in rows {
        let a = format!(
            "{row}\nfunction marker() ~> I32 {{\n    0\n}}\n\ncomptime {{\n    marker();\n}}\n"
        );
        let analyzed = Analyzed::new(&[MAIN, ("a", &a), ("b", REQUESTED)]);
        assert_eq!(
            analyzed.codes(),
            Vec::<&str>::new(),
            "{row}{}",
            analyzed.rendered()
        );
        let names = analyzed.finished_names();
        assert_eq!(
            names.first().unwrap().starts_with("b::"),
            request,
            "{row}{names:?}"
        );
        assert_eq!(
            names.last().unwrap().starts_with("b::"),
            !request,
            "{row}{names:?}"
        );
    }
}

#[test]
fn a_rollback_of_the_requester_keeps_the_requested_module_finalized() {
    // `b` is constructed inside the check of `a`'s block, in its own
    // transaction; `a`'s block then fails and rolls back, which does not
    // undo what `b`'s block committed.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::two;\n\nfunction recurse() ~> I32 {\n    recurse()\n}\n\n\
             comptime {\n    two();\n    recurse();\n}\n",
        ),
        (
            "b",
            "export function two() ~> I32 {\n    2\n}\n\n\
             comptime {\n    inject(`{ function three() ~> I32 { 3 } }`);\n}\n",
        ),
    ]);
    assert_eq!(analyzed.codes(), ["E0043"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.finished(),
        [
            ("b::comptime@5:1".to_owned(), BlockResult::Committed),
            ("a::comptime@7:1".to_owned(), FAILED),
        ]
    );
    assert!(analyzed.declares("b", "three"));
    assert!(!analyzed.db.ast().in_transaction());
}

#[test]
fn a_failed_block_of_the_requested_module_counts_as_finished() {
    // `b`'s first block fails; `b` still becomes Finalized, and the request
    // of `a`'s block is served with what `b` has.
    let analyzed = Analyzed::new(&[
        MAIN,
        ("a", "import b::two;\n\ncomptime {\n    two();\n}\n"),
        (
            "b",
            "export function two() ~> I32 {\n    2\n}\n\n\
             function recurse() ~> I32 {\n    recurse()\n}\n\n\
             comptime {\n    recurse();\n}\n\n\
             comptime {\n    inject(`{ function three() ~> I32 { 3 } }`);\n}\n",
        ),
    ]);
    assert_eq!(analyzed.codes(), ["E0043"], "{}", analyzed.rendered());
    assert_eq!(
        analyzed.finished(),
        [
            ("b::comptime@9:1".to_owned(), FAILED),
            ("b::comptime@13:1".to_owned(), BlockResult::Committed),
            ("a::comptime@3:1".to_owned(), BlockResult::Committed),
        ]
    );
    assert!(analyzed.declares("b", "three"));
}

/// A project whose block in `a` requests `b`, whose block calls `f`, which
/// evaluates `comptime g()`, which evaluates `comptime 1`.
const NESTED: [(&str, &str); 3] = [
    MAIN,
    ("a", "import b::two;\n\ncomptime {\n    two();\n}\n"),
    (
        "b",
        "export function two() ~> I32 {\n    2\n}\n\ncomptime {\n    f();\n}\n\n\
         function f() ~> I32 {\n    comptime g()\n}\n\n\
         function g() ~> I32 {\n    comptime 1\n}\n",
    ),
];

#[test]
fn the_nesting_limit_continues_across_a_nested_construction() {
    // The waiting block of `a` is one level, `b`'s block another, and `f`'s
    // evaluation a third: with the limit 2, the evaluation that `b`'s block
    // starts is one too many. The module adds no level.
    let mut analyzed = Analyzed::new(&NESTED);
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 2,
        ..ExecutionPolicy::default()
    });
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0044"));
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 2 levels deep"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        [label("src/b.bs", 5, 1, "evaluated at compile time here")]
    );
    // `f` is a declaration of the module of the label, so it is named
    // plainly (decision 0025, §10).
    assert_eq!(
        diagnostic.notes(),
        ["nesting: a::comptime@3:1 → module b → b::comptime@5:1 → f (3 levels)"]
    );
    assert_eq!(
        analyzed.finished(),
        [
            ("b::comptime@5:1".to_owned(), FAILED),
            ("a::comptime@3:1".to_owned(), BlockResult::Committed),
        ]
    );
    // With room for the whole chain, everything succeeds.
    let mut analyzed = Analyzed::new(&NESTED);
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 4,
        ..ExecutionPolicy::default()
    });
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_cycle_of_two_modules_is_reported_once_and_fails_both_blocks() {
    // The companion program "A cross-module cycle" of decision 0025: `a`'s
    // block requests `b`, whose block requests `a`, which is Processing.
    // `a`'s block, whose nested construction closed the cycle through it,
    // fails as well, although `b` became Finalized.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::two;\n\nexport function one() ~> I32 { 1 }\n\ncomptime {\n    two();\n}\n",
        ),
        (
            "b",
            "import a::one;\n\nexport function two() ~> I32 { 2 }\n\ncomptime {\n    one();\n}\n",
        ),
    ]);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0041"));
    assert_eq!(
        diagnostic.message(),
        "circular compile-time dependency between modules `a` and `b`"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        [
            label("src/a.bs", 6, 5, "needs module `b` finalized"),
            label("src/b.bs", 6, 5, "needs module `a` finalized"),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a"]
    );
    // Both blocks fail without running and without a unit.
    assert_eq!(
        analyzed.finished(),
        [("?".to_owned(), FAILED), ("?".to_owned(), FAILED)]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_cycle_of_three_modules_names_them_all() {
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::two;\n\nexport function one() ~> I32 { 1 }\n\ncomptime {\n    two();\n}\n",
        ),
        (
            "b",
            "import c::three;\n\nexport function two() ~> I32 { 2 }\n\ncomptime {\n    three();\n}\n",
        ),
        (
            "c",
            "import a::one;\n\nexport function three() ~> I32 { 3 }\n\ncomptime {\n    one();\n}\n",
        ),
    ]);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "circular compile-time dependency between modules `a`, `b` and `c`"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        [
            label("src/a.bs", 6, 5, "needs module `b` finalized"),
            label("src/b.bs", 6, 5, "needs module `c` finalized"),
            label("src/c.bs", 6, 5, "needs module `a` finalized"),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module c → c::comptime@5:1 → module a"
        ]
    );
    assert_eq!(analyzed.finished(), vec![("?".to_owned(), FAILED); 3]);
}

#[test]
fn the_cycle_starts_at_the_first_unit_in_module_path_order() {
    // `b` comes first, but its block requests nothing; `c`'s block closes
    // the cycle with `a`, whose unit comes first and so holds the primary
    // label.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "c",
            "import a::one;\n\nexport function three() ~> I32 { 3 }\n\ncomptime {\n    one();\n}\n",
        ),
        (
            "a",
            "import c::three;\n\nexport function one() ~> I32 { 1 }\n\ncomptime {\n    three();\n}\n",
        ),
        ("b", PLAIN),
    ]);
    let diagnostic = analyzed.single();
    assert_eq!(
        analyzed.labels(diagnostic),
        [
            label("src/a.bs", 6, 5, "needs module `c` finalized"),
            label("src/c.bs", 6, 5, "needs module `a` finalized"),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: a::comptime@5:1 → module c → c::comptime@5:1 → module a"]
    );
}

#[test]
fn a_cycle_through_a_field_type_leaves_the_error_type() {
    // Fixing the type of `a`'s field runs `b`'s `Make`: `b` is constructed
    // inside that evaluation, and its block's reflection on `a`'s class is
    // a request into `a`, which is Processing.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::Make;\n\nexport class P {\n    q: Make();\n}\n",
        ),
        (
            "b",
            "import a::P;\n\nexport function Make() ~> Type {\n    I32\n}\n\n\
             comptime {\n    field_count(P);\n}\n",
        ),
    ]);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "circular compile-time dependency between modules `a` and `b`"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        [
            label("src/a.bs", 4, 8, "needs module `b` finalized"),
            label("src/b.bs", 8, 5, "needs module `a` finalized"),
        ]
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: a::type@4:8 → module b → b::comptime@7:1 → module a"]
    );
    assert_eq!(
        analyzed.finished(),
        [("b::comptime@7:1".to_owned(), FAILED)]
    );
    // The field's type is the error type: the program has errors, but no
    // diagnostic of its own reports them.
    assert_eq!(
        analyzed.db.bir().unwrap(),
        backseat_sema::CheckedBir::HasErrors
    );
}

#[test]
fn a_function_body_checked_after_construction_is_no_request() {
    // `b`'s block calls `two` of `a`, whose body calls `one` of `b`; only
    // the run of `b`'s block requests `a`, which is NotStarted then, so
    // there is no cycle.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::one;\n\nexport function two() ~> I32 {\n    one()\n}\n",
        ),
        (
            "b",
            "import a::two;\n\nexport function one() ~> I32 {\n    1\n}\n\ncomptime {\n    two();\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
}

/// A provider that answers every variable with `8080`, counts its calls and
/// sets a cancellation flag when it is called.
struct CancelingProvider {
    /// The flag to set, if any.
    cancel: Option<CancellationFlag>,
    /// The number of calls.
    calls: RefCell<u32>,
}

impl Environment for CancelingProvider {
    fn variable(&self, _name: &str) -> Option<OsString> {
        *self.calls.borrow_mut() += 1;
        if let Some(flag) = &self.cancel {
            flag.cancel();
        }
        Some(OsString::from("8080"))
    }
}

/// A project whose second block in `a` requests `b`, whose second block
/// reads a variable of the environment.
const CANCELED: [(&str, &str); 3] = [
    MAIN,
    (
        "a",
        "import b::two;\n\ncomptime {\n    inject(`{ function early() ~> I32 { 1 } }`);\n}\n\n\
         comptime {\n    two();\n}\n",
    ),
    (
        "b",
        "export function two() ~> I32 {\n    2\n}\n\n\
         comptime {\n    inject(`{ function before() ~> I32 { 0 } }`);\n}\n\n\
         comptime {\n    read_env(`{ PORT }`);\n}\n\n\
         comptime {\n    inject(`{ function after() ~> I32 { 0 } }`);\n}\n",
    ),
];

/// [`CANCELED`] with the variable `PORT` granted, its policy and its
/// environment, which cancels the analysis when it is called if `cancels`.
fn canceled(cancels: bool) -> (Analyzed, ExecutionPolicy, Rc<CancelingProvider>) {
    let mut analyzed = Analyzed::new(&CANCELED);
    let policy = ExecutionPolicy {
        capabilities: BTreeSet::from([Capability::ReadEnv("PORT".to_owned())]),
        ..ExecutionPolicy::default()
    };
    let provider = Rc::new(CancelingProvider {
        cancel: cancels.then(|| policy.cancellation.clone()),
        calls: RefCell::new(0),
    });
    analyzed.db.set_execution_policy(policy.clone());
    analyzed
        .db
        .set_environment(Rc::<CancelingProvider>::clone(&provider));
    (analyzed, policy, provider)
}

#[test]
fn a_canceled_nested_construction_resumes_to_the_uncanceled_result() {
    let (analyzed, policy, provider) = canceled(true);
    // `b`'s second block reads the variable and the analysis is canceled:
    // it and `a`'s waiting block are canceled and roll back.
    assert_eq!(analyzed.db.block_outcomes(), Err(Canceled));
    policy.cancellation.reset();
    // The next analysis resumes `a`'s walk at its waiting block, whose
    // request resumes `b`'s walk at its canceled block instead of finding a
    // cycle; the canceled block takes the recorded answer.
    let resumed = analyzed.finished();
    assert_eq!(*provider.calls.borrow(), 1);
    let (uncanceled, _, _) = canceled(false);
    assert_eq!(resumed, uncanceled.finished());
    assert_eq!(
        analyzed.finished_names(),
        [
            "a::comptime@3:1",
            "b::comptime@5:1",
            "b::comptime@9:1",
            "b::comptime@13:1",
            "a::comptime@7:1"
        ]
    );
    assert_eq!(analyzed.diagnostics(), uncanceled.diagnostics());
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    for (module, name) in [("a", "early"), ("b", "before"), ("b", "after")] {
        assert!(analyzed.declares(module, name), "{module}::{name}");
    }
    assert_eq!(analyzed.units(), uncanceled.units());
}

#[test]
fn finalize_on_demand() {
    // The companion program of decision 0025: `main`'s block reflects on
    // `tags::Tagged`, so `tags` is constructed inside that call, and its
    // class-level block injects the second field first.
    let analyzed = Analyzed::new(&[
        (
            "main",
            "import tags::Tagged;\n\n\
             comptime {\n    inject(`{ function seen() ~> I32 { $(field_count(Tagged)) } }`);\n}\n\n\
             function main() ~> I32 {\n    seen()\n}\n",
        ),
        (
            "tags",
            "export class Tagged {\n    a: I32;\n\n    comptime {\n        inject(`{ b: I32; }`);\n    }\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        analyzed.finished_names(),
        ["tags::comptime@4:5", "main::comptime@3:1"]
    );
    assert_eq!(analyzed.run_main(), Value::I32(2));
}

#[test]
fn unit_and_created_type_names_are_qualified_with_counters_per_module_and_position() {
    // `a` and `b` each have a class expression at 2:5: the counters are per
    // module and position, so `a`'s one type has no `#n`. The literal that
    // `b::emit` injects into `c` and `d` is copied from `b.bs`, so its types
    // and units are named by `b` and share one counter.
    let analyzed = Analyzed::new(&[
        ("main", "function main() ~> I32 {\n    a::probe()\n}\n"),
        (
            "a",
            "function Pair(T: Type) ~> Type {\n    class {\n        first: T;\n    }\n}\n\n\
             export function probe() ~> I32 {\n    comptime let A = Pair(I32);\n    \
             comptime let B = b::Box(I32);\n    comptime let C = b::Box(Unit);\n    0\n}\n",
        ),
        (
            "b",
            "export function Box(T: Type) ~> Type {\n    class {\n        value: T;\n    }\n}\n\n\
             export function emit() ~> I32 {\n    inject(`{ class Made {\n        \
             p: class { x: I32; };\n    } }`);\n    0\n}\n",
        ),
        ("c", "comptime {\n    b::emit();\n}\n"),
        ("d", "comptime {\n    b::emit();\n}\n"),
    ]);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    let mut created = analyzed.created_types();
    created.sort();
    assert_eq!(
        created,
        [
            "a::class@2:5",
            "b::class@2:5#1",
            "b::class@2:5#2",
            "b::class@9:12#1",
            "b::class@9:12#2"
        ]
    );
    // The units in the fixed order: module path, then position; the unit of
    // a copy's field type is listed with the class it belongs to.
    assert_eq!(
        analyzed.units(),
        owned(&[
            "a::comptime@8:5",
            "a::comptime@9:5",
            "a::comptime@10:5",
            "c::comptime@1:1",
            "b::type@9:12#1",
            "d::comptime@1:1",
            "b::type@9:12#2",
        ])
    );
}

#[test]
fn a_memoized_factory_of_another_module_is_a_request() {
    // The miss runs `b::Box`, so `b` is constructed before `a`'s block
    // finishes.
    let analyzed = Analyzed::new(&[
        MAIN,
        (
            "a",
            "import b::Box;\n\ncomptime {\n    field_count(Memoize(Box)(I32));\n}\n",
        ),
        (
            "b",
            "export function Box(T: Type) ~> Type {\n    class {\n        value: T;\n    }\n}\n\n\
             comptime {\n    Box(I32);\n}\n",
        ),
    ]);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    assert_eq!(
        analyzed.finished_names(),
        ["b::comptime@7:1", "a::comptime@3:1"]
    );
}
