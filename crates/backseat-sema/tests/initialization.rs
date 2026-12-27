//! Initializations (decision 0026-initialization-hooks-and-edit-ownership, §2–§5, §16; #402):
//! the intrinsic `on_class_complete`, the classification of the statements of `init`, the
//! checks of the handler argument, duplicate registrations and the hook table of each module, in
//! single files and in projects built in memory.
#![cfg(test)]

mod common;

use backseat_ast::{FunctionId, ModuleId};
use backseat_base::{ModulePath, SourceMap, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_sema::{
    Capability, Database, Definition, ExecutionPolicy, Project, ProjectModule, Registration,
};
use common::Analyzed;

/// The decision's example "What an initialization rejects".
const REJECTS: &str = "init {
    inject(`{ function f() ~> I32 { 1 } }`);
    read_env(`{ PORT }`);
    helper();
}

function helper() ~> Unit { }

function main() ~> I32 { 0 }
";

/// The label of `E0074` on the argument.
const EXPECTED_HANDLER: &str = "expected `(T: Type) ~> Unit`";

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, as a single file.
    fn new(text: &str) -> Self {
        Self::parse("init.bs", text)
    }

    /// The hook table of the file's module.
    fn table(&self) -> Vec<Registration> {
        let module = self.db.ast().modules().next().unwrap();
        self.db.hook_table(module).unwrap()
    }

    /// The handlers of the file's hook table, in order.
    fn handlers(&self) -> Vec<FunctionId> {
        self.table().iter().map(Registration::handler).collect()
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

    /// The position, the text and the message of the primary label of `diagnostic`.
    fn primary(&self, diagnostic: &Diagnostic) -> ((u32, u32), &str, String) {
        let label = diagnostic.primary_label().unwrap();
        (
            self.position(label.span()),
            self.text(label.span()),
            label.message().unwrap_or_default().to_owned(),
        )
    }
}

