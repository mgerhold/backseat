//! Tests of BIR construction: BIR dumps of error-free files compared with
//! reviewed `insta` snapshots in `tests/snapshots/`, source spans, files
//! without BIR and memoization. ASTs are built by parsing and lowering
//! source text. Every built program is checked with the BIR validator.
//!
//! Lowering the built BIR to LLVM IR is checked end to end by the driver
//! tests (#79), so this crate does not depend on the LLVM backend.
#![cfg(test)]

use backseat_ast::{
    Ast, Block, DeclId, Expr, Function, Ident, ParamList, Provenance, TypeExpr, lower,
};
use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::Diagnostics;
use backseat_ir::{FuncId, Program, StatementKind, TerminatorKind};
use backseat_sema::{BirBuildError, CheckedBir, CheckedFunctionBir, Database, Definition};

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// A chain of calls through several functions, each called before its
/// definition.
const CALL_CHAIN: &str = "\
function main() ~> I32 { three() }
function three() ~> I32 { two() }
function two() ~> I32 { one() }
function one() ~> I32 { 0x2A }
";

/// Integer literals in every base, with digit separators and at the limits
/// of the range of `I32`.
const LITERALS: &str = "\
function decimal() ~> I32 { 42 }
function hexadecimal() ~> I32 { 0x2a }
function octal() ~> I32 { 0o52 }
function binary() ~> I32 { 0b10_1010 }
function zero() ~> I32 { 0 }
function max_decimal() ~> I32 { 2_147_483_647 }
function max_hexadecimal() ~> I32 { 0x7FFF_FFFF }
function leading_zeros() ~> I32 { 0x0000_0001 }
function main() ~> I32 { decimal() }
";

/// The reference program of #244 (decision 0017, Examples, `examples/hi.bs`).
const FIRST_OUTPUT: &str = "\
unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
";

/// Unsafe blocks in every position: as the body of a helper without a tail, as a statement, as
/// an argument, nested, and inside a transfer; an extern function returning `Unit`, and an
/// extern function named without a call.
const UNSAFE_BLOCKS: &str = "\
unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

unsafe extern function flush() ~> Unit;

function answer() ~> I32 {
    unsafe { 42 }
}

function main() ~> I32 {
    print(72);
    unsafe { flush(); };
    putchar;
    unsafe { putchar(unsafe { unsafe { comptime answer() } }) }
}
";

/// The differential fixture of decision 0017 (Examples): parameters at runtime and at compile
/// time.
const PICK: &str = "\
function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
";

/// Parameters of type `Unit`, parameters passed on as arguments, a parameter as the value of an
/// expression statement, and arguments that are calls, evaluated from left to right.
const PARAMETERS: &str = "\
function second(u: Unit, x: I32) ~> I32 {
    u;
    x
}

function nothing(x: I32) ~> Unit {
    x;
}

function forward(u: Unit, x: I32) ~> I32 {
    second(u, x)
}

function main() ~> I32 {
    forward(nothing(1), second(unit, comptime forward(unit, 42)))
}
";

/// A parsed and lowered file with its database.
struct Analyzed {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The database whose input is the file's AST.
    db: Database,
    /// The number of syntax diagnostics.
    syntax_errors: usize,
}

impl Analyzed {
    /// Parses and lowers `text` into a new database.
    fn new(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let syntax_errors = parse.diagnostics().len();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        Self {
            sources,
            db,
            syntax_errors,
        }
    }

    /// Parses and lowers the error-free file `text` and returns it with its
    /// BIR program, which must pass the validator.
    fn error_free(text: &str) -> (Self, Program) {
        let analyzed = Self::new(text);
        assert_eq!(analyzed.syntax_errors, 0, "{text}");
        assert!(
            analyzed.db.diagnostics().unwrap().is_empty(),
            "{text}: {:#?}",
            analyzed.db.diagnostics().unwrap()
        );
        let CheckedBir::Built(runtime) = analyzed.db.bir().unwrap() else {
            panic!("{text} should have BIR: {:?}", analyzed.db.bir().unwrap());
        };
        assert_eq!(runtime.validate(), Ok(()));
        let program = analyzed.complete(runtime);
        assert_eq!(program.validate(), Ok(()));
        (analyzed, program)
    }

