//! Tests of the initialization of a module (#401, decision 0026, §1, §14):
//! the node with its `init` keyword, its body and its spans, the module
//! root that holds it apart from the declarations, the mark of a second
//! one, lowering in single files and projects, the building method and the
//! dump (compared inline and with a reviewed `insta` snapshot in
//! `tests/snapshots/`).
#![cfg(test)]

use backseat_ast::{
    Ast, AstError, Block, ClassRun, DeclId, Expr, Init, ModuleDisplay, ModuleId, NodeId, NodeKind,
    Provenance, Stmt, lower, lower_injected, lower_project,
};
use backseat_base::{FileId, LineIndex, ModulePath, SourceMap, Span, TextRange};
use backseat_syntax::{Parse, parse, parse_tokens};

/// The module `shapes` of the reference program of decision 0026
/// (Examples).
const SHAPES: &str = "import census::count;
import derive::add_fields;
import derive::add_tag;

init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
}

export class Point {
    x: I32;
    y: I32;
}
";

/// The module `derive` of the reference program, without an
/// initialization.
const DERIVE: &str = "export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}
";

/// A module `census` whose initialization registers in its tail.
const CENSUS: &str = "init { on_class_complete(count) }
export function count(T: Type) ~> Unit { }
";

/// Parses `text` as the file `main.bs` and returns the source map, the
/// file and the parse.
fn parsed(text: &str) -> (SourceMap, FileId, Parse) {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    (sources, file, parse)
}

/// The only module of the store of a single file.
fn only_module(ast: &Ast) -> ModuleId {
    let mut modules = ast.modules();
    let module = modules.next().unwrap();
    assert_eq!(modules.next(), None);
    module
}

/// The span of a provenance from source.
fn span(provenance: &Provenance) -> Span {
    provenance.span().unwrap()
}

#[test]
fn an_initialization_has_its_keyword_its_body_and_its_span() {
    let (sources, _, parse) = parsed(SHAPES);
    let ast = lower(&parse).unwrap();
    let module = only_module(&ast);
    let inits: Vec<_> = ast.inits(module).collect();
    let [(id, init)] = inits[..] else {
        panic!("one initialization expected");
    };
    assert_eq!(id.to_string(), "init0");
    assert!(!init.is_duplicate());
    assert!(!init.is_exported());
    assert!(!init.is_after_declaration());
    assert!(!init.has_position_error());
    assert_eq!(sources.resolve(init.keyword()).unwrap(), "init");
    assert!(
        sources
            .resolve(span(ast.provenance(id).unwrap()))
            .unwrap()
            .starts_with("init {\n    on_class_complete(add_tag);")
    );
    assert_eq!(ast.init(id), Some(init));

    // The body holds the two registrations as expression statements.
    let body = ast.block(init.body()).unwrap();
    assert_eq!(body.statements().len(), 2);
    assert_eq!(body.tail(), None);
    let callees: Vec<&str> = body
        .statements()
        .iter()
        .map(|&stmt| {
            let Some(Stmt::Expr { expr }) = ast.stmt(stmt) else {
                panic!("an expression statement expected");
            };
            let Some(Expr::Call { callee, args }) = ast.expr(*expr) else {
                panic!("a call expected");
            };
            assert_eq!(args.len(), 1);
            let Some(Expr::Name(name)) = ast.expr(*callee) else {
                panic!("a name expected");
            };
            name.as_str()
        })
        .collect();
    assert_eq!(callees, ["on_class_complete", "on_class_complete"]);

    // The initialization is the parent of its body and a child of the
    // module root, but not one of its declarations.
    assert_eq!(ast.parent(init.body()), Some(NodeId::Init(id)));
    assert_eq!(ast.parent(id), Some(NodeId::Module(module)));
    assert_eq!(ast.module_of(body.statements()[0]), Some(module));
    assert!(
        ast.decls(module)
            .all(|decl| matches!(decl, DeclId::Class(_)))
    );
    assert_eq!(ast.imports(module).count(), 3);
}

#[test]
fn a_registration_may_be_the_tail_and_an_empty_initialization_is_valid() {
    let (_, _, parse) = parsed(CENSUS);
    let ast = lower(&parse).unwrap();
    let (_, init) = ast.inits(only_module(&ast)).next().unwrap();
    let body = ast.block(init.body()).unwrap();
    assert_eq!(body.statements(), []);
    assert!(matches!(
        body.tail().and_then(|tail| ast.expr(tail)),
        Some(Expr::Call { .. })
    ));

    let (_, _, parse) = parsed("init { }");
    let ast = lower(&parse).unwrap();
    let (_, init) = ast.inits(only_module(&ast)).next().unwrap();
    assert_eq!(ast.block(init.body()), Some(&Block::new(None)));
}

