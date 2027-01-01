//! Tests of the checked BIR per function ([`Database::function_bir`]):
//! which errors block a function's BIR (decision record
//! 0010-interpreter-and-host-interface, §6), function IDs, memoization and
//! the assembly of the whole program from the functions' BIR.
#![cfg(test)]

use std::fmt::Write as _;

use std::rc::Rc;

use backseat_ast::{FunctionId, lower};
use backseat_base::SourceMap;
use backseat_diagnostics::DiagnosticCode;
use backseat_ir::{Constant, FuncId, Function, Operand, TerminatorKind};
use backseat_sema::{BirBuildError, CheckedBir, CheckedFunctionBir, Database};

/// A database whose input is the parsed and lowered file `text`.
fn database(text: &str) -> Database {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
}

/// The IDs of all functions of `db`, in declaration order, including
/// functions without a name and duplicates.
fn functions(db: &Database) -> Vec<FunctionId> {
    let ast = db.ast();
    let module = ast.modules().next().unwrap();
    ast.functions(module).map(|(id, _)| id).collect()
}

/// The built BIR of `function`, which must have BIR.
fn built(db: &Database, function: FunctionId) -> Rc<Function> {
    match db.function_bir(function).unwrap() {
        CheckedFunctionBir::Built(function) => function,
        other @ (CheckedFunctionBir::HasErrors | CheckedFunctionBir::InternalError(_)) => {
            panic!("{function} should have BIR: {other:?}")
        }
    }
}

/// Whether each function of `text`, in declaration order, has BIR.
fn has_bir(text: &str) -> Vec<bool> {
    let db = database(text);
    functions(&db)
        .into_iter()
        .map(|function| match db.function_bir(function).unwrap() {
            CheckedFunctionBir::Built(_) => true,
            CheckedFunctionBir::HasErrors => false,
            CheckedFunctionBir::InternalError(error) => panic!("{text}: {error}"),
        })
        .collect()
}

/// The callees of the calls in `function`, in block order.
fn callees(function: &Function) -> Vec<FuncId> {
    function
        .blocks()
        .filter_map(|(_, block)| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Call {
                callee: Operand::Constant(Constant::Function(callee)),
                ..
            } => Some(*callee),
            TerminatorKind::Return
            | TerminatorKind::Call { .. }
            | TerminatorKind::Intrinsic { .. }
            | TerminatorKind::Splice { .. }
            | TerminatorKind::Class { .. }
            | TerminatorKind::PathCall { .. } => None,
        })
        .collect()
}

#[test]
fn every_function_of_an_error_free_file_has_the_bir_of_the_program() {
    let db = database("function answer() ~> I32 { 42 }\nfunction main() ~> I32 { answer() }\n");
    let CheckedBir::Built(program) = db.bir().unwrap() else {
        panic!("expected BIR: {:?}", db.bir().unwrap());
    };
    let ids = functions(&db);
    assert_eq!(ids.len(), program.functions().count());
    let signatures: Vec<_> = program
        .functions()
        .map(|(_, function)| function.signature())
        .collect();
    for (id, (func_id, function)) in ids.into_iter().zip(program.functions()) {
        let own = built(&db, id);
        assert_eq!(*own, *function);
        assert_eq!(own.validate(func_id, &signatures), Ok(()));
    }
}

