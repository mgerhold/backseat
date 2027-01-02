//! The queries of the IDE services (decision 0028-ide-semantic-services, §11; #410): the name
//! at a position, the symbol it denotes, and the symbol's module, name, owner, signature,
//! origin and location, on single files and on projects built in memory, including members
//! that blocks and hooks injected, splices and declarations without source text.
#![cfg(test)]

use backseat_ast::{Ast, Function, Ident, NodeId, Origin, ParamList, Provenance, TypeExpr};
use backseat_base::{ModulePath, SourceMap, Span, TextRange, TextSize};
use backseat_sema::{Database, NameNode, Project, ProjectModule, Symbol};

/// The cursor marker in the texts of the tests.
const CURSOR: &str = "⌖";

/// A program built in memory, single file or project, with its database.
struct Program {
    /// The source map that holds the files.
    sources: SourceMap,
    /// The database.
    db: Database,
    /// The cursor positions: the file and offset of each marker, in order.
    cursors: Vec<(backseat_base::FileId, TextSize)>,
    /// The file of `core`.
    core: backseat_base::FileId,
}

/// `text` without its cursor markers, and the offset of each marker.
fn strip(text: &str) -> (String, Vec<TextSize>) {
    let mut stripped = String::new();
    let mut cursors = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(CURSOR) {
        stripped.push_str(before);
        cursors.push(TextSize::new(u32::try_from(stripped.len()).unwrap()));
        rest = after;
    }
    stripped.push_str(rest);
    (stripped, cursors)
}

/// Parses the modules `modules` of a program in `mode` with the operator sets that the builder
/// of `backseat-library` gives them, with `core` mounted as the file `core`, as the loader does
/// (decision 0033, §11); fails on syntax errors.
fn parse_staged(
    modules: &[(ModulePath, backseat_base::FileId, &str)],
    mode: backseat_library::Mode,
    core: backseat_base::FileId,
) -> Vec<backseat_syntax::Parse> {
    let structures: Vec<_> = modules
        .iter()
        .map(|(_, file, text)| backseat_syntax::parse_structure(*file, text).unwrap())
        .collect();
    let core_structure =
        backseat_syntax::parse_structure(core, backseat_library::core_text()).unwrap();
    let mut sources: Vec<_> = modules
        .iter()
        .zip(&structures)
        .map(|((path, file, text), structure)| {
            backseat_library::ModuleSource::new(path.clone(), *file, text, structure.source_file())
        })
        .collect();
    sources.push(backseat_library::ModuleSource::new(
        ModulePath::new([backseat_library::CORE_MODULE]),
        core,
        backseat_library::core_text(),
        core_structure.source_file(),
    ));
    let program = backseat_library::Program::new(sources, mode).with_core(modules.len());
    let (environments, builder) = backseat_library::build(&program).into_parts();
    assert_eq!(builder, []);
    structures
        .iter()
        .zip(&environments)
        .map(|(structure, environment)| {
            let parse = backseat_syntax::parse_expression_stage(structure, environment);
            assert_eq!(parse.diagnostics().as_slice(), []);
            parse
        })
        .collect()
}

impl Program {
    /// A single file with cursor markers.
    fn single(text: &str) -> Self {
        let (text, offsets) = strip(text);
        let mut sources = SourceMap::new();
        let file = sources.add("hover.bs", text.as_str()).unwrap();
        let core = backseat_library::add_core(&mut sources).unwrap();
        let [parse] = &parse_staged(
            &[(ModulePath::empty(), file, &text)],
            backseat_library::Mode::SingleFile,
            core,
        )[..] else {
            panic!("expected one parse");
        };
        let db = Database::from_project(
            Project::single_file(
                text.as_str(),
                backseat_ast::lower(parse).unwrap(),
                parse.diagnostics().clone(),
            )
            .with_core_file(core),
        );
        let cursors = offsets.into_iter().map(|offset| (file, offset)).collect();
        Self {
            sources,
            db,
            cursors,
            core,
        }
    }