/// Asserts that `diagnostic` is the `E0074` with `message` on the argument at `at`, without
/// secondary labels, notes or help.
fn assert_not_a_handler(
    analyzed: &Analyzed,
    diagnostic: &Diagnostic,
    message: &str,
    at: (u32, u32),
) {
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0074"));
    assert_eq!(diagnostic.message(), message);
    let (position, _, label) = analyzed.primary(diagnostic);
    assert_eq!((position, label.as_str()), (at, EXPECTED_HANDLER));
    assert_eq!(diagnostic.secondary_labels(), []);
    assert_eq!(diagnostic.notes(), Vec::<String>::new());
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn an_initialization_rejects_injections_reads_and_other_statements() {
    let analyzed = Analyzed::new(REJECTS);
    assert_eq!(
        analyzed.codes(),
        ["E0049", "E0045", "E0072"],
        "{}",
        analyzed.rendered()
    );

    let inject = analyzed.with_code("E0049");
    assert_eq!(
        inject.message(),
        "`inject` can only be called while a compile-time block or a hook runs"
    );
    assert_eq!(
        analyzed.primary(inject),
        (
            (2, 5),
            "inject(`{ function f() ~> I32 { 1 } }`)",
            "called in an initialization".to_owned()
        )
    );
    assert_eq!(inject.secondary_labels(), []);
    assert_eq!(
        inject.notes(),
        ["an initialization can only register hooks"]
    );
    assert_eq!(
        inject.help(),
        ["inject from a module-level `comptime { … }` block"]
    );

    let read = analyzed.with_code("E0045");
    assert_eq!(
        read.message(),
        "reading the environment variable `PORT` at compile time is not permitted"
    );
    assert_eq!(
        analyzed.primary(read),
        (
            (3, 5),
            "read_env(`{ PORT }`)",
            "called in an initialization".to_owned()
        )
    );
    assert_eq!(read.secondary_labels(), []);
    assert_eq!(read.notes(), ["initializations are granted nothing"]);
    assert_eq!(read.help(), Vec::<String>::new());

    let other = analyzed.with_code("E0072");
    assert_eq!(other.message(), "an initialization can only register hooks");
    // The label spans the whole statement, its `;` included.
    assert_eq!(
        analyzed.primary(other),
        ((4, 5), "helper();", "not a registration".to_owned())
    );
    assert_eq!(other.secondary_labels(), []);
    assert_eq!(
        other.notes(),
        ["each statement of `init` is `on_class_complete(<handler>);`"]
    );
    assert_eq!(other.help(), Vec::<String>::new());

    // Nothing is registered, and nothing runs.
    assert_eq!(analyzed.table(), []);
    assert_eq!(analyzed.db.block_outcomes().unwrap(), []);
}

#[test]
fn an_initialization_is_granted_nothing_whatever_the_policy_grants() {
    let mut analyzed = Analyzed::new(REJECTS);
    analyzed.db.set_execution_policy(ExecutionPolicy {
        capabilities: [Capability::ReadEnv("PORT".to_owned())].into(),
        ..ExecutionPolicy::default()
    });
    assert_eq!(
        analyzed.codes(),
        ["E0049", "E0045", "E0072"],
        "{}",
        analyzed.rendered()
    );
    let read = analyzed.with_code("E0045");
    assert_eq!(read.notes(), ["initializations are granted nothing"]);
    assert_eq!(read.help(), Vec::<String>::new());
}

#[test]
fn e0045_names_the_variable_only_for_a_literal_with_one_identifier() {
    let analyzed = Analyzed::new(
        "init {
    read_env(`{ PORT HOST }`);
    read_env(`{ }`);
    read_env(name());
    read_env(`{ $(name()) }`);
    read_env();
}

function name() ~> TokenSequence { `{ PORT }` }

function main() ~> I32 { 0 }
",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        analyzed.codes(),
        ["E0045", "E0045", "E0045", "E0045", "E0045"],
        "{}",
        analyzed.rendered()
    );
    for (line, diagnostic) in (2..).zip(diagnostics) {
        assert_eq!(
            diagnostic.message(),
            "reading an environment variable at compile time is not permitted"
        );
        assert_eq!(analyzed.primary(diagnostic).0, (line, 5));
    }
}

#[test]
fn each_effect_of_a_statement_is_reported_without_e0072() {
    let analyzed = Analyzed::new(
        "init {
    helper(inject(`{ }`), read_env(`{ PORT }`));
    on_class_complete(inject(`{ }`));
    on_class_complete(helper(inject(`{ }`), read_env(`{ PORT }`)));
}

function helper(a: Unit, b: I32) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    let positions: Vec<(&str, (u32, u32))> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().map_or("", DiagnosticCode::as_str),
                analyzed.primary(diagnostic).0,
            )
        })
        .collect();
    assert_eq!(
        positions,
        [
            ("E0049", (2, 12)),
            ("E0045", (2, 27)),
            ("E0049", (3, 23)),
            ("E0049", (4, 30)),
            ("E0045", (4, 45)),
        ],
        "{}",
        analyzed.rendered()
    );
    assert_eq!(analyzed.table(), []);
}

#[test]
fn a_callee_that_names_nothing_is_ignored() {
    // Only callee names are resolved; the statement is no registration.
    let analyzed =
        Analyzed::new("init {\n    missing(inject);\n}\n\nfunction main() ~> I32 { 0 }\n");
    assert_eq!(analyzed.codes(), ["E0072"], "{}", analyzed.rendered());
}

#[test]
fn registrations_are_recorded_in_source_order() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(add_tag);
    on_class_complete(add_fields)
}

function add_tag(T: Type) ~> Unit { }