#[test]
fn a_second_initialization_is_kept_and_marked() {
    // A misplaced first one is the module's initialization; the second
    // one is kept with its statements and marked.
    let text = "function main() ~> I32 { 0 }\ninit { }\nexport init { f(); }\ninit;\n";
    let (sources, _, parse) = parsed(text);
    let ast = lower(&parse).unwrap();
    let module = only_module(&ast);
    let inits: Vec<(String, [bool; 4], &str)> = ast
        .inits(module)
        .map(|(id, init)| {
            (
                id.to_string(),
                [
                    init.is_duplicate(),
                    init.is_exported(),
                    init.is_after_declaration(),
                    init.has_position_error(),
                ],
                sources.resolve(init.keyword()).unwrap(),
            )
        })
        .collect();
    // `init;` is no initialization (owner answer 1 on #401). Both are
    // after a declaration; the second one is also exported.
    assert_eq!(
        inits,
        [
            ("init0".to_owned(), [false, false, true, true], "init"),
            ("init1".to_owned(), [true, true, true, true], "init")
        ]
    );
    let (_, second) = ast.inits(module).nth(1).unwrap();
    assert_eq!(ast.block(second.body()).unwrap().statements().len(), 1);
    let lines = LineIndex::new(text).unwrap();
    assert_eq!(
        ast.dump(&lines),
        "file @ file #0 0..65
  init: init0 @ 29..37
    body: block1 @ 34..37
  init: init1 @ 38..58 (duplicate)
    body: block2 @ 50..58
      statement: stmt0 expression @ 52..56
        expression: expr2 call @ 52..55
          callee: expr1 name \"f\" @ 52..53
          arguments: list @ 53..55
  function: fn0 @ 0..28
    name: \"main\" @ 9..13
    params: params0 @ 13..15
    return type: type0 name \"I32\" @ 19..22
    body: block0 @ 23..28
      tail: expr0 int 0 @ 25..26
"
    );
    // A note ends the line of the first one; the second one keeps its mark.
    let noted = ast.dump_with_notes(
        &lines,
        |node| matches!(node, NodeId::Init(_)).then(|| "registers f (1:1)".to_owned()),
        |_| Vec::new(),
    );
    assert!(
        noted.contains("  init: init0 @ 29..37 registers f (1:1)\n"),
        "{noted}"
    );
    assert!(
        noted.contains("  init: init1 @ 38..58 (duplicate)\n"),
        "{noted}"
    );
}

#[test]
fn hook_runs_end_their_class_in_the_dump() {
    // Decision 0026 §14 (#404): one `hook:` line per run after the class's members, in the
    // order given; a class without runs has none. Decision 0036 §16 (#498): an attribute run
    // has an `attribute:` line, which the driver puts before the hook runs.
    let (_, _, parse) = parsed(SHAPES);
    let ast = lower(&parse).unwrap();
    let lines = LineIndex::new(SHAPES).unwrap();
    let dump = ast.dump_with_notes(
        &lines,
        |_| None,
        |_| {
            vec![
                ClassRun::Attribute("Point::attribute@5:3 add_size committed".to_owned()),
                ClassRun::Hook("Point::hook@6:5 add_tag committed".to_owned()),
                ClassRun::Hook("Point::hook@7:5 add_fields rolled back".to_owned()),
            ]
        },
    );
    assert!(
        dump.ends_with(
            "      type: type1 name \"I32\" @ 191..194
    attribute: Point::attribute@5:3 add_size committed
    hook: Point::hook@6:5 add_tag committed
    hook: Point::hook@7:5 add_fields rolled back
"
        ),
        "{dump}"
    );
    assert_eq!(
        ast.dump_with_notes(&lines, |_| None, |_| Vec::new()),
        ast.dump(&lines)
    );
    assert!(!ast.dump(&lines).contains("hook:"));
}

#[test]
fn an_import_after_an_initialization_is_after_a_declaration() {
    let (_, _, parse) = parsed("import a::b;\ninit { }\nimport c::d;\n");
    let ast = lower(&parse).unwrap();
    let after: Vec<bool> = ast
        .imports(only_module(&ast))
        .map(|(_, import)| import.is_after_declaration())
        .collect();
    assert_eq!(after, [false, true]);
}

