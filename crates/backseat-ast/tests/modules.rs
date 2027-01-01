//! Tests of the store of several modules (#387, decision 0025, §11): one
//! root per module, lowering in module-path order, imports and the export
//! flag, edits and transactions that name a module, and the dump of a
//! project (compared with a reviewed `insta` snapshot in
//! `tests/snapshots/`).
#![cfg(test)]

use backseat_ast::{
    Ast, AstError, Class, DeclId, DeclPosition, Expr, Function, Ident, Import, ModuleDisplay,
    ModuleId, NodeId, NodeKind, Provenance, TokenSequence, lower, lower_injected, lower_project,
};
use backseat_base::{FileId, LineIndex, ModulePath, SourceMap, Span, TextRange};
use backseat_syntax::{Parse, parse, parse_tokens};

/// The module `shapes` of the project of decision 0025, Examples.
const SHAPES: &str = "export class Point {
    x: I32;
    y: I32;
}

class Hidden { }

export function origin_x() ~> I32 { 0 }
";

/// The module `census`, which imports from `shapes` and exports a function
/// and an extern function.
const CENSUS: &str = "// Counts the shapes.
import shapes::Point;

export function count() ~> I32 { 1 }

export unsafe extern function putchar(c: I32) ~> I32;
";

/// The module `main`, which imports from both and has an erroneous import.
const MAIN: &str = "import census::count;
import shapes::*;

function main() ~> I32 {
    count()
}

comptime { }
";

/// The parsed files of a project.
struct Project {
    /// The source map with one file per module.
    sources: SourceMap,
    /// Each module's path, file and parse, in the order given.
    modules: Vec<(ModulePath, FileId, Parse)>,
}

impl Project {
    /// Parses the modules, given as `(path, text)` with `::` between the
    /// segments of the path, each as the file `src/<path>.bs`.
    fn new(modules: &[(&str, &str)]) -> Self {
        let mut sources = SourceMap::new();
        let modules = modules
            .iter()
            .map(|&(path, text)| {
                let file = sources
                    .add(format!("src/{}.bs", path.replace("::", "/")), text)
                    .unwrap();
                (module_path(path), file, parse(file, text).unwrap())
            })
            .collect();
        Self { sources, modules }
    }

    /// Lowers the modules into one store, in the order given.
    fn lower(&self) -> Ast {
        lower_project(
            self.modules
                .iter()
                .map(|(path, _, parse)| (path.clone(), parse)),
        )
        .unwrap()
    }

    /// The dump of `ast`, a store of these modules, as a project.
    fn dump(&self, ast: &Ast) -> String {
        let lines: Vec<(FileId, String, LineIndex)> = self
            .modules
            .iter()
            .map(|&(_, file, _)| {
                let source = self.sources.get(file).unwrap();
                (
                    file,
                    source.name().to_owned(),
                    LineIndex::new(source.text()).unwrap(),
                )
            })
            .collect();
        ast.dump_project(
            |module| {
                let file = ast.provenance(module)?.span()?.file();
                let (_, name, lines) = lines.iter().find(|(id, _, _)| *id == file)?;
                Some(ModuleDisplay { file: name, lines })
            },
            |_| None,
            |_| Vec::new(),
        )
    }

    /// The text that `span` covers.
    fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }
}

/// The module path with the segments of `path`, separated by `::`; the
/// empty path for `""`.
fn module_path(path: &str) -> ModulePath {
    if path.is_empty() {
        ModulePath::empty()
    } else {
        ModulePath::new(path.split("::"))
    }
}

/// The module with the path `path` of `ast`.
fn module(ast: &Ast, path: &str) -> ModuleId {
    ast.module_by_path(&module_path(path)).unwrap()
}

/// The function `name` of `module` of `ast`.
fn function(ast: &Ast, module: ModuleId, name: &str) -> backseat_ast::FunctionId {
    ast.functions(module)
        .find(|(_, function)| function.name().is_some_and(|ident| ident.text() == name))
        .unwrap()
        .0
}

/// The span of a provenance from source.
fn span(provenance: &Provenance) -> Span {
    provenance.span().unwrap()
}

/// The three modules of the project, `census`, `main` and `shapes`.
fn three_modules() -> Project {
    Project::new(&[("shapes", SHAPES), ("census", CENSUS), ("main", MAIN)])
}