function add_fields(T: Type) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    analyzed.assert_builds();
    let table = analyzed.table();
    assert_eq!(
        analyzed.handlers(),
        [
            analyzed.function("add_tag"),
            analyzed.function("add_fields")
        ]
    );
    let module = analyzed.db.ast().modules().next().unwrap();
    for (index, registration) in table.iter().enumerate() {
        assert_eq!(registration.id().module(), module);
        assert_eq!(registration.id().index(), index);
        assert_eq!(
            registration.init(),
            analyzed.db.ast().inits(module).next().map(|(id, _)| id)
        );
    }
    let first = &table[0];
    assert_eq!(
        analyzed.text(
            analyzed
                .db
                .ast()
                .provenance(first.call())
                .unwrap()
                .span()
                .unwrap()
        ),
        "on_class_complete(add_tag)"
    );
    assert_eq!(analyzed.text(first.argument_span().unwrap()), "add_tag");
    assert_eq!(
        analyzed.text(
            analyzed
                .db
                .ast()
                .provenance(first.argument())
                .unwrap()
                .span()
                .unwrap()
        ),
        "add_tag"
    );
    // The call of the tail registration has type `Unit` like any other.
    assert_eq!(
        analyzed.position(table[1].argument_span().unwrap()),
        (3, 23)
    );
}

#[test]
fn a_statement_with_an_error_registers_nothing_but_the_others_are_recorded() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(add_tag);
    on_class_complete(missing);
    helper();
    on_class_complete(add_fields);
}

function add_tag(T: Type) ~> Unit { }

function add_fields(T: Type) ~> Unit { }

function helper() ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0005", "E0072"],
        "{}",
        analyzed.rendered()
    );
    let unknown = analyzed.with_code("E0005");
    assert_eq!(unknown.message(), "cannot find `missing` in this file");
    assert_eq!(
        analyzed.primary(unknown),
        ((3, 23), "missing", "not declared".to_owned())
    );
    assert_eq!(
        analyzed.handlers(),
        [
            analyzed.function("add_tag"),
            analyzed.function("add_fields")
        ]
    );
}

#[test]
fn the_argument_must_name_a_declared_function() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(inject);
    on_class_complete(on_class_complete);
    on_class_complete(putchar);
    on_class_complete(Point);
    on_class_complete(I32);
    on_class_complete(Make());
    on_class_complete(1);
    on_class_complete(`{ add_tag }`);
}

unsafe extern function putchar(c: I32) ~> I32;

class Point {
    x: I32;
}

function Make() ~> Type { I32 }

function main() ~> I32 { 0 }
",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0074"; 8], "{}", analyzed.rendered());
    let must = "the argument of `on_class_complete` must name a function";
    let expected = [
        "the intrinsic `inject` cannot be a hook handler",
        "the intrinsic `on_class_complete` cannot be a hook handler",
        "the extern function `putchar` cannot be a hook handler",
        must,
        must,
        must,
        must,
        must,
    ];
    for ((line, diagnostic), message) in (2..).zip(diagnostics).zip(expected) {
        assert_not_a_handler(&analyzed, diagnostic, message, (line, 23));
    }
    assert_eq!(analyzed.table(), []);
}

#[test]
fn a_static_function_as_the_handler_is_a_path_that_is_not_called() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(Point::make);
}

class Point {
    function make(T: Type) ~> Unit { }
}

function main() ~> I32 { 0 }
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0023"));
    assert_eq!(
        diagnostic.message(),
        "paths that are not called are not supported yet"
    );
    assert_eq!(
        analyzed.primary(diagnostic),
        ((2, 23), "Point::make", "not called".to_owned())
    );
    assert_eq!(analyzed.table(), []);
}

#[test]
fn a_function_that_a_block_injects_does_not_exist_for_init() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(late);
}

comptime {
    inject(`{ function late(T: Type) ~> Unit { } }`);
}

function main() ~> I32 { 0 }
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0005"));
    assert_eq!(diagnostic.message(), "cannot find `late` in this file");
    assert_eq!(analyzed.primary(diagnostic).0, (2, 23));
    // The block still runs and injects it.
    assert!(matches!(
        analyzed.db.lookup("late").unwrap(),
        Some(Definition::Function(_))
    ));
}