    /// The program of every function of the file: the runtime program `runtime` of
    /// [`Database::bir`], which holds `main` and the functions it reaches at runtime with their
    /// IDs of the analysis (decision 0033-core-library-and-prelude, §14), with the checked BIR
    /// of every other function ([`Database::function_bir`]) inserted at its ID, so that these
    /// tests see the BIR construction of every function of the file. The functions with BIR are
    /// numbered from `fn0` without gaps in the analysis; `core`'s transformers follow them and
    /// are left out.
    fn complete(&self, runtime: &Program) -> Program {
        let mut program = runtime.clone();
        let mut index = 0;
        loop {
            let id = FuncId::new(index);
            if let Some(function) = self.db.function_of(id).unwrap() {
                if program.function(id).is_none() {
                    let CheckedFunctionBir::Built(bir) = self.db.function_bir(function).unwrap()
                    else {
                        panic!("{id} should have BIR");
                    };
                    if !bir.name().starts_with("core::") {
                        program.insert_function(id, (*bir).clone()).unwrap();
                    }
                }
            } else if self.db.extern_function_of(id).unwrap().is_none() {
                return program;
            }
            index += 1;
        }
    }

    /// The source text of `span`.
    fn text(&self, span: Option<Span>) -> &str {
        self.sources.resolve(span.expect("a span")).unwrap()
    }
}

/// The BIR dump of the error-free file `text`.
fn dump(text: &str) -> String {
    Analyzed::error_free(text).1.dump()
}

#[test]
fn reference_program_dump() {
    insta::assert_snapshot!(dump(REFERENCE_PROGRAM));
}

#[test]
fn call_chain_dump() {
    insta::assert_snapshot!(dump(CALL_CHAIN));
}

#[test]
fn literals_dump() {
    insta::assert_snapshot!(dump(LITERALS));
}

#[test]
fn functions_follow_declaration_order_and_names() {
    let (analyzed, program) = Analyzed::error_free(CALL_CHAIN);
    let names: Vec<_> = program
        .functions()
        .map(|(_, function)| function.name())
        .collect();
    assert_eq!(names, ["main", "three", "two", "one"]);
    assert_eq!(analyzed.db.declared_functions().unwrap().len(), names.len());
}

#[test]
fn instructions_carry_source_spans() {
    let (analyzed, program) = Analyzed::error_free(REFERENCE_PROGRAM);
    let [(_, answer), (_, main)] = program.functions().collect::<Vec<_>>()[..] else {
        panic!("expected two functions");
    };

    // `answer`: the literal is assigned to the return place and returned.
    let [(_, block)] = answer.blocks().collect::<Vec<_>>()[..] else {
        panic!("expected one block");
    };
    let [statement] = &block.statements[..] else {
        panic!("expected one statement");
    };
    assert!(matches!(statement.kind, StatementKind::Assign { .. }));
    assert_eq!(analyzed.text(statement.span), "42");
    let terminator = block.terminator.as_ref().unwrap();
    assert_eq!(terminator.kind, TerminatorKind::Return);
    assert_eq!(analyzed.text(terminator.span), "42");

    // `main`: the call and the return of its result both cover the call.
    let [(_, call), (_, exit)] = main.blocks().collect::<Vec<_>>()[..] else {
        panic!("expected two blocks");
    };
    let call = call.terminator.as_ref().unwrap();
    assert!(matches!(call.kind, TerminatorKind::Call { .. }));
    assert_eq!(analyzed.text(call.span), "answer()");
    let exit = exit.terminator.as_ref().unwrap();
    assert_eq!(exit.kind, TerminatorKind::Return);
    assert_eq!(analyzed.text(exit.span), "answer()");
}

#[test]
fn files_with_semantic_diagnostics_have_no_bir() {
    for text in [
        // Missing `main` (E0001).
        "function answer() ~> I32 { 42 }",
        // Duplicate function (E0004).
        "function main() ~> I32 { 1 }\nfunction main() ~> I32 { 2 }",
        // Unresolved name (E0005).
        "function main() ~> I32 { answer() }",
        // Unknown type (E0006).
        "function main() ~> i32 { 42 }",
        // Type as value (E0008).
        "function main() ~> I32 { I32 }",
        // Literal out of range (E0009).
        "function main() ~> I32 { 0x8000_0000 }",
        // Wrong argument count (E0010).
        "function main() ~> I32 { main(1) }",
        // Not callable (E0011).
        "function main() ~> I32 { 42() }",
        // Mismatched types (E0012).
        "function main() ~> I32 { main }",
        // Missing tail expression (E0013).
        "function main() ~> I32 {}",
        // An error in a function other than `main`.
        "function main() ~> I32 { 1 }\nfunction other() ~> I32 { missing }",
    ] {
        let analyzed = Analyzed::new(text);
        assert_eq!(analyzed.syntax_errors, 0, "{text}");
        assert!(
            !analyzed.db.semantic_diagnostics().unwrap().is_empty(),
            "{text}"
        );
        assert!(analyzed.db.has_errors().unwrap(), "{text}");
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors, "{text}");
    }
}