#[test]
fn a_project_of_three_modules_is_dumped_module_by_module() {
    let project = three_modules();
    let ast = project.lower();
    insta::assert_snapshot!("project_of_three_modules_dump", project.dump(&ast));
}

#[test]
fn modules_are_listed_in_module_path_order_with_non_ascii_segments() {
    // Given out of order; the store lists them in the order of decision
    // 0025, §13, segment by segment by Unicode scalar values.
    let paths = [
        "b", "a_c", "a::c", "é", "a", "a::b", "ω", "a::b::c", "z", "é::a", "éa",
    ];
    let modules: Vec<(&str, &str)> = paths.iter().map(|&path| (path, "")).collect();
    let project = Project::new(&modules);
    let ast = project.lower();
    let listed: Vec<String> = ast
        .modules()
        .map(|module| ast.module_path(module).unwrap().to_string())
        .collect();
    assert_eq!(
        listed,
        [
            "a", "a::b", "a::b::c", "a::c", "a_c", "b", "z", "é", "é::a", "éa", "ω"
        ]
    );
    // IDs follow the order in which the modules were lowered, which is the
    // module-path order.
    let ids: Vec<String> = ast.modules().map(|module| module.to_string()).collect();
    assert_eq!(
        ids,
        (0..paths.len())
            .map(|index| format!("module{index}"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn lowering_does_not_depend_on_the_order_of_the_parses() {
    let orders: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let project = three_modules();
    let expected = project.lower();
    for order in orders {
        let ast = lower_project(order.iter().map(|&index| {
            let (path, _, parse) = &project.modules[index];
            (path.clone(), parse)
        }))
        .unwrap();
        assert_eq!(ast, expected, "{order:?}");
        assert_eq!(project.dump(&ast), project.dump(&expected), "{order:?}");
    }
}

#[test]
fn ids_are_unique_across_modules_and_numbered_in_module_path_order() {
    let project = three_modules();
    let ast = project.lower();
    let [census, main, shapes] = ["census", "main", "shapes"].map(|path| module(&ast, path));
    assert_eq!(ast.modules().collect::<Vec<_>>(), [census, main, shapes]);

    // `census` first: `count`, then `main`'s `main`, then `shapes`'s
    // `origin_x`; the extern function of `census` is the only one.
    let functions: Vec<String> = ast
        .modules()
        .flat_map(|module| ast.functions(module).map(|(id, _)| id.to_string()))
        .collect();
    assert_eq!(functions, ["fn0", "fn1", "fn2"]);
    let imports: Vec<String> = ast
        .modules()
        .flat_map(|module| ast.imports(module).map(|(id, _)| id.to_string()))
        .collect();
    assert_eq!(imports, ["import0", "import1", "import2"]);
    let classes: Vec<String> = ast.classes(shapes).map(|(id, _)| id.to_string()).collect();
    assert_eq!(classes, ["class0", "class1"]);

    // Every declaration belongs to exactly its module.
    for module in ast.modules() {
        for decl in ast.decls(module) {
            assert_eq!(ast.parent(decl), Some(NodeId::Module(module)));
            assert_eq!(ast.module_of(decl), Some(module));
        }
        for (import, _) in ast.imports(module) {
            assert_eq!(ast.parent(import), Some(NodeId::Module(module)));
            assert_eq!(ast.module_of(import), Some(module));
        }
        assert_eq!(ast.module_of(module), Some(module));
        assert_eq!(ast.parent(module), None);
    }
    // A nested node belongs to the module of its declaration.
    let main_function = function(&ast, main, "main");
    let body = ast.function(main_function).unwrap().body();
    assert_eq!(ast.module_of(body), Some(main));
}

#[test]
fn each_root_has_its_path_and_the_provenance_of_its_file() {
    let project = three_modules();
    let ast = project.lower();
    for (path, file, _) in &project.modules {
        let module = ast.module_by_path(path).unwrap();
        assert_eq!(ast.module_path(module), Some(path));
        let root = span(ast.provenance(module).unwrap());
        assert_eq!(root.file(), *file);
        assert_eq!(
            project.text(root),
            project.sources.get(*file).unwrap().text()
        );
    }
    assert_eq!(ast.module_by_path(&module_path("geometry")), None);
    assert_eq!(ast.module_by_path(&ModulePath::empty()), None);
}

#[test]
fn imports_have_their_segments_their_span_and_their_position() {
    let project = Project::new(&[(
        "main",
        "// A file header.
import shapes::Point;
import geometry::shapes::area;

function main() ~> I32 { 0 }

import census::count;
",
    )]);
    let ast = project.lower();
    let main = module(&ast, "main");
    let imports: Vec<&Import> = ast.imports(main).map(|(_, import)| import).collect();
    let [point, area, count] = imports[..] else {
        panic!("three imports expected");
    };

    let segments = |import: &Import| -> Vec<(String, String)> {
        import
            .segments()
            .iter()
            .map(|segment| {
                (
                    segment.text().to_owned(),
                    project.text(span(segment.provenance())).to_owned(),
                )
            })
            .collect()
    };
    assert_eq!(
        segments(point),
        [
            ("shapes".to_owned(), "shapes".to_owned()),
            ("Point".to_owned(), "Point".to_owned())
        ]
    );
    assert_eq!(
        segments(area)
            .into_iter()
            .map(|(text, _)| text)
            .collect::<Vec<_>>(),
        ["geometry", "shapes", "area"]
    );
    let spans: Vec<&str> = ast
        .imports(main)
        .map(|(id, _)| project.text(span(ast.provenance(id).unwrap())))
        .collect();
    assert_eq!(
        spans,
        [
            "import shapes::Point;",
            "import geometry::shapes::area;",
            "import census::count;"
        ]
    );

    for import in [point, area, count] {
        assert!(!import.is_erroneous());
    }
    assert!(!point.is_after_declaration());
    assert!(!area.is_after_declaration());
    // `E0021`: still an import, marked for name resolution.
    assert!(count.is_after_declaration());
}

#[test]
fn an_import_after_a_compile_time_block_class_or_extern_function_is_after_a_declaration() {
    for declaration in [
        "comptime { }",
        "class P { }",
        "unsafe extern function f() ~> I32;",
        "export class P { }",
    ] {
        let text = format!("import a::b;\n{declaration}\nimport c::d;\n");
        let project = Project::new(&[("main", &text)]);
        let ast = project.lower();
        let after: Vec<bool> = ast
            .imports(module(&ast, "main"))
            .map(|(_, import)| import.is_after_declaration())
            .collect();
        assert_eq!(after, [false, true], "{declaration}");
    }
    // Stray tokens and a `comptime` without a body are no declarations.
    let project = Project::new(&[("main", "42 comptime ;\nimport a::b;\n")]);
    let ast = project.lower();
    let (_, import) = ast.imports(module(&ast, "main")).next().unwrap();
    assert!(!import.is_after_declaration());
    assert!(!import.is_erroneous());
}

#[test]
fn imports_with_syntax_errors_are_erroneous() {
    let cases = [
        ("import shapes::*;", vec!["shapes"]),
        ("import shapes::Point as P;", vec!["shapes", "Point"]),
        ("import shapes::{Point, Line};", vec!["shapes"]),
        ("export import shapes::Point;", vec!["shapes", "Point"]),
        ("import ;", vec![]),
        ("import shapes::;", vec!["shapes"]),
        ("import shapes::Point", vec!["shapes", "Point"]),
        ("import shapes Point;", vec!["shapes"]),
        ("import shapes::Point 42;", vec!["shapes", "Point"]),
    ];
    for (text, expected) in cases {
        let project = Project::new(&[("main", text)]);
        assert!(
            !project.modules[0].2.diagnostics().is_empty(),
            "{text} should have a syntax error"
        );
        let ast = project.lower();
        let imports: Vec<&Import> = ast
            .imports(module(&ast, "main"))
            .map(|(_, import)| import)
            .collect();
        let [import] = imports[..] else {
            panic!("{text}: one import expected");
        };
        assert!(import.is_erroneous(), "{text}");
        assert!(!import.is_after_declaration(), "{text}");
        let segments: Vec<&str> = import.segments().iter().map(Ident::text).collect();
        assert_eq!(segments, expected, "{text}");
    }
    // Comments inside a valid import are trivia.
    let project = Project::new(&[("main", "import shapes:: /* c */ Point; // t\n")]);
    assert!(project.modules[0].2.diagnostics().is_empty());
    let ast = project.lower();
    let (_, import) = ast.imports(module(&ast, "main")).next().unwrap();
    assert!(!import.is_erroneous());
}

#[test]
fn exported_declarations_have_the_span_of_export() {
    let text = "export function f() ~> I32 { 0 }
export class P {
    export function g() ~> I32 { 0 }
}
export unsafe extern function putchar(c: I32) ~> I32;
function h() ~> I32 { 0 }
class Q { }
unsafe extern function puts(s: I32) ~> I32;
export comptime { }
";
    let project = Project::new(&[("main", text)]);
    let ast = project.lower();
    let main = module(&ast, "main");
    let export_text = |export: Option<Span>| export.map(|span| project.text(span).to_owned());

    let functions: Vec<_> = ast
        .functions(main)
        .map(|(_, function)| export_text(function.export_span()))
        .collect();
    assert_eq!(functions, [Some("export".to_owned()), None]);
    let (f, _) = ast.functions(main).next().unwrap();
    assert!(ast.function(f).unwrap().is_exported());
    let first_export = ast.function(f).unwrap().export_span().unwrap();
    assert_eq!(u32::from(first_export.range().start()), 0);

    let classes: Vec<_> = ast
        .classes(main)
        .map(|(_, class)| (class.is_exported(), export_text(class.export_span())))
        .collect();
    assert_eq!(classes, [(true, Some("export".to_owned())), (false, None)]);
    // `export` on a member is a syntax error and is not represented.
    let (p, class) = ast.classes(main).next().unwrap();
    assert_eq!(ast.decl_name(p.into()).unwrap().text(), "P");
    let [backseat_ast::MemberId::Function(g)] = class.members()[..] else {
        panic!("one static function expected");
    };
    assert!(!ast.function(g).unwrap().is_exported());

    let externs: Vec<_> = ast
        .extern_functions(main)
        .map(|(_, function)| (function.is_exported(), export_text(function.export_span())))
        .collect();
    assert_eq!(externs, [(true, Some("export".to_owned())), (false, None)]);
    // `export comptime` is a syntax error; the block is lowered as a block.
    assert_eq!(ast.comptime_blocks(main).count(), 1);
}

#[test]
fn the_export_flag_is_a_builder_of_the_declaration_nodes() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "export").unwrap();
    let export = Span::new(file, TextRange::new(0.into(), 6.into()));
    let declared = Class::declared(None, Vec::new());
    assert!(!declared.is_exported());
    assert_eq!(
        declared.with_export(Some(export)).export_span(),
        Some(export)
    );
    // An anonymous class is never exported.
    let anonymous = Class::anonymous(Vec::new()).with_export(Some(export));
    assert!(!anonymous.is_exported());
}

#[test]
fn injected_declarations_have_no_export_and_injected_imports_are_not_lowered() {
    let text = "comptime { inject(`{ export function f() ~> I32 { 0 } import a::b; }`); }";
    let project = Project::new(&[("main", text)]);
    let mut ast = project.lower();
    let main = module(&ast, "main");
    let (block, _) = ast.comptime_blocks(main).next().unwrap();
    let tokens = literal(&ast, block);
    let file = project.modules[0].1;
    let injected = parse_tokens(
        file,
        tokens.tokens()[0].span().range().start(),
        tokens
            .tokens()
            .iter()
            .map(|token| (token.kind(), token.text())),
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    // `export` and the import are syntax errors in injected code.
    assert_eq!(injected.diagnostics().len(), 2);
    let call = span(ast.provenance(block).unwrap());
    let imports = ast.imports(main).count();
    let decls = lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    let [DeclId::Function(f)] = decls[..] else {
        panic!("one function expected");
    };
    assert!(!ast.function(f).unwrap().is_exported());
    assert_eq!(ast.imports(main).count(), imports);
    // Detached until the caller inserts it into the module of the
    // injecting unit.
    assert_eq!(ast.module_of(f), None);
    ast.begin(first_module(&ast)).unwrap();
    ast.insert_decl(f.into(), DeclPosition::After(block.into()))
        .unwrap();
    ast.commit().unwrap();
    assert_eq!(ast.module_of(f), Some(main));
}

/// The token-sequence literal of the first statement of `block`, a call
/// `inject(literal)`.
fn literal(ast: &Ast, block: backseat_ast::ComptimeBlockId) -> TokenSequence {
    let body = ast
        .block(ast.comptime_block(block).unwrap().body())
        .unwrap();
    let Some(Expr::Call { args, .. }) = ast.expr(ast.stmt(body.statements()[0]).unwrap().expr())
    else {
        panic!("a call expected");
    };
    let Some(Expr::TokenSequence(tokens)) = ast.expr(args.as_slice()[0]) else {
        panic!("a literal expected");
    };
    tokens.clone()
}

#[test]
fn declarations_are_inserted_into_the_named_module() {
    let project = three_modules();
    let mut ast = project.lower();
    let [census, main, shapes] = ["census", "main", "shapes"].map(|path| module(&ast, path));
    let count = function(&ast, census, "count");
    let origin_x = function(&ast, shapes, "origin_x");
    let at_end = copy_of(&mut ast, count);
    let after = copy_of(&mut ast, count);

    ast.begin(first_module(&ast)).unwrap();
    ast.insert_decl(at_end.into(), DeclPosition::End(main))
        .unwrap();
    ast.insert_decl(after.into(), DeclPosition::After(origin_x.into()))
        .unwrap();
    ast.commit().unwrap();

    assert_eq!(ast.decls(main).last(), Some(DeclId::from(at_end)));
    assert_eq!(ast.parent(at_end), Some(NodeId::Module(main)));
    assert_eq!(ast.decls(shapes).last(), Some(DeclId::from(after)));
    assert_eq!(ast.parent(after), Some(NodeId::Module(shapes)));
    assert!(
        ast.decls(census)
            .all(|decl| decl != at_end.into() && decl != after.into())
    );

    // A declaration moves within its module only.
    ast.begin(first_module(&ast)).unwrap();
    assert_eq!(
        ast.move_decl(at_end.into(), DeclPosition::End(census)),
        Err(AstError::OtherModule {
            node: at_end.into()
        })
    );
    assert_eq!(
        ast.move_decl(at_end.into(), DeclPosition::Before(count.into())),
        Err(AstError::OtherModule {
            node: at_end.into()
        })
    );
    // Removed from one module, it can be inserted into another.
    ast.remove_decl(at_end.into()).unwrap();
    assert_eq!(ast.module_of(at_end), None);
    ast.insert_decl(at_end.into(), DeclPosition::Before(count.into()))
        .unwrap();
    assert_eq!(ast.module_of(at_end), Some(census));
    assert_eq!(ast.decls(census).next(), Some(DeclId::from(at_end)));
    ast.commit().unwrap();
}

/// The provenance of `function`, for nodes built by a test.
fn provenance(ast: &Ast, function: backseat_ast::FunctionId) -> Provenance {
    ast.provenance(function).unwrap().clone()
}

#[test]
fn a_position_in_an_unknown_module_is_rejected() {
    let project = three_modules();
    let mut ast = project.lower();
    // A module ID of another store with more modules.
    let mut other = Ast::new();
    let root = ast.provenance(module(&ast, "main")).unwrap().clone();
    for name in ["a", "b", "c", "d"] {
        other
            .add_module(ModulePath::new([name]), root.clone())
            .unwrap();
    }
    let unknown = other.modules().last().unwrap();
    assert!(ast.module_path(unknown).is_none());
    let main = module(&ast, "main");
    let (block, _) = ast.comptime_blocks(main).next().unwrap();
    ast.begin(first_module(&ast)).unwrap();
    ast.remove_decl(block.into()).unwrap();
    assert_eq!(
        ast.insert_decl(block.into(), DeclPosition::End(unknown)),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert_eq!(ast.decls(unknown).count(), 0);
    assert_eq!(ast.imports(unknown).count(), 0);
    assert_eq!(ast.functions(unknown).count(), 0);
    assert_eq!(ast.provenance(unknown), None);
    assert_eq!(ast.module_of(unknown), None);
    ast.roll_back().unwrap();
}

#[test]
fn a_transaction_that_edits_one_module_leaves_the_others_unchanged() {
    let project = three_modules();
    let mut ast = project.lower();
    let before = ast.clone();
    let [census, main, shapes] = ["census", "main", "shapes"].map(|path| module(&ast, path));
    let others = |ast: &Ast| {
        [census, shapes].map(|module| {
            (
                ast.decls(module).collect::<Vec<_>>(),
                ast.imports(module)
                    .map(|(id, import)| (id, import.clone()))
                    .collect::<Vec<_>>(),
            )
        })
    };
    let untouched = others(&ast);

    let main_function = function(&ast, main, "main");
    let (block, _) = ast.comptime_blocks(main).next().unwrap();
    ast.begin(first_module(&ast)).unwrap();
    ast.move_decl(block.into(), DeclPosition::Before(main_function.into()))
        .unwrap();
    ast.remove_decl(main_function.into()).unwrap();
    assert_eq!(others(&ast), untouched);
    assert_eq!(ast.decls(main).collect::<Vec<_>>(), [DeclId::from(block)]);
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, Vec::<DeclId>::new());
    assert_eq!(ast, before);

    ast.begin(first_module(&ast)).unwrap();
    ast.remove_decl(main_function.into()).unwrap();
    ast.commit().unwrap();
    assert_eq!(others(&ast), untouched);
    assert_eq!(ast.decls(main).collect::<Vec<_>>(), [DeclId::from(block)]);
}

#[test]
fn a_rollback_detaches_the_inserted_declarations_of_every_module_in_module_path_order() {
    let project = three_modules();
    let mut ast = project.lower();
    let [census, main, shapes] = ["census", "main", "shapes"].map(|path| module(&ast, path));
    let in_shapes = function(&ast, shapes, "origin_x");
    let in_census = function(&ast, census, "count");
    let (block, _) = ast.comptime_blocks(main).next().unwrap();
    let before = ast.clone();

    ast.begin(first_module(&ast)).unwrap();
    ast.remove_decl(in_shapes.into()).unwrap();
    ast.remove_decl(in_census.into()).unwrap();
    // Inserted into the other module: the later module first.
    ast.insert_decl(in_census.into(), DeclPosition::End(shapes))
        .unwrap();
    ast.insert_decl(in_shapes.into(), DeclPosition::After(block.into()))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    // Both were attached before the transaction, so neither is detached by
    // the rollback; the store is as before.
    assert_eq!(rolled_back.detached, Vec::<DeclId>::new());
    assert_eq!(ast, before);

    // Declarations allocated in the transaction are reported in module-path
    // order: `census` before `shapes`.
    ast.begin(first_module(&ast)).unwrap();
    let first = copy_of(&mut ast, in_shapes);
    let second = copy_of(&mut ast, in_census);
    ast.insert_decl(first.into(), DeclPosition::End(shapes))
        .unwrap();
    ast.insert_decl(second.into(), DeclPosition::End(census))
        .unwrap();
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(
        rolled_back.detached,
        [DeclId::from(second), DeclId::from(first)]
    );
    assert_eq!(ast.parent(first), None);
    assert_eq!(ast.parent(second), None);
}

/// A detached function without a name, `() ~> Unit { unit }`, with the
/// provenance of `like`.
fn copy_of(ast: &mut Ast, like: backseat_ast::FunctionId) -> backseat_ast::FunctionId {
    let source = provenance(ast, like);
    let params = ast
        .alloc_param_list(backseat_ast::ParamList::new(), source.clone())
        .unwrap();
    let return_type = ast
        .alloc_type_expr(backseat_ast::TypeExpr::Name("Unit".into()), source.clone())
        .unwrap();
    let tail = ast.alloc_expr(Expr::Unit, source.clone()).unwrap();
    let body = ast
        .alloc_block(backseat_ast::Block::new(Some(tail)), source.clone())
        .unwrap();
    ast.alloc_function(Function::new(None, params, return_type, body), source)
        .unwrap()
}

#[test]
fn a_single_file_is_a_project_with_one_module_whose_path_is_empty() {
    let mut sources = SourceMap::new();
    let text = "import shapes::Point;\nexport function main() ~> I32 { 0 }\ncomptime { }\n";
    let file = sources.add("main.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let single = lower(&parse).unwrap();
    let project = lower_project([(ModulePath::empty(), &parse)]).unwrap();
    assert_eq!(single, project);
    let modules: Vec<ModuleId> = single.modules().collect();
    let [module] = modules[..] else {
        panic!("one module expected");
    };
    assert_eq!(module.to_string(), "module0");
    assert!(single.module_path(module).unwrap().is_empty());
    assert_eq!(single.module_by_path(&ModulePath::empty()), Some(module));
    // The dump of a single file has no heading.
    let dump = single.dump(&LineIndex::new(text).unwrap());
    assert!(dump.starts_with("file @ file #0 0..71\n  import: import0 shapes::Point @ 0..21\n"));
    assert!(dump.contains("\n  function: fn0 export @ 22..57\n"));
    assert!(!dump.contains("// module"));
}

#[test]
fn modules_are_added_with_unique_paths_outside_transactions() {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", "").unwrap();
    let root = Provenance::Source(Span::new(file, TextRange::default()));
    let mut ast = Ast::default();
    assert_eq!(ast.modules().count(), 0);
    let b = ast
        .add_module(ModulePath::new(["b"]), root.clone())
        .unwrap();
    let a = ast
        .add_module(ModulePath::new(["a"]), root.clone())
        .unwrap();
    // Listed in module-path order, numbered in the order of the calls.
    assert_eq!(ast.modules().collect::<Vec<_>>(), [a, b]);
    assert_eq!((a.index(), b.index()), (1, 0));
    assert_eq!(
        ast.add_module(ModulePath::new(["b"]), root.clone()),
        Err(AstError::ModuleExists { module: b })
    );
    assert_eq!(
        AstError::ModuleExists { module: b }.to_string(),
        "module0 already has this module path"
    );
    assert_eq!(ast.modules().count(), 2);

    let import = ast
        .add_import(a, Import::new(Vec::new()), root.clone())
        .unwrap();
    assert_eq!(ast.import(import), Some(&Import::new(Vec::new())));
    assert_eq!(ast.provenance(import), Some(&root));

    ast.begin(first_module(&ast)).unwrap();
    assert_eq!(
        ast.add_module(ModulePath::new(["c"]), root.clone()),
        Err(AstError::TransactionActive)
    );
    assert_eq!(
        ast.add_import(a, Import::erroneous(Vec::new()), root.clone()),
        Err(AstError::TransactionActive)
    );
    ast.commit().unwrap();

    // A building method on a module that does not exist.
    let mut other = Ast::new();
    for name in ["x", "y", "z"] {
        other
            .add_module(ModulePath::new([name]), root.clone())
            .unwrap();
    }
    let unknown = other.modules().last().unwrap();
    assert_eq!(
        ast.add_import(unknown, Import::new(Vec::new()), root.clone()),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    let tail = ast.alloc_expr(Expr::Unit, root.clone()).unwrap();
    let body = ast
        .alloc_block(backseat_ast::Block::new(Some(tail)), root.clone())
        .unwrap();
    assert_eq!(
        ast.add_comptime_block(unknown, backseat_ast::ComptimeBlock::new(body), root),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    // The body stays detached.
    assert_eq!(ast.parent(body), None);
    assert_eq!(
        AstError::OtherModule {
            node: NodeId::Module(a)
        }
        .to_string(),
        "module1 cannot be moved into another module"
    );
    assert_eq!(NodeKind::Module.to_string(), "modules");
    assert_eq!(NodeKind::Import.to_string(), "imports");
}

#[test]
fn a_module_without_a_display_has_a_heading_without_a_file() {
    let project = Project::new(&[("b", "comptime { }\n"), ("a", "import b::c;\n")]);
    let ast = project.lower();
    let dump = ast.dump_project(|_| None, |_| Some("committed".to_owned()), |_| Vec::new());
    assert_eq!(
        dump,
        "// module a
file @ file #1 0..13
  import: import0 b::c @ 0..12

// module b
file @ file #0 0..13
  comptime block: comptime0 b::comptime@?:? @ 0..12 committed
    body: block0 @ 9..12
"
    );
}

/// The first module of `ast` in module-path order, whose transaction a
/// test begins.
fn first_module(ast: &Ast) -> ModuleId {
    ast.modules().next().unwrap()
}

#[test]
fn each_module_has_at_most_one_open_transaction() {
    // The block of a module that another module's block requested runs in
    // its own transaction while the requester's is open (decision 0025,
    // §14): transactions of different modules nest, those of one module
    // don't.
    let project = three_modules();
    let mut ast = project.lower();
    let [census, main, shapes] = ["census", "main", "shapes"].map(|path| module(&ast, path));
    let count = function(&ast, census, "count");
    let origin_x = function(&ast, shapes, "origin_x");

    ast.begin(main).unwrap();
    let in_main = copy_of(&mut ast, count);
    ast.insert_decl(in_main.into(), DeclPosition::End(main))
        .unwrap();
    ast.begin(shapes).unwrap();
    assert_eq!(ast.begin(shapes), Err(AstError::TransactionActive));
    assert_eq!(ast.begin(main), Err(AstError::TransactionActive));
    assert_eq!(
        ast.transaction_modules().collect::<Vec<_>>(),
        [main, shapes]
    );
    // The edits go to the innermost transaction; an allocation in it may
    // not adopt a node allocated in the outer one.
    let in_shapes = copy_of(&mut ast, origin_x);
    ast.insert_decl(in_shapes.into(), DeclPosition::End(shapes))
        .unwrap();
    ast.commit().unwrap();
    assert_eq!(ast.transaction_modules().collect::<Vec<_>>(), [main]);
    assert!(ast.in_transaction());

    // The outer rollback undoes its own edits and keeps those of the
    // transaction that committed inside it.
    let rolled_back = ast.roll_back().unwrap();
    assert_eq!(rolled_back.detached, [DeclId::from(in_main)]);
    assert!(!ast.in_transaction());
    assert_eq!(ast.module_of(in_main), None);
    assert_eq!(ast.module_of(in_shapes), Some(shapes));
    assert_eq!(ast.decls(shapes).last(), Some(DeclId::from(in_shapes)));

    // A rollback of the inner transaction leaves the outer one open with
    // its edits.
    ast.begin(main).unwrap();
    let again = copy_of(&mut ast, count);
    ast.insert_decl(again.into(), DeclPosition::End(main))
        .unwrap();
    ast.begin(census).unwrap();
    ast.remove_decl(count.into()).unwrap();
    let inner = ast.roll_back().unwrap();
    assert_eq!(inner.detached, Vec::<DeclId>::new());
    assert_eq!(ast.module_of(count), Some(census));
    assert_eq!(ast.transaction_modules().collect::<Vec<_>>(), [main]);
    ast.commit().unwrap();
    assert_eq!(ast.module_of(again), Some(main));
    assert_eq!(ast.commit(), Err(AstError::NoTransaction));
}

#[test]
fn a_transaction_of_an_unknown_module_is_rejected() {
    let project = three_modules();
    let mut ast = project.lower();
    let mut other = Ast::new();
    let root = ast.provenance(module(&ast, "main")).unwrap().clone();
    for name in ["a", "b", "c", "d"] {
        other
            .add_module(ModulePath::new([name]), root.clone())
            .unwrap();
    }
    let unknown = other.modules().last().unwrap();
    assert_eq!(
        ast.begin(unknown),
        Err(AstError::UnknownNode {
            node: unknown.into()
        })
    );
    assert!(!ast.in_transaction());
}

#[test]
fn block_names_are_qualified_by_the_module_path() {
    let project = three_modules();
    let ast = project.lower();
    let main = module(&ast, "main");
    let (block, _) = ast.comptime_blocks(main).next().unwrap();
    let lines = LineIndex::new(MAIN).unwrap();
    assert_eq!(ast.comptime_block_name(block, &lines), "main::comptime@8:1");
    assert_eq!(
        ast.qualified_name(block, "type@1:1".to_owned()),
        "main::type@1:1"
    );
    // A single file's module has the empty path: no qualification.
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", MAIN).unwrap();
    let single = lower(&parse(file, MAIN).unwrap()).unwrap();
    let module = single.modules().next().unwrap();
    let (block, _) = single.comptime_blocks(module).next().unwrap();
    assert_eq!(single.comptime_block_name(block, &lines), "comptime@8:1");
}