#[test]
fn a_handler_registered_twice_is_e0004_and_registered_once() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
    on_class_complete(add_tag)
}

function add_tag(T: Type) ~> Unit { }

function add_fields(T: Type) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0004"));
    assert_eq!(
        diagnostic.message(),
        "the handler `add_tag` is registered more than once"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        ((4, 23), vec![((2, 23), "first registered here".to_owned())])
    );
    assert_eq!(
        analyzed.primary(diagnostic).2,
        "registered again here".to_owned()
    );
    assert_eq!(
        analyzed.handlers(),
        [
            analyzed.function("add_tag"),
            analyzed.function("add_fields")
        ]
    );
}

#[test]
fn a_declared_on_class_complete_shadows_the_intrinsic() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete(add_tag);
}

function on_class_complete(f: I32) ~> Unit { }

function add_tag(T: Type) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0072"));
    assert_eq!(
        analyzed.primary(diagnostic),
        (
            (2, 5),
            "on_class_complete(add_tag);",
            "not a registration".to_owned()
        )
    );
    assert_eq!(analyzed.table(), []);
}

#[test]
fn a_registration_inside_another_expression_is_no_registration() {
    let analyzed = Analyzed::new(
        "init {
    helper(on_class_complete(add_tag));
}

function helper(u: Unit) ~> Unit { }

function add_tag(T: Type) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0072"], "{}", analyzed.rendered());
    assert_eq!(analyzed.table(), []);
}

#[test]
fn the_arity_of_on_class_complete_is_checked_like_any_call() {
    let analyzed = Analyzed::new(
        "init {
    on_class_complete();
    on_class_complete(add_tag, add_tag);
}

function add_tag(T: Type) ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0010", "E0010"],
        "{}",
        analyzed.rendered()
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].message(),
        "intrinsic `on_class_complete` takes 1 argument but 0 arguments were supplied"
    );
    assert_eq!(
        diagnostics[1].message(),
        "intrinsic `on_class_complete` takes 1 argument but 2 arguments were supplied"
    );
    assert_eq!(analyzed.table(), []);
}

#[test]
fn a_second_init_is_checked_but_registers_nothing() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "init.bs",
        "init {
    on_class_complete(add_tag);
}

init {
    on_class_complete(add_fields);
    helper();
}

function add_tag(T: Type) ~> Unit { }

function add_fields(T: Type) ~> Unit { }

function helper() ~> Unit { }

function main() ~> I32 { 0 }
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0004", "E0072"],
        "{}",
        analyzed.rendered()
    );
    assert_eq!(analyzed.handlers(), [analyzed.function("add_tag")]);
}

#[test]
fn a_misplaced_init_registers_like_any_other() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "init.bs",
        "function add_tag(T: Type) ~> Unit { }

init {
    on_class_complete(add_tag);
}

function main() ~> I32 { 0 }
",
    );
    assert_eq!(analyzed.codes(), ["E0021"], "{}", analyzed.rendered());
    assert_eq!(analyzed.handlers(), [analyzed.function("add_tag")]);
}

#[test]
fn a_binding_and_a_syntax_error_in_init_are_not_classified() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "init.bs",
        "init {
    comptime let x = helper();
    on_class_complete(add_tag)(;
}

function add_tag(T: Type) ~> Unit { }

function helper() ~> I32 { 0 }

function main() ~> I32 { 0 }
",
    );
    assert!(
        !analyzed.codes().contains(&"E0072"),
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_binding_in_init_is_only_a_syntax_error() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "init.bs",
        "init {\n    comptime let x = helper();\n}\n\nfunction helper() ~> I32 { 0 }\n\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0023"], "{}", analyzed.rendered());
}