#[test]
fn errors_of_other_functions_do_not_block_a_function() {
    let text = "\
function answer() ~> I32 { missing }
function main() ~> I32 { answer() }
function other() ~> I32 { 7 }
";
    let db = database(text);
    let [answer, main, other] = functions(&db)[..] else {
        panic!("expected three functions");
    };
    // The error is in `answer`'s body; its callers and unrelated functions
    // still have BIR.
    assert_eq!(
        db.function_bir(answer).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    assert_eq!(callees(&built(&db, main)), [FuncId::new(0)]);
    assert_eq!(built(&db, other).name(), "other");
    // The whole file still has no BIR.
    assert_eq!(db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn semantic_errors_block_only_their_function() {
    for (text, expected) in [
        // Unresolved name (E0005).
        (
            "function main() ~> I32 { 1 }\nfunction f() ~> I32 { g() }",
            [true, false],
        ),
        // Literal out of range (E0009).
        (
            "function f() ~> I32 { 0x8000_0000 }\nfunction main() ~> I32 { 1 }",
            [false, true],
        ),
        // Mismatched types (E0012).
        (
            "function main() ~> I32 { 1 }\nfunction f() ~> I32 { f }",
            [true, false],
        ),
        // Missing tail expression (E0013): the label is the closing brace.
        (
            "function main() ~> I32 { 1 }\nfunction f() ~> I32 {}",
            [true, false],
        ),
        // Unknown return type (E0006) of `main`.
        (
            "function main() ~> i32 { 1 }\nfunction f() ~> I32 { 2 }",
            [false, true],
        ),
    ] {
        assert_eq!(has_bir(text), expected, "{text}");
    }
}

#[test]
fn syntax_errors_inside_a_function_block_only_that_function() {
    for (text, expected) in [
        // A malformed literal.
        (
            "function main() ~> I32 { 1 }\nfunction f() ~> I32 { 0x }\n",
            [true, false],
        ),
        // A malformed argument list.
        (
            "function main() ~> I32 { 1 }\nfunction f() ~> I32 { f(,) }\n",
            [true, false],
        ),
        // A function without a name.
        (
            "function main() ~> I32 { 1 }\nfunction () ~> I32 { 1 }\n",
            [true, false],
        ),
        // The file ends within the function: the label has no width and
        // lies at the end of the function's span.
        (
            "function main() ~> I32 { 1 }\nfunction f() ~>\n",
            [true, false],
        ),
        ("function main() ~> I32 { 1 }\nfunction\n", [true, false]),
    ] {
        assert_eq!(has_bir(text), expected, "{text}");
    }
}

#[test]
fn syntax_errors_outside_every_function_block_no_function() {
    for text in [
        "function f() ~> I32 { 1 } ) function main() ~> I32 { f() }",
        "function f() ~> I32 { 1 } function main() ~> I32 { f() } }",
    ] {
        let db = database(text);
        assert!(db.has_errors().unwrap(), "{text}");
        assert_eq!(has_bir(text), [true, true], "{text}");
        assert_eq!(db.bir().unwrap(), CheckedBir::HasErrors, "{text}");
    }
}

#[test]
fn a_missing_main_function_blocks_no_function() {
    // Without a trailing newline, the label of E0001 at the end of the text
    // lies at the end of the last function.
    for text in ["function f() ~> I32 { 1 }", "function f() ~> I32 { 1 }\n"] {
        let db = database(text);
        let [diagnostic] = db.diagnostics().unwrap() else {
            panic!("{text}: expected one diagnostic");
        };
        assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0001"));
        assert_eq!(has_bir(text), [true], "{text}");
        assert_eq!(db.bir().unwrap(), CheckedBir::HasErrors, "{text}");
    }
}

#[test]
fn a_duplicate_declaration_blocks_the_duplicate() {
    let text = "\
function f() ~> I32 { 1 }
function f() ~> I32 { 2 }
function main() ~> I32 { f() }
";
    let db = database(text);
    let [first, duplicate, main] = functions(&db)[..] else {
        panic!("expected three functions");
    };
    assert_eq!(built(&db, first).name(), "f");
    assert_eq!(
        db.function_bir(duplicate).unwrap(),
        CheckedFunctionBir::HasErrors
    );
    // The call refers to the first declaration.
    assert_eq!(callees(&built(&db, main)), [FuncId::new(0)]);
}

#[test]
fn a_call_of_a_function_with_an_erroneous_signature_blocks_the_caller() {
    let text = "function f() ~> Bogus { 1 }\nfunction main() ~> I32 { f() }\n";
    let db = database(text);
    let [f, main] = functions(&db)[..] else {
        panic!("expected two functions");
    };
    // The only diagnostic is the unknown type in `f`'s signature.
    let [diagnostic] = db.diagnostics().unwrap() else {
        panic!("expected one diagnostic");
    };
    assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0006"));
    assert_eq!(db.function_bir(f).unwrap(), CheckedFunctionBir::HasErrors);
    assert_eq!(
        db.function_bir(main).unwrap(),
        CheckedFunctionBir::HasErrors
    );
}

#[test]
fn function_ids_count_every_function() {
    // The function without a name is `fn0`, so `g` is `fn2`.
    let text = "\
function () ~> I32 { 1 }
function main() ~> I32 { g() }
function g() ~> I32 { 2 }
";
    let db = database(text);
    let [_, main, _] = functions(&db)[..] else {
        panic!("expected three functions");
    };
    assert_eq!(callees(&built(&db, main)), [FuncId::new(2)]);
}

#[test]
fn function_of_maps_bir_function_ids_back_to_functions() {
    // Functions without a name and duplicates have IDs too.
    let text = "\
function () ~> I32 { 1 }
function main() ~> I32 { g() }
function g() ~> I32 { 2 }
function g() ~> I32 { 3 }
";
    let db = database(text);
    for (index, function) in functions(&db).into_iter().enumerate() {
        let id = FuncId::new(u32::try_from(index).unwrap());
        assert_eq!(db.function_of(id).unwrap(), Some(function), "{id}");
    }
    // `core`'s five transformers follow the file's four functions.
    assert_eq!(db.function_of(FuncId::new(9)).unwrap(), None);
    assert_eq!(db.function_of(FuncId::new(u32::MAX)).unwrap(), None);
    // Answering never evaluates, so it also answers while the analysis is
    // canceled.
    db.execution_policy().cancellation.cancel();
    assert_eq!(
        db.function_of(FuncId::new(1)).unwrap(),
        Some(functions(&db)[1])
    );
}

/// Forty functions placed before a program whose node IDs must not exist in a smaller one: every
/// database also holds the `core` library (decision 0033-core-library-and-prelude, §2), whose
/// nodes follow the program's, so a smaller program's store has the low IDs of `core`.
fn padded(text: &str) -> String {
    let mut padded = String::new();
    for index in 0..40 {
        writeln!(padded, "function pad{index}() ~> I32 {{ 0 }}").unwrap();
    }
    padded.push_str(text);
    padded
}

#[test]
fn functions_that_do_not_exist_are_internal_errors() {
    let other = database(&padded(
        "function f() ~> I32 { 1 }\nfunction main() ~> I32 { 2 }",
    ));
    let missing = *functions(&other).last().unwrap();
    let db = database("function main() ~> I32 { 1 }");
    assert_eq!(
        db.function_bir(missing).unwrap(),
        CheckedFunctionBir::InternalError(BirBuildError::MissingNode {
            node: missing.into()
        })
    );
}

#[test]
fn function_bir_is_memoized_per_revision() {
    let text = "function main() ~> I32 { 1 }";
    let mut db = database(text);
    let [main] = functions(&db)[..] else {
        panic!("expected one function");
    };
    let first = built(&db, main);
    assert!(Rc::ptr_eq(&first, &built(&db, main)));
    // The assembled program is built from the memoized function.
    let CheckedBir::Built(program) = db.bir().unwrap() else {
        panic!("expected BIR");
    };
    assert_eq!(program.function(FuncId::new(0)), Some(&*first));

    // Replacing the input discards the function's BIR.
    let text = "function main() ~> I32 { 2 }";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    db.set_input(text, lower(&parse).unwrap(), parse.diagnostics().clone());
    let [main] = functions(&db)[..] else {
        panic!("expected one function");
    };
    let second = built(&db, main);
    assert!(!Rc::ptr_eq(&first, &second));
    assert_ne!(*first, *second);
}