    /// A project with the modules `modules`, each a module path written as `a::b` and its text
    /// with cursor markers.
    fn project(modules: &[(&str, &str)]) -> Self {
        let mut sources = SourceMap::new();
        let mut files = Vec::new();
        let mut cursors = Vec::new();
        for &(path, text) in modules {
            let (text, offsets) = strip(text);
            let path = ModulePath::new(path.split("::"));
            let name = format!("src/{}.bs", path.segments().join("/"));
            let file = sources.add(name, text.as_str()).unwrap();
            cursors.extend(offsets.into_iter().map(|offset| (file, offset)));
            files.push((path, file, text));
        }
        let core = backseat_library::add_core(&mut sources).unwrap();
        let staged: Vec<_> = files
            .iter()
            .map(|(path, file, text)| (path.clone(), *file, text.as_str()))
            .collect();
        let parses: Vec<_> = files
            .iter()
            .zip(parse_staged(&staged, backseat_library::Mode::Project, core))
            .map(|((path, _, text), parse)| (path.clone(), text.clone(), parse))
            .collect();
        let ast = backseat_ast::lower_project(
            parses.iter().map(|(path, _, parse)| (path.clone(), parse)),
        )
        .unwrap();
        let mut project = Project::new(ast);
        for (path, text, parse) in &parses {
            project = project.with_module(ProjectModule::new(
                path.clone(),
                parse.file(),
                text.as_str(),
                parse.diagnostics().clone(),
            ));
        }
        Self {
            sources,
            db: Database::from_project(project.with_core_file(core)),
            cursors,
            core,
        }
    }

    /// The position of `span` as `file:line:column`.
    fn position(&self, span: Span) -> String {
        let file = self.sources.get(span.file()).unwrap();
        let at = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        format!("{}:{at}", file.name())
    }