#[test]
fn a_malformed_registration_and_a_call_through_a_path_are_not_registrations() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "init.bs",
        "init {\n    on_class_complete(add_tag;\n}\n\nfunction add_tag(T: Type) ~> Unit { }\n\n\
         function main() ~> I32 { 0 }\n",
    );
    assert!(
        !analyzed.codes().contains(&"E0072"),
        "{}",
        analyzed.rendered()
    );
    assert_eq!(analyzed.table(), []);
    let analyzed = Analyzed::new(
        "init {\n    Point::make();\n}\n\nclass Point {\n    function make() ~> Unit { }\n}\n\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0072"], "{}", analyzed.rendered());
}

#[test]
fn on_class_complete_used_as_a_value_is_e0008() {
    let analyzed = Analyzed::new("function main() ~> I32 {\n    on_class_complete;\n    0\n}\n");
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0008"));
    assert_eq!(
        diagnostic.message(),
        "intrinsic `on_class_complete` is not a value"
    );
}

#[test]
fn a_registration_outside_init_and_the_module_level_blocks_is_e0073() {
    // A registration in a function body is `E0073` alone, also where it would run at runtime; a
    // module-level block checks its argument as a handler.
    let analyzed = Analyzed::new(
        "function add_tag(T: Type) ~> Unit { }

function register() ~> Unit {
    on_class_complete(add_tag);
}

comptime {
    on_class_complete(inject);
}

function main() ~> I32 {
    register();
    0
}
",
    );
    assert_eq!(
        analyzed.codes(),
        ["E0073", "E0074"],
        "{}",
        analyzed.rendered()
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].message(),
        "hooks can only be registered in `init` or in a module-level compile-time block"
    );
    assert_eq!(analyzed.primary(&diagnostics[0]).0, (4, 5));
    assert_eq!(
        diagnostics[1].message(),
        "the intrinsic `inject` cannot be a hook handler"
    );
    assert_eq!(analyzed.primary(&diagnostics[1]).0, (8, 23));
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

    /// The handlers of the hook table of the module `module`.
    fn handlers(&self, module: &str) -> Vec<FunctionId> {
        self.db
            .hook_table(self.module(module))
            .unwrap()
            .iter()
            .map(Registration::handler)
            .collect()
    }

    /// The codes, messages and primary positions (file, line, column) of the diagnostics.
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

/// The trivial entry module.
const MAIN: (&str, &str) = ("main", "function main() ~> I32 {\n    0\n}\n");

/// A module with an exported handler, a private one, a class and an extern function.
const DERIVE: (&str, &str) = (
    "derive",
    "export function add_tag(T: Type) ~> Unit { }

function hidden(T: Type) ~> Unit { }

export class Point {
    function make(T: Type) ~> Unit { }
}

export unsafe extern function putchar(c: I32) ~> I32;
",
);

#[test]
fn a_handler_is_named_by_its_import_or_its_path() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        (
            "shapes",
            "import derive::add_tag;\n\ninit {\n    on_class_complete(add_tag);\n}\n",
        ),
        (
            "tags",
            "init {\n    on_class_complete(derive::add_tag);\n}\n",
        ),
    ]);
    assert_eq!(projected.reported(), [], "{}", projected.rendered());
    let add_tag = projected.function("derive", "add_tag");
    assert_eq!(projected.handlers("shapes"), [add_tag]);
    assert_eq!(projected.handlers("tags"), [add_tag]);
    assert_eq!(projected.handlers("derive"), []);
}

#[test]
fn a_handler_named_by_its_import_and_its_path_is_registered_twice() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        (
            "shapes",
            "import derive::add_tag;\n\ninit {\n    on_class_complete(add_tag);\n    \
             on_class_complete(derive::add_tag);\n}\n",
        ),
    ]);
    let file = "src/shapes.bs".to_owned();
    assert_eq!(
        projected.reported(),
        [(
            "E0004".to_owned(),
            "the handler `derive::add_tag` is registered more than once".to_owned(),
            (file, 5, 23)
        )],
        "{}",
        projected.rendered()
    );
    assert_eq!(
        projected.handlers("shapes"),
        [projected.function("derive", "add_tag")]
    );
}