#[test]
fn files_with_syntax_diagnostics_have_no_bir() {
    for text in [
        // A malformed literal becomes an error node.
        "function main() ~> I32 { 0x }",
        // A malformed callee.
        "function main() ~> I32 { 0x() }",
        // A function without a name.
        "function main() ~> I32 { 1 }\nfunction () ~> I32 { 2 }",
        // A missing return type.
        "function main() ~> { 1 }",
        // A malformed argument list.
        "function main() ~> I32 { main(,) }",
        // A parameter without a type has the error type.
        "function f(x) ~> I32 { 42 }\nfunction main() ~> I32 { 0 }",
        // The parser reports the empty statement.
        "function main() ~> I32 { ; 42 }",
    ] {
        let analyzed = Analyzed::new(text);
        assert!(analyzed.syntax_errors > 0, "{text}");
        assert_eq!(
            analyzed.db.semantic_diagnostics().unwrap(),
            [],
            "{text} should have no semantic diagnostics"
        );
        assert!(analyzed.db.has_errors().unwrap(), "{text}");
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors, "{text}");
    }
}

#[test]
fn error_nodes_without_syntax_diagnostics_are_internal_errors() {
    // An AST with an error node, given to the database without the syntax
    // diagnostics that belong to it.
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "").unwrap();
    let source = Provenance::Source(Span::new(
        file,
        TextRange::new(TextSize::new(0), TextSize::new(0)),
    ));
    let mut ast = Ast::new();
    let module = ast
        .add_module(backseat_base::ModulePath::empty(), source.clone())
        .unwrap();
    let tail = ast.alloc_expr(Expr::Error, source.clone()).unwrap();
    let body = ast
        .alloc_block(Block::new(Some(tail)), source.clone())
        .unwrap();
    let params = ast
        .alloc_param_list(ParamList::new(), source.clone())
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.clone())
        .unwrap();
    let name = Ident::new("main", source.clone());
    ast.add_function(
        module,
        Function::new(Some(name), params, return_type, body),
        source,
    )
    .unwrap();

    let db = Database::new("", ast, Diagnostics::new());
    assert_eq!(db.diagnostics().unwrap(), []);
    assert_eq!(
        db.bir().unwrap(),
        CheckedBir::InternalError(BirBuildError::ErrorRecoveryArtifact { node: tail.into() })
    );
}

#[test]
fn first_output_dump() {
    // The reference program of #244 (decision 0017, Examples): the extern declaration is `fn0`
    // in the program table, and the unsafe block is built in place.
    insta::assert_snapshot!(dump(FIRST_OUTPUT));
}

#[test]
fn unsafe_blocks_dump() {
    // Unsafe blocks as statements, arguments, nested, without a tail and in a compile-time
    // context; an extern function returning `Unit` and named without a call.
    insta::assert_snapshot!(dump(UNSAFE_BLOCKS));
}

#[test]
fn extern_functions_are_numbered_with_the_functions_in_declaration_order() {
    let (analyzed, program) = Analyzed::error_free(UNSAFE_BLOCKS);
    let names: Vec<_> = (0..5)
        .map(|index| {
            let id = FuncId::new(index);
            match (program.function(id), program.extern_function(id)) {
                (Some(function), None) => format!("function {}", function.name()),
                (None, Some(function)) => format!("extern {}", function.name()),
                other => panic!("{id}: {other:?}"),
            }
        })
        .collect();
    assert_eq!(
        names,
        [
            "extern putchar",
            "function print",
            "extern flush",
            "function answer",
            "function main"
        ]
    );
    // The program table maps the IDs back to the declarations.
    let Some(Definition::ExternFunction(putchar)) = analyzed.db.lookup("putchar").unwrap() else {
        panic!("`putchar` is no extern function");
    };
    assert_eq!(
        analyzed.db.extern_function_of(FuncId::new(0)).unwrap(),
        Some(putchar)
    );
    assert_eq!(analyzed.db.function_of(FuncId::new(0)).unwrap(), None);
    assert_eq!(
        analyzed.db.extern_function_of(FuncId::new(1)).unwrap(),
        None
    );
    assert!(analyzed.db.function_of(FuncId::new(1)).unwrap().is_some());
    assert_eq!(
        analyzed.db.extern_function_of(FuncId::new(5)).unwrap(),
        None
    );
    // `declaration_of` finds both kinds, and the program names them.
    let Some(Definition::Function(print)) = analyzed.db.lookup("print").unwrap() else {
        panic!("`print` is no function");
    };
    assert_eq!(
        analyzed.db.declaration_of(FuncId::new(0)).unwrap(),
        Some(DeclId::ExternFunction(putchar))
    );
    assert_eq!(
        analyzed.db.declaration_of(FuncId::new(1)).unwrap(),
        Some(DeclId::Function(print))
    );
    // `core`'s five transformers follow the file's five functions.
    assert_eq!(analyzed.db.declaration_of(FuncId::new(10)).unwrap(), None);
    let program = analyzed.db.program().unwrap();
    let declared: Vec<_> = (0..5)
        .map(|index| {
            let decl = analyzed.db.declaration_of(FuncId::new(index)).unwrap();
            program.decl_name(decl.unwrap()).unwrap().text().to_owned()
        })
        .collect();
    assert_eq!(declared, ["putchar", "print", "flush", "answer", "main"]);
}