    /// The text of `span`.
    fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }

    /// Everything the queries say about the symbol `symbol`, one fact per line.
    fn describe(&self, symbol: &Symbol) -> String {
        let db = &self.db;
        let mut lines = vec![format!("symbol: {}", kind(symbol))];
        let mut fact = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                lines.push(format!("{name}: {value}"));
            }
        };
        fact("signature", db.symbol_signature(symbol).unwrap());
        fact("name", db.symbol_name(symbol).unwrap());
        fact("owner", db.symbol_owner(symbol).unwrap());
        fact(
            "static",
            db.is_static_function(symbol)
                .unwrap()
                .then(|| "yes".to_owned()),
        );
        fact(
            "module",
            db.symbol_module(symbol)
                .unwrap()
                .map(|path| format!("`{path}`")),
        );
        if let Some(origin) = db.symbol_origin(symbol).unwrap() {
            fact("injected by", Some(origin.unit().to_owned()));
            fact("handler", origin.handler().map(str::to_owned));
            fact("call", Some(self.position(origin.call())));
            fact(
                "name tokens",
                origin
                    .name()
                    .map(|span| format!("{} `{}`", self.position(span), self.text(span))),
            );
            fact(
                "splice",
                origin
                    .splice()
                    .map(|span| format!("{} `{}`", self.position(span), self.text(span))),
            );
        }
        fact(
            "location",
            db.symbol_location(symbol)
                .unwrap()
                .map(|span| format!("{} `{}`", self.position(span), self.text(span))),
        );
        if let Symbol::Class(class) = symbol {
            for member in db.class_members(*class).unwrap() {
                let signature = db.symbol_signature(&member).unwrap().unwrap();
                let origin = db
                    .symbol_origin(&member)
                    .unwrap()
                    .map_or_else(|| "written".to_owned(), |origin| origin.unit().to_owned());
                let location = db
                    .symbol_location(&member)
                    .unwrap()
                    .map_or_else(String::new, |span| format!(" at {}", self.position(span)));
                lines.push(format!("member: {signature} ({origin}){location}"));
            }
        }
        lines.join("\n")
    }

    /// Adds a cursor in `core`'s text at the offset `offset` after the first occurrence of
    /// `needle`.
    fn with_core_cursor(mut self, needle: &str, offset: usize) -> Self {
        let start = backseat_library::core_text().find(needle).unwrap() + offset;
        self.cursors
            .push((self.core, TextSize::new(u32::try_from(start).unwrap())));
        self
    }

    /// What the queries answer at each cursor, separated by blank lines.
    fn at_cursors(&self) -> String {
        self.cursors
            .iter()
            .map(|&(file, offset)| {
                let position = self.position(Span::new(file, TextRange::empty(offset)));
                let Some(name) = self.db.name_at(file, offset).unwrap() else {
                    return format!("at {position}: no name");
                };
                let head = format!(
                    "at {position}: {} `{}`",
                    node_kind(name.node()),
                    self.text(name.span())
                );
                self.db.symbol_of(name.node()).unwrap().map_or_else(
                    || format!("{head}\nno symbol"),
                    |symbol| format!("{head}\n{}", self.describe(&symbol)),
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The kind of a name in the reports.
fn node_kind(node: NameNode) -> &'static str {
    match node {
        NameNode::Declaration(_) => "declaration",
        NameNode::Name(_) => "name",
        NameNode::TypeName(_) => "type name",
        NameNode::PathName(_) => "path name",
        NameNode::ImportSegment(..) => "import segment",
        NameNode::MarkedSegment(..) => "marked segment",
        NameNode::AttributeSegment(..) => "attribute segment",
        NameNode::OperatorUse(_) => "operator use",
        NameNode::OperatorImport(_) => "operator import",
        NameNode::OperatorDeclaration(_) => "operator declaration",
        NameNode::TransformerReference(_) => "transformer reference",
    }
}

/// The kind of a symbol in the reports.
fn kind(symbol: &Symbol) -> &'static str {
    match symbol {
        Symbol::Function(_) => "function",
        Symbol::ExternFunction(_) => "extern function",
        Symbol::Class(_) => "class",
        Symbol::Field(_) => "field",
        Symbol::Param(_) => "parameter",
        Symbol::Binding(_) => "binding",
        Symbol::Module(_) => "module",
        Symbol::BuiltinType(_) => "built-in type",
        Symbol::Group(_) => "precedence group",
        Symbol::Intrinsic(_) => "intrinsic",
        Symbol::Operator { .. } => "operator",
    }
}

/// The reference program of decision 0028 (`examples/shapes_demo`), with cursor markers.
const SHAPES_DEMO: [(&str, &str); 4] = [
    (
        "census",
        "import ⌖shapes::⌖Point;\n\nexport function ⌖count() ~> ⌖I32 {\n    shapes::⌖Point::⌖fields()\n}\n",
    ),
    (
        "derive",
        "export function add_tag(⌖T: Type) ~> Unit {\n    ⌖inject(`{ ⌖tag: I32; }`);\n}\n\n\
         export function add_fields(T: Type) ~> Unit {\n    inject(`{ function fields() ~> I32 { $(⌖field_count(⌖T)) } }`);\n}\n",
    ),
    (
        "main",
        "import shapes::Point;\n\nfunction main() ~> I32 {\n    ⌖Point::⌖fields()\n}\n",
    ),
    (
        "shapes",
        "import census::count;\nimport derive::add_fields;\nimport derive::⌖add_tag;\n\n\
         init {\n    ⌖on_class_complete(⌖add_tag);\n    on_class_complete(add_fields);\n}\n\n\
         export ⌖class ⌖Point {\n    ⌖x: I32;\n    y: I32;\n}\n",
    ),
];

#[test]
fn the_reference_program_answers_across_files_and_into_hook_injected_members() {
    let program = Program::project(&SHAPES_DEMO);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn single_file_names_have_no_module_and_plain_names() {
    let program = Program::single(
        "unsafe extern function ⌖putchar(⌖c: I32) ~> I32;\n\n\
         class ⌖Point {\n    ⌖x: ⌖I32;\n    function ⌖origin() ~> ⌖Self { ⌖Self }\n}\n\n\
         function ⌖main() ~> I32 {\n    comptime let ⌖n = ⌖Point::⌖origin;\n    \
         comptime let ⌖k = 4⌖2;\n    comptime let ⌖t = ⌖Point;\n    ⌖k ⌖\n}\n\n\
         function ⌖helper(⌖value: I32) ~> I32 { ⌖value }\n\n\
         comptime { ⌖read_env(`{ ⌖PORT }`); }\n",
    );
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn block_injected_declarations_are_located_at_their_name_tokens_or_their_splice() {
    let program = Program::project(&[
        (
            "gen",
            "export function name() ~> TokenSequence { `{ answer }` }\n",
        ),
        (
            "main",
            "import gen::name;\n\n\
             comptime {\n    inject(`{ function written(⌖x: I32) ~> I32 { x } }`);\n    \
             inject(`{ function $(name())() ~> I32 { 42 } }`);\n    \
             inject(`{ class Pair { first: I32; } }`);\n}\n\n\
             function main() ~> I32 {\n    ⌖written(1);\n    ⌖answer()\n}\n\n\
             function other(⌖p: ⌖Pair) ~> I32 { 0 }\n",
        ),
    ]);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn module_segments_of_paths_and_imports_name_modules_with_and_without_files() {
    let program = Program::project(&[
        ("a::b", "export function f() ~> I32 { 1 }\n"),
        (
            "main",
            "import ⌖a::⌖b::⌖f;\n\nfunction main() ~> I32 {\n    ⌖a::⌖b::⌖f();\n    ⌖f()\n}\n",
        ),
    ]);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn unresolved_names_and_positions_outside_names_have_no_symbol() {
    let mut sources = SourceMap::new();
    let text = "import shapes::Nope;\n\nfunction main() ~> I32 { missing() }\n";
    let project_file = sources.add("project.bs", "project demo;\n").unwrap();
    let file = sources.add("src/main.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    let ast = backseat_ast::lower_project([(ModulePath::new(["main"]), &parse)]).unwrap();
    let db = Database::from_project(Project::new(ast).with_module(ProjectModule::new(
        ModulePath::new(["main"]),
        file,
        text,
        parse.diagnostics().clone(),
    )));
    let symbol_at = |needle: &str| {
        let offset = TextSize::new(u32::try_from(text.find(needle).unwrap()).unwrap());
        let name = db.name_at(file, offset).unwrap().unwrap();
        db.symbol_of(name.node()).unwrap()
    };
    // An unresolved import, its missing module and an unknown name in a body.
    assert_eq!(symbol_at("shapes"), None);
    assert_eq!(symbol_at("Nope"), None);
    assert_eq!(symbol_at("missing"), None);
    // Keywords and punctuation are no names.
    let at = |offset: u32| db.name_at(file, TextSize::new(offset)).unwrap();
    assert_eq!(at(0), None);
    assert_eq!(at(u32::try_from(text.find('{').unwrap()).unwrap()), None);
    // A file that is no module of the input has no names.
    assert_eq!(db.name_at(project_file, TextSize::new(0)).unwrap(), None);
}

#[test]
fn a_single_file_has_no_imports_and_no_modules() {
    let program =
        Program::single("import ⌖shapes::Point;\n\nfunction main() ~> I32 {\n    ⌖main::f()\n}\n");
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn a_declaration_without_source_text_is_located_at_its_inject_call() {
    // No source form injects a name without source text (a token without a span gets the span
    // of its splice), so the program is built by hand: a function whose name has no span.
    let mut sources = SourceMap::new();
    let text = "comptime { inject(`{ }`); }\n";
    let file = sources.add("src/main.bs", text).unwrap();
    let span = |start: u32, end: u32| {
        Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    };
    let mut ast = Ast::new();
    let module = ast
        .add_module(ModulePath::new(["main"]), Provenance::Source(span(0, 28)))
        .unwrap();
    let block_body = ast
        .alloc_block(
            backseat_ast::Block::new(None),
            Provenance::Source(span(9, 27)),
        )
        .unwrap();
    let block = ast
        .add_comptime_block(
            module,
            backseat_ast::ComptimeBlock::new(block_body),
            Provenance::Source(span(0, 27)),
        )
        .unwrap();
    let injected = |splice: Option<Span>| Provenance::Injected {
        origin: Origin::Block(block),
        call: span(11, 24),
        span: None,
        splice,
    };
    let params = ast
        .alloc_param_list(ParamList::new(), injected(None))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".to_owned()), injected(None))
        .unwrap();
    let tail = ast
        .alloc_expr(
            backseat_ast::Expr::IntLiteral(backseat_ast::IntValue::from(1_u64)),
            injected(None),
        )
        .unwrap();
    let body = ast
        .alloc_block(backseat_ast::Block::new(Some(tail)), injected(None))
        .unwrap();
    let function = ast
        .add_function(
            module,
            Function::new(
                Some(Ident::new("made", injected(None))),
                params,
                return_type,
                body,
            ),
            injected(None),
        )
        .unwrap();
    let db = Database::from_project(Project::new(ast).with_module(ProjectModule::new(
        ModulePath::new(["main"]),
        file,
        text,
        backseat_diagnostics::Diagnostics::new(),
    )));
    let symbol = db
        .symbol_of(NameNode::Declaration(NodeId::Function(function)))
        .unwrap()
        .unwrap();
    assert_eq!(db.symbol_location(&symbol).unwrap(), Some(span(11, 24)));
    let origin = db.symbol_origin(&symbol).unwrap().unwrap();
    assert_eq!(origin.unit(), "main::comptime@1:1");
    assert_eq!(origin.handler(), None);
    assert_eq!(origin.call(), span(11, 24));
    assert_eq!(origin.name(), None);
    assert_eq!(origin.splice(), None);
    assert_eq!(
        db.symbol_signature(&symbol).unwrap().as_deref(),
        Some("function made() ~> I32")
    );
}

#[test]
fn initializations_anonymous_classes_unsafe_blocks_and_evaluated_types_have_names() {
    let program = Program::project(&[
        ("derive", "export function add_tag(T: Type) ~> Unit { }\n"),
        (
            "main",
            "init {\n    on_class_complete(⌖derive::⌖add_tag);\n}\n\n\
             class Point { x: I32; }\n\n\
             function make() ~> Type { class { ⌖y: I32; } }\n\n\
             export unsafe extern function ⌖putchar(c: I32) ~> I32;\n\n\
             function main() ~> I32 {\n    unsafe { ⌖putchar(1) }\n}\n\n\
             function ⌖takes(p: make()) ~> I32 { 0 }\n",
        ),
    ]);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn nested_paths_of_initializations_class_blocks_and_erroneous_paths() {
    let program = Program::project(&[
        ("a::hooks", "export function tag(T: Type) ~> Unit { }\n"),
        (
            "main",
            "init {\n    on_class_complete(⌖a::⌖hooks::⌖tag);\n}\n\n\
             class Point {\n    comptime { ⌖inject(`{ x: I32; }`); }\n}\n\n\
             function main() ~> I32 {\n    comptime ⌖one();\n    ⌖a::⌖nope::f();\n    0\n}\n\n\
             function one() ~> I32 { 1 }\n",
        ),
        // A first segment that is also a name of the module is ambiguous (`E0068`).
        (
            "other",
            "function a() ~> I32 {\n    ⌖a::hooks::tag();\n    0\n}\n",
        ),
    ]);
    insta::assert_snapshot!(program.at_cursors());
    // A class-level block is no member.
    let ast = program.db.ast();
    let main = ast
        .modules()
        .find(|&module| ast.module_path(module) == Some(&ModulePath::new(["main"])))
        .unwrap();
    let Some(backseat_sema::Definition::Class(class)) =
        program.db.lookup_in(main, "Point").unwrap()
    else {
        panic!("`Point` is a class");
    };
    assert_eq!(program.db.class_members(class).unwrap().len(), 1);
}

#[test]
fn every_intrinsic_has_a_signature() {
    let program = Program::single("function main() ~> I32 { 0 }\n");
    let signatures: Vec<String> = backseat_ir::Intrinsic::ALL
        .into_iter()
        .map(|intrinsic| {
            program
                .db
                .symbol_signature(&Symbol::Intrinsic(intrinsic))
                .unwrap()
                .unwrap()
        })
        .collect();
    insta::assert_snapshot!(signatures.join("\n"));
}

#[test]
fn the_names_of_marked_paths_answer_for_what_they_name() {
    // A bound function, each name of a path to a static function, a parameter that cannot be
    // bound (`E0086`, a marker on something that cannot be bound), a plain name inside the
    // literal, which has no answer, and an undeclared name (decision 0035 §9).
    let program = Program::single(
        "class Point {\n    function make() ~> I32 { 1 }\n}\n\n\
         function helper() ~> I32 { 2 }\n\n\
         function emit(T: Type) ~> TokenSequence {\n    \
         `{ #⌖helper() + #⌖Point::⌖make() + #⌖T ⌖plain #⌖helpr }`\n}\n\n\
         function main() ~> I32 { 0 }\n",
    );
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn the_names_of_a_module_qualified_marked_path_answer_for_the_module_and_the_declaration() {
    let program = Program::project(&[
        ("main", "function main() ~> I32 {\n    0\n}\n"),
        (
            "derive",
            "export function emit() ~> TokenSequence {\n    `{ #⌖shapes::⌖Point }`\n}\n",
        ),
        ("shapes", "export class Point {\n    x: I32;\n}\n"),
    ]);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn operator_uses_imports_and_declarations_answer_with_the_declaration() {
    // Decision 0034, §12: the operator token of a use, the symbol of an operator import and the
    // symbol of a declaration denote the declaration, as written, with its documentation; an
    // import of a symbol with both fixities shows both and leads to the infix one. The names in
    // the operands keep their answers through the expansion; the transformer's literal and an
    // operator token inside a literal have none.
    let program = Program::project(&[
        (
            "digits",
            "export precedence Joining;\n\n\
             /// Joins two numbers.\n\
             export infix operator ⌖<> (Joining, left) = join;\n\
             export prefix operator <> (Joining) = first;\n\n\
             export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {\n    \
             `{ #⌖combine($(lhs), $(rhs)) }`\n}\n\n\
             export function first(operand: TokenSequence) ~> TokenSequence {\n    operand\n}\n\n\
             export function combine(lhs: I32, rhs: I32) ~> I32 {\n    ⌖rhs\n}\n",
        ),
        (
            "main",
            "import digits::operator ⌖<>;\n\n\
             function helper() ~> I32 {\n    2\n}\n\n\
             function main() ~> I32 {\n    1 ⌖<> ⌖helper() <⌖> ⌖<>3\n}\n\n\
             function quoted() ~> TokenSequence {\n    `{ 1 ⌖<> 2 }`\n}\n",
        ),
    ]);
    insta::assert_snapshot!(program.at_cursors());
}

#[test]
fn the_operators_of_core_answer_with_their_declarations_in_core() {
    // Decision 0034, §12, with decision 0033, §13: the operator tokens of uses of `core`'s
    // operators through the prelude denote their declarations in `core`, with their
    // documentation and their location in `<core>/core.bs`. In `core` itself, the bound names of
    // the transformers' literals answer for the intrinsics they bind (decision 0035, §9).
    let program = Program::single(
        "function id(x: I32) ~> I32 {\n    x\n}\n\n\
         function main() ~> I32 {\n    1 ⌖+ 2 ⌖* ⌖-3 ⌖- 4 ⌖|> id\n}\n",
    )
    .with_core_cursor("#add_i32", 1)
    .with_core_cursor("#neg_i32", 1);
    insta::assert_snapshot!(program.at_cursors());
}