#[test]
fn a_path_as_the_handler_is_resolved_by_the_ordinary_rules() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        (
            "derive::extra",
            "export function more(T: Type) ~> Unit { }\n",
        ),
        (
            "shapes",
            "init {
    on_class_complete(derive::missing);
    on_class_complete(derive::hidden);
    on_class_complete(nowhere::add_tag);
    on_class_complete(derive);
    on_class_complete(derive::Point);
    on_class_complete(derive::Point::make);
    on_class_complete(derive::putchar);
    on_class_complete(derive::extra);
    on_class_complete(derive::extra::more);
}
",
        ),
    ]);
    let at = |line| ("src/shapes.bs".to_owned(), line, 23);
    let reported = projected.reported();
    let codes: Vec<(&str, (String, u32, u32))> = reported
        .iter()
        .map(|(code, _, position)| (code.as_str(), position.clone()))
        .collect();
    assert_eq!(
        codes,
        [
            ("E0066", ("src/shapes.bs".to_owned(), 2, 31)),
            ("E0067", ("src/shapes.bs".to_owned(), 3, 31)),
            ("E0023", at(4)),
            ("E0005", at(5)),
            ("E0074", at(6)),
            ("E0023", at(7)),
            ("E0074", at(8)),
            ("E0023", at(9)),
        ],
        "{}",
        projected.rendered()
    );
    // A path that is not module-qualified is not called; its left side is not checked.
    assert_eq!(
        reported[2].1,
        "paths that are not called are not supported yet"
    );
    // A module named as a handler gets what ordinary resolution reports.
    assert_eq!(reported[3].1, "cannot find `derive` in this file");
    assert_eq!(
        reported[4].1,
        "the argument of `on_class_complete` must name a function"
    );
    assert_eq!(
        reported[5].1,
        "paths that are not called are not supported yet"
    );
    assert_eq!(
        reported[6].1,
        "the extern function `derive::putchar` cannot be a hook handler"
    );
    assert_eq!(reported[7].1, "modules are not values or types");
    assert_eq!(
        projected.handlers("shapes"),
        [projected.function("derive::extra", "more")]
    );
}

#[test]
fn an_ambiguous_first_segment_is_e0068() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        (
            "shapes",
            "init {\n    on_class_complete(derive::add_tag);\n}\n\nfunction derive() ~> I32 { 0 }\n",
        ),
    ]);
    let codes: Vec<String> = projected
        .reported()
        .into_iter()
        .map(|(code, _, _)| code)
        .collect();
    assert!(
        codes.contains(&"E0068".to_owned()),
        "{}",
        projected.rendered()
    );
    assert!(
        !codes.contains(&"E0074".to_owned()),
        "{}",
        projected.rendered()
    );
    assert_eq!(projected.handlers("shapes"), []);
}

#[test]
fn a_name_of_an_unresolved_import_causes_no_further_diagnostic() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        (
            "shapes",
            "import derive::missing;\n\ninit {\n    on_class_complete(missing);\n}\n",
        ),
    ]);
    let codes: Vec<String> = projected
        .reported()
        .into_iter()
        .map(|(code, _, _)| code)
        .collect();
    assert_eq!(codes, ["E0066"], "{}", projected.rendered());
}

#[test]
fn an_unknown_handler_gets_the_import_help() {
    let projected = Projected::new(&[
        MAIN,
        DERIVE,
        ("shapes", "init {\n    on_class_complete(add_tag);\n}\n"),
    ]);
    let diagnostics = projected.db.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("{}", projected.rendered());
    };
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0005"));
    assert_eq!(diagnostic.help(), ["import it: `import derive::add_tag;`"]);
}