#[test]
fn an_injected_initialization_is_not_lowered() {
    let text = "init { } function f() ~> I32 { 0 }";
    let (_, file, parse) = parsed("comptime { }");
    let mut ast = lower(&parse).unwrap();
    let module = only_module(&ast);
    let (block, _) = ast.comptime_blocks(module).next().unwrap();
    let lexed = backseat_syntax::lex(file, text).unwrap();
    let injected = parse_tokens(
        file,
        0.into(),
        lexed
            .tokens()
            .iter()
            .map(|token| (token.kind(), lexed.token_text(*token))),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    // The parser reports it (`E0023`).
    assert_eq!(injected.diagnostics().len(), 1);
    let call = span(ast.provenance(block).unwrap());
    let decls = lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    assert!(matches!(decls[..], [DeclId::Function(_)]));
    assert_eq!(ast.inits(module).count(), 0);
}

#[test]
fn initializations_of_a_project_are_lowered_in_module_path_order_and_dumped() {
    let mut sources = SourceMap::new();
    let modules: Vec<(ModulePath, FileId, Parse)> =
        [("shapes", SHAPES), ("derive", DERIVE), ("census", CENSUS)]
            .into_iter()
            .map(|(path, text)| {
                let file = sources.add(format!("src/{path}.bs"), text).unwrap();
                (ModulePath::new([path]), file, parse(file, text).unwrap())
            })
            .collect();
    let ast = lower_project(modules.iter().map(|(path, _, parse)| (path.clone(), parse))).unwrap();
    let ids: Vec<(String, String)> = ast
        .modules()
        .flat_map(|module| {
            let path = ast.module_path(module).unwrap().to_string();
            ast.inits(module)
                .map(move |(id, _)| (path.clone(), id.to_string()))
                .collect::<Vec<_>>()
        })
        .collect();
    // `census` comes before `shapes`; `derive` has none.
    assert_eq!(
        ids,
        [
            ("census".to_owned(), "init0".to_owned()),
            ("shapes".to_owned(), "init1".to_owned())
        ]
    );
    let lines: Vec<(FileId, String, LineIndex)> = modules
        .iter()
        .map(|&(_, file, _)| {
            let source = sources.get(file).unwrap();
            (
                file,
                source.name().to_owned(),
                LineIndex::new(source.text()).unwrap(),
            )
        })
        .collect();
    let dump = ast.dump_project(
        |module| {
            let file = ast.provenance(module)?.span()?.file();
            let (_, name, lines) = lines.iter().find(|(id, _, _)| *id == file)?;
            Some(ModuleDisplay { file: name, lines })
        },
        |_| None,
        |_| Vec::new(),
    );
    insta::assert_snapshot!("project_with_initializations_dump", dump);
}

#[test]
fn initializations_are_added_by_a_building_method() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "init { }").unwrap();
    let root = Provenance::Source(Span::new(file, TextRange::default()));
    let keyword = Span::new(file, TextRange::new(0.into(), 4.into()));
    let mut ast = Ast::new();
    let module = ast.add_module(ModulePath::empty(), root.clone()).unwrap();
    let body = ast.alloc_block(Block::new(None), root.clone()).unwrap();
    let id = ast
        .add_init(module, Init::new(keyword, body), root.clone())
        .unwrap();
    assert_eq!(ast.init(id).unwrap().keyword(), keyword);
    assert_eq!(ast.provenance(id), Some(&root));
    // The body is attached.
    assert_eq!(
        ast.add_init(module, Init::new(keyword, body), root.clone()),
        Err(AstError::Attached { node: body.into() })
    );
    // An unknown module.
    let mut other = Ast::new();
    for name in ["x", "y"] {
        other
            .add_module(ModulePath::new([name]), root.clone())
            .unwrap();
    }
    let unknown = other.modules().last().unwrap();
    let free = ast.alloc_block(Block::new(None), root.clone()).unwrap();
    assert_eq!(
        ast.add_init(unknown, Init::new(keyword, free), root.clone()),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert_eq!(ast.inits(unknown).count(), 0);
    // Not inside a transaction.
    ast.begin(module).unwrap();
    assert_eq!(
        ast.add_init(module, Init::new(keyword, free).duplicate(), root),
        Err(AstError::TransactionActive)
    );
    ast.commit().unwrap();
    assert_eq!(ast.parent(free), None);
    assert_eq!(NodeKind::Init.to_string(), "initializations");
}