#[test]
fn pick_dump() {
    insta::assert_snapshot!(dump(PICK));
}

#[test]
fn parameters_dump() {
    insta::assert_snapshot!(dump(PARAMETERS));
}

#[test]
fn calls_of_functions_with_erroneous_parameter_types_have_no_bir() {
    // The signature of `f` has an error, which is reported once; the caller has no BIR, without a
    // diagnostic of its own.
    let analyzed = Analyzed::new(
        "function f(x: Bogus) ~> I32 { 0 }\nfunction g() ~> I32 { f(1) }\n\
         function main() ~> I32 { 0 }",
    );
    let codes: Vec<_> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code().unwrap().as_str())
        .collect();
    assert_eq!(codes, ["E0006"]);
    let [f, g, main] = *analyzed.db.declared_functions().unwrap() else {
        panic!("expected three functions");
    };
    for function in [f, g] {
        assert_eq!(
            analyzed.db.function_bir(function).unwrap(),
            CheckedFunctionBir::HasErrors
        );
    }
    assert!(matches!(
        analyzed.db.function_bir(main).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
}

#[test]
fn bir_is_memoized_per_revision() {
    let mut analyzed = Analyzed::new(REFERENCE_PROGRAM);
    let CheckedBir::Built(first) = analyzed.db.bir().unwrap() else {
        panic!("expected BIR");
    };
    let CheckedBir::Built(second) = analyzed.db.bir().unwrap() else {
        panic!("expected BIR");
    };
    assert!(std::ptr::eq(first, second));

    // Replacing the input discards the BIR.
    let text = "function main() ~> I32 { missing() }";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    analyzed
        .db
        .set_input(text, lower(&parse).unwrap(), parse.diagnostics().clone());
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn compile_time_blocks_are_not_part_of_the_program() {
    // The blocks run while the program is constructed; the program has only
    // the functions, and the blocks' units are listed as evaluation units.
    let analyzed =
        Analyzed::new("function main() ~> I32 { 0 }\n\ncomptime { main(); }\ncomptime { }\n");
    assert_eq!(analyzed.db.diagnostics().unwrap(), []);
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the file should be built");
    };
    assert_eq!(program.functions().count(), 1);
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .collect();
    assert_eq!(units, ["comptime@3:1", "comptime@4:1"]);
}

/// Token-sequence literals in functions that only compile-time code calls
/// (decision 0016-token-sequences-and-inject, §2).
const TOKEN_SEQUENCES: &str = "\
function make() ~> TokenSequence {
    `{ function answer() ~> I32 { 42 } }`
}

function emit() ~> Unit {
    `{ x }`;
    make();
}

function one() ~> I32 {
    `{ y }`;
    1
}

function main() ~> I32 {
    comptime let tokens = make();
    comptime let same = tokens;
    comptime let done = emit();
    comptime one()
}
";

#[test]
fn token_sequences_dump() {
    // Each literal is the constant of its handle, numbered in source order;
    // the bindings and the transfers leave nothing in `main`.
    insta::assert_snapshot!(dump(TOKEN_SEQUENCES));
}

#[test]
fn token_sequence_constants_resolve_to_their_literals() {
    let (analyzed, program) = Analyzed::error_free(TOKEN_SEQUENCES);
    let mut literals = Vec::new();
    for (_, function) in program.functions() {
        for (_, block) in function.blocks() {
            for statement in &block.statements {
                if let StatementKind::Assign {
                    value:
                        backseat_ir::Operand::Constant(backseat_ir::Constant::TokenSequence(handle)),
                    ..
                } = &statement.kind
                {
                    let literal = analyzed.db.token_sequence(*handle).unwrap().unwrap();
                    let ast = analyzed.db.ast();
                    assert!(matches!(ast.expr(literal), Some(Expr::TokenSequence(_))));
                    let span = ast.provenance(literal).unwrap().span();
                    // The statement carries the span of its literal.
                    assert_eq!(statement.span, span);
                    literals.push((handle.index(), analyzed.text(span)));
                }
            }
        }
    }
    assert_eq!(
        literals,
        [
            (0, "`{ function answer() ~> I32 { 42 } }`"),
            (1, "`{ x }`"),
            (2, "`{ y }`"),
        ]
    );
    // No literal has a further handle.
    let unused = backseat_sema::TokenSequenceHandle::new(3);
    assert_eq!(analyzed.db.token_sequence(unused).unwrap(), None);
}

/// Unit functions and expression statements of every kind (decision
/// 0013-compile-time-blocks, §3, §4).
const UNIT_AND_STATEMENTS: &str = "\
function nothing() ~> Unit {
}

function explicit() ~> Unit {
    unit
}

function effects() ~> Unit {
    answer();
    nothing();
    42;
    answer;
    unit;
    comptime answer();
}

function answer() ~> I32 {
    42
}

function main() ~> I32 {
    effects();
    comptime let value = explicit();
    nothing();
    answer()
}
";

#[test]
fn unit_and_statements_dump() {
    insta::assert_snapshot!(dump(UNIT_AND_STATEMENTS));
}

#[test]
fn statements_carry_source_spans() {
    let (analyzed, program) = Analyzed::error_free(UNIT_AND_STATEMENTS);
    let spans = |name: &str| {
        let (_, function) = program
            .functions()
            .find(|(_, function)| function.name() == name)
            .unwrap();
        function
            .blocks()
            .flat_map(|(_, block)| {
                block
                    .statements
                    .iter()
                    .map(|statement| statement.span)
                    .chain([block.terminator.as_ref().unwrap().span])
            })
            .map(|span| analyzed.text(span).to_owned())
            .collect::<Vec<_>>()
    };
    // A body without a tail expression assigns and returns the unit value
    // with the span of the body.
    assert_eq!(spans("nothing"), ["{\n}", "{\n}"]);
    assert_eq!(spans("explicit"), ["unit", "unit"]);
    // Each statement is built from its expression, without the `;`.
    assert_eq!(
        spans("effects"),
        [
            "answer()",
            "nothing()",
            "42",
            "answer",
            "unit",
            "comptime answer()",
            "{\n    answer();\n    nothing();\n    42;\n    answer;\n    unit;\n    comptime answer();\n}",
            "{\n    answer();\n    nothing();\n    42;\n    answer;\n    unit;\n    comptime answer();\n}",
        ]
    );
}

#[test]
fn the_runtime_program_holds_main_and_the_functions_it_reaches_with_their_ids() {
    // Decision 0033-core-library-and-prelude, §14: `helper` is called at compile time only,
    // `unused` and the extern `flush` nowhere, so the runtime program has gaps at their IDs.
    let text = "\
unsafe extern function flush() ~> Unit;
unsafe extern function putchar(c: I32) ~> I32;
function unused() ~> I32 { 1 }
function helper() ~> I32 { 2 }
function main() ~> I32 {
    unsafe { putchar(comptime helper()); };
    called()
}
function called() ~> I32 { 3 }
";
    let analyzed = Analyzed::new(text);
    let CheckedBir::Built(runtime) = analyzed.db.bir().unwrap() else {
        panic!("{:?}", analyzed.db.diagnostics().unwrap());
    };
    assert_eq!(runtime.validate(), Ok(()));
    let ids: Vec<String> = runtime.entries().map(|(id, _)| id.to_string()).collect();
    assert_eq!(ids, ["fn1", "fn4", "fn5"]);
    assert_eq!(
        runtime.extern_function(FuncId::new(1)).unwrap().name(),
        "putchar"
    );
    assert_eq!(runtime.function(FuncId::new(4)).unwrap().name(), "main");
    assert_eq!(runtime.function(FuncId::new(5)).unwrap().name(), "called");
    assert!(runtime.function(FuncId::new(3)).is_none());
    // `helper` ran at compile time: it is listed with its ID of the analysis.
    let called: Vec<(String, String)> = analyzed
        .db
        .functions_called_at_compile_time()
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|(id, function)| (id.to_string(), function.name().to_owned()))
        .collect();
    assert_eq!(called, [("fn3".to_owned(), "helper".to_owned())]);
}
