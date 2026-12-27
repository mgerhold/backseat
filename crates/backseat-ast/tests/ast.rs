//! Tests of the AST store through its public API: hand-built ASTs, their
//! dumps (compared with reviewed `insta` snapshots in `tests/snapshots/`),
//! stable IDs across renaming, provenance lookup, error nodes, compile-time
//! nodes and literal values.
#![cfg(test)]

use std::collections::HashMap;

use backseat_ast::{
    ArgumentList, Ast, AstError, Binding, Block, BlockId, ComptimeBlock, ComptimeBlockId, DeclId,
    Expr, ExprId, Function, FunctionId, Ident, IntValue, NodeId, NodeKind, ParamList, ParamListId,
    ParseIntValueError, Provenance, Stmt, Token, TokenSequence, TypeExpr, TypeExprId, lower,
};
use backseat_base::{FileId, LineIndex, SourceMap, Span, TextRange, TextSize};
use backseat_syntax::SyntaxKind;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_SOURCE: &str = include_str!("../../../examples/answer.bs");

/// A source file and helpers to create provenance for parts of it.
struct Source {
    /// The source map that contains the file.
    sources: SourceMap,
    /// The file.
    file: FileId,
    /// The text of the file.
    text: &'static str,
}

impl Source {
    /// Adds `text` as file `name` to a new source map.
    fn new(name: &str, text: &'static str) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add(name, text).unwrap();
        Self {
            sources,
            file,
            text,
        }
    }

    /// Source provenance of the bytes `start..end`.
    fn range(&self, start: usize, end: usize) -> Provenance {
        let offset = |value: usize| TextSize::new(u32::try_from(value).unwrap());
        Provenance::Source(Span::new(
            self.file,
            TextRange::new(offset(start), offset(end)),
        ))
    }

    /// Source provenance of the `occurrence`-th (zero-based) occurrence of
    /// `needle`.
    fn nth(&self, needle: &str, occurrence: usize) -> Provenance {
        let (start, _) = self
            .text
            .match_indices(needle)
            .nth(occurrence)
            .unwrap_or_else(|| panic!("{needle:?} occurs fewer than {} times", occurrence + 1));
        self.range(start, start + needle.len())
    }

    /// Source provenance from the start of the `occurrence`-th occurrence of
    /// `from` to the end of the first occurrence of `to` after it.
    fn between(&self, from: &str, occurrence: usize, to: &str) -> Provenance {
        let (start, _) = self.text.match_indices(from).nth(occurrence).unwrap();
        let end = start + self.text.get(start..).unwrap().find(to).unwrap() + to.len();
        self.range(start, end)
    }

    /// Source provenance of the whole file.
    fn whole(&self) -> Provenance {
        self.range(0, self.text.len())
    }

    /// The dump of `ast`, whose nodes come from this file.
    fn dump(&self, ast: &Ast) -> String {
        ast.dump(&self.lines())
    }

    /// The line index of the file.
    fn lines(&self) -> LineIndex {
        LineIndex::new(self.text).unwrap()
    }

    /// The source text covered by `provenance`.
    fn text_of(&self, provenance: &Provenance) -> &str {
        self.sources.resolve(provenance.span().unwrap()).unwrap()
    }
}

/// The IDs of every node of the reference program's AST.
#[derive(Debug)]
struct ReferenceIds {
    /// `function answer() ~> I32 { 42 }`
    answer: FunctionId,
    /// `()` of `answer`
    answer_params: ParamListId,
    /// `I32` of `answer`
    answer_return_type: TypeExprId,
    /// The body of `answer`.
    answer_body: BlockId,
    /// `42`
    literal: ExprId,
    /// `function main() ~> I32 { answer() }`
    main: FunctionId,
    /// `()` of `main`
    main_params: ParamListId,
    /// `I32` of `main`
    main_return_type: TypeExprId,
    /// The body of `main`.
    main_body: BlockId,
    /// `answer` in `answer()`
    callee: ExprId,
    /// `answer()`
    call: ExprId,
}

/// Builds the AST of the reference program by hand, as lowering would.
fn reference_ast(source: &Source) -> (Ast, ReferenceIds) {
    let mut ast = single_file(source.whole());

    let answer_params = ast
        .alloc_param_list(ParamList::new(), source.nth("()", 0))
        .unwrap();
    let answer_return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.nth("I32", 0))
        .unwrap();
    let literal = ast
        .alloc_expr(Expr::IntLiteral(IntValue::from(42)), source.nth("42", 0))
        .unwrap();
    let answer_body = ast
        .alloc_block(Block::new(Some(literal)), source.between("{", 0, "}"))
        .unwrap();
    let answer = ast
        .add_function(
            file_module(&ast),
            Function::new(
                Some(Ident::new("answer", source.nth("answer", 0))),
                answer_params,
                answer_return_type,
                answer_body,
            ),
            source.between("function", 0, "}"),
        )
        .unwrap();

    let main_params = ast
        .alloc_param_list(ParamList::new(), source.nth("()", 1))
        .unwrap();
    let main_return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.nth("I32", 1))
        .unwrap();
    let callee = ast
        .alloc_expr(Expr::Name("answer".into()), source.nth("answer", 1))
        .unwrap();
    let call = ast
        .alloc_expr(
            Expr::Call {
                callee,
                args: ArgumentList::new(Vec::new(), source.nth("()", 2)),
            },
            source.nth("answer()", 1),
        )
        .unwrap();
    let main_body = ast
        .alloc_block(Block::new(Some(call)), source.between("{", 1, "}"))
        .unwrap();
    let main = ast
        .add_function(
            file_module(&ast),
            Function::new(
                Some(Ident::new("main", source.nth("main", 0))),
                main_params,
                main_return_type,
                main_body,
            ),
            source.between("function", 1, "}"),
        )
        .unwrap();

    let ids = ReferenceIds {
        answer,
        answer_params,
        answer_return_type,
        answer_body,
        literal,
        main,
        main_params,
        main_return_type,
        main_body,
        callee,
        call,
    };
    (ast, ids)
}

/// Source with a missing function name, a missing return type, a malformed
/// literal, an unknown type name, an empty body and call arguments.
const ERRONEOUS_SOURCE: &str = "function () ~> {\n    0b102\n}\n\nfunction f() ~> i32 {\n}\n\nfunction g() ~> I32 {\n    f(1, f,)\n}\n";

/// Builds the AST of [`ERRONEOUS_SOURCE`] by hand, as lowering would.
fn erroneous_ast(source: &Source) -> Ast {
    let mut ast = single_file(source.whole());

    // `function () ~> {`: no name, no return type (an empty span before `{`).
    let params = ast
        .alloc_param_list(ParamList::new(), source.nth("()", 0))
        .unwrap();
    let brace = source.text.find('{').unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Error, source.range(brace, brace))
        .unwrap();
    let malformed = ast.alloc_expr(Expr::Error, source.nth("0b102", 0)).unwrap();
    let body = ast
        .alloc_block(Block::new(Some(malformed)), source.between("{", 0, "}"))
        .unwrap();
    ast.add_function(
        file_module(&ast),
        Function::new(None, params, return_type, body),
        source.between("function", 0, "}"),
    )
    .unwrap();

    // `function f() ~> i32 {}`: unknown type name, empty body.
    let f_name = source.text.find("f()").unwrap();
    let params = ast
        .alloc_param_list(ParamList::new(), source.nth("()", 1))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("i32".into()), source.nth("i32", 0))
        .unwrap();
    let body = ast
        .alloc_block(Block::new(None), source.between("{", 1, "}"))
        .unwrap();
    ast.add_function(
        file_module(&ast),
        Function::new(
            Some(Ident::new("f", source.range(f_name, f_name + 1))),
            params,
            return_type,
            body,
        ),
        source.between("function", 1, "}"),
    )
    .unwrap();

    // `function g() ~> I32 { f(1, f,) }`: call with two arguments and a
    // trailing comma.
    let params = ast
        .alloc_param_list(ParamList::new(), source.nth("()", 2))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.nth("I32", 0))
        .unwrap();
    let call_start = source.text.find("f(1, f,)").unwrap();
    let callee = ast
        .alloc_expr(
            Expr::Name("f".into()),
            source.range(call_start, call_start + 1),
        )
        .unwrap();
    let one = ast
        .alloc_expr(
            Expr::IntLiteral(IntValue::from(1)),
            source.range(call_start + 2, call_start + 3),
        )
        .unwrap();
    let bare = ast
        .alloc_expr(
            Expr::Name("f".into()),
            source.range(call_start + 5, call_start + 6),
        )
        .unwrap();
    let call = ast
        .alloc_expr(
            Expr::Call {
                callee,
                args: ArgumentList::new(
                    vec![one, bare],
                    source.range(call_start + 1, call_start + 8),
                ),
            },
            source.nth("f(1, f,)", 0),
        )
        .unwrap();
    let body = ast
        .alloc_block(Block::new(Some(call)), source.between("{", 2, "}"))
        .unwrap();
    ast.add_function(
        file_module(&ast),
        Function::new(
            Some(Ident::new("g", source.nth("g", 0))),
            params,
            return_type,
            body,
        ),
        source.between("function", 2, "}"),
    )
    .unwrap();

    ast
}

#[test]
fn reference_program_dump() {
    let source = Source::new("answer.bs", REFERENCE_SOURCE);
    let (ast, _) = reference_ast(&source);
    insta::assert_snapshot!(source.dump(&ast));
}

#[test]
fn erroneous_program_dump() {
    let source = Source::new("erroneous.bs", ERRONEOUS_SOURCE);
    insta::assert_snapshot!(source.dump(&erroneous_ast(&source)));
}

#[test]
fn empty_file_dumps_only_the_root() {
    let source = Source::new("empty.bs", "");
    let ast = single_file(source.whole());
    assert_eq!(ast.functions(file_module(&ast)).count(), 0);
    assert_eq!(source.dump(&ast), "file @ file #0 0..0\n");
}

#[test]
fn dump_shows_the_file_of_spans_in_another_file() {
    let mut sources = SourceMap::new();
    let first = sources.add("a.bs", "function a() ~> I32 { 1 }").unwrap();
    let second = sources.add("b.bs", "x").unwrap();
    let span = |file, start, end| {
        Provenance::Source(Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        ))
    };

    let mut ast = single_file(span(first, 0, 25));
    let params = ast
        .alloc_param_list(ParamList::new(), span(first, 10, 12))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), span(first, 16, 19))
        .unwrap();
    let body = ast
        .alloc_block(Block::new(None), span(first, 20, 25))
        .unwrap();
    let name = Ident::new("a", span(second, 0, 1));
    ast.add_function(
        file_module(&ast),
        Function::new(Some(name), params, return_type, body),
        span(first, 0, 25),
    )
    .unwrap();

    let dump = ast.dump(&LineIndex::new("function a() ~> I32 { 1 }").unwrap());
    assert!(dump.contains("    name: \"a\" @ file #1 0..1\n"), "{dump}");
}

#[test]
fn deeply_nested_calls_dump_without_overflowing_the_stack() {
    // The dump's size grows quadratically with the depth (indentation), so
    // the depth is moderate.
    const DEPTH: usize = 5_000;
    let source = Source::new("deep.bs", "f");
    let mut ast = single_file(source.whole());
    let mut expr = ast
        .alloc_expr(Expr::Name("f".into()), source.whole())
        .unwrap();
    for _ in 0..DEPTH {
        expr = ast
            .alloc_expr(
                Expr::Call {
                    callee: expr,
                    args: ArgumentList::new(Vec::new(), source.whole()),
                },
                source.whole(),
            )
            .unwrap();
    }
    let params = ast
        .alloc_param_list(ParamList::new(), source.whole())
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.whole())
        .unwrap();
    let body = ast
        .alloc_block(Block::new(Some(expr)), source.whole())
        .unwrap();
    ast.add_function(
        file_module(&ast),
        Function::new(None, params, return_type, body),
        source.whole(),
    )
    .unwrap();

    let dump = source.dump(&ast);
    // Root, function, name, params, return type, body, the calls with
    // their argument lists and `f`.
    assert_eq!(dump.lines().count(), 6 + 2 * DEPTH + 1);
    assert!(dump.contains("callee: expr0 name \"f\" @ 0..1\n"));
    assert!(dump.ends_with("arguments: list @ 0..1\n"));
}

#[test]
fn renaming_a_function_keeps_its_id_and_the_references_to_it() {
    let source = Source::new("answer.bs", REFERENCE_SOURCE);
    let (mut ast, ids) = reference_ast(&source);
    // A side table keyed by function ID, as semantic analysis keeps one.
    let side_table: HashMap<FunctionId, &str> = HashMap::from([(ids.answer, "answer's data")]);
    let before = ast.clone();

    // Edits require a transaction; committing it keeps the rename.
    ast.begin(first_module(&ast)).unwrap();
    let new_name = Ident::new("the_answer", source.nth("answer", 0));
    ast.rename_function(ids.answer, Some(new_name.clone()))
        .unwrap();

    // The function has the new name and is still the same node.
    let function = ast.function(ids.answer).unwrap();
    assert_eq!(function.name(), Some(&new_name));
    assert_eq!(function.params(), ids.answer_params);
    assert_eq!(function.return_type(), ids.answer_return_type);
    assert_eq!(function.body(), ids.answer_body);
    assert_eq!(side_table.get(&ids.answer), Some(&"answer's data"));

    // The file root still refers to it by the same ID, in the same place.
    let items: Vec<FunctionId> = ast.functions(file_module(&ast)).map(|(id, _)| id).collect();
    assert_eq!(items, [ids.answer, ids.main]);

    // The call in `main` keeps its ID, callee ID and name text: names are
    // resolved by semantic analysis, not rewritten in the AST.
    assert_eq!(ast.block(ids.main_body).unwrap().tail(), Some(ids.call));
    assert_eq!(
        ast.expr(ids.call),
        Some(&Expr::Call {
            callee: ids.callee,
            args: ArgumentList::new(Vec::new(), source.nth("()", 2))
        })
    );
    assert_eq!(ast.expr(ids.callee), Some(&Expr::Name("answer".into())));

    // Nothing else changed: the dumps differ only in the name.
    assert_eq!(
        source.dump(&ast),
        source
            .dump(&before)
            .replacen("name: \"answer\"", "name: \"the_answer\"", 1)
    );

    // A name can also be removed and set again.
    ast.rename_function(ids.answer, None).unwrap();
    assert_eq!(ast.function(ids.answer).unwrap().name(), None);
    ast.commit().unwrap();
    assert_eq!(ast.function(ids.answer).unwrap().name(), None);
}

#[test]
fn provenance_of_every_node_kind_is_its_source_text() {
    let source = Source::new("answer.bs", REFERENCE_SOURCE);
    let (ast, ids) = reference_ast(&source);
    let text = |node: NodeId| source.text_of(ast.provenance(node).unwrap());

    // File root.
    assert_eq!(text(file_module(&ast).into()), REFERENCE_SOURCE);
    assert_eq!(ast.provenance(file_module(&ast)).unwrap(), &source.whole());
    // Function declarations and their names.
    assert_eq!(
        text(ids.answer.into()),
        "function answer() ~> I32 {\n    42\n}"
    );
    assert_eq!(
        text(ids.main.into()),
        "function main() ~> I32 {\n    answer()\n}"
    );
    let name = ast.function(ids.main).unwrap().name().unwrap();
    assert_eq!(source.text_of(name.provenance()), "main");
    // Parameter lists.
    assert_eq!(text(ids.answer_params.into()), "()");
    assert_eq!(ast.provenance(ids.main_params), Some(&source.nth("()", 1)));
    // Type expressions.
    assert_eq!(text(ids.answer_return_type.into()), "I32");
    assert_eq!(
        ast.provenance(ids.main_return_type),
        Some(&source.nth("I32", 1))
    );
    // Blocks.
    assert_eq!(text(ids.answer_body.into()), "{\n    42\n}");
    assert_eq!(text(ids.main_body.into()), "{\n    answer()\n}");
    // Expressions: integer literal, name reference, call.
    assert_eq!(text(ids.literal.into()), "42");
    assert_eq!(text(ids.callee.into()), "answer");
    assert_eq!(text(ids.call.into()), "answer()");

    // The texts above occur more than once in the source, so also check
    // that each node of `main` lies within the declaration of `main`, and
    // the callee within the call.
    let range = |node: NodeId| ast.provenance(node).unwrap().span().unwrap().range();
    let main = range(ids.main.into());
    for node in [
        NodeId::from(ids.main_params),
        ids.main_return_type.into(),
        ids.main_body.into(),
        ids.call.into(),
    ] {
        assert!(main.contains_range(range(node)), "{node} is outside `main`");
    }
    assert!(range(ids.call.into()).contains_range(range(ids.callee.into())));
    assert!(!main.contains_range(range(ids.literal.into())));
}

#[test]
fn error_nodes_are_stored_with_their_provenance() {
    let source = Source::new("erroneous.bs", ERRONEOUS_SOURCE);
    let ast = erroneous_ast(&source);
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    assert_eq!(function.name(), None);

    let return_type = function.return_type();
    assert_eq!(ast.type_expr(return_type), Some(&TypeExpr::Error));
    let span = ast.provenance(return_type).unwrap().span().unwrap();
    assert!(span.range().is_empty());

    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    assert_eq!(ast.expr(tail), Some(&Expr::Error));
    assert_eq!(source.text_of(ast.provenance(tail).unwrap()), "0b102");
}

/// The second compile-time reference program of Milestone 2
/// (`examples/comptime-let.bs`, epic #118).
const COMPTIME_LET_SOURCE: &str = include_str!("../../../examples/comptime-let.bs");

#[test]
fn compile_time_nodes_are_stored_with_their_provenance() {
    // The body of `main` of the second compile-time reference program,
    // built by hand as lowering would.
    let source = Source::new("comptime-let.bs", COMPTIME_LET_SOURCE);
    let mut ast = single_file(source.whole());
    let name = Ident::new("value", source.nth("value", 0));
    let binding = ast
        .alloc_binding(Binding::new(Some(name.clone())), source.nth("value", 0))
        .unwrap();
    let callee = ast
        .alloc_expr(Expr::Name("answer".into()), source.nth("answer", 1))
        .unwrap();
    let args = ArgumentList::new(Vec::new(), source.nth("()", 2));
    let initializer = ast
        .alloc_expr(Expr::Call { callee, args }, source.nth("answer()", 0))
        .unwrap();
    let statement = ast
        .alloc_stmt(
            Stmt::ComptimeLet {
                binding,
                initializer,
            },
            source.between("comptime let", 0, ";"),
        )
        .unwrap();
    let operand = ast
        .alloc_expr(Expr::Name("value".into()), source.nth("value", 1))
        .unwrap();
    let tail = ast
        .alloc_expr(Expr::Comptime { operand }, source.nth("comptime value", 0))
        .unwrap();
    let body = ast
        .alloc_block(
            Block::with_statements(vec![statement], Some(tail)),
            source.between("{", 1, "}"),
        )
        .unwrap();

    assert_eq!(ast.binding(binding), Some(&Binding::new(Some(name))));
    assert_eq!(
        ast.stmt(statement),
        Some(&Stmt::ComptimeLet {
            binding,
            initializer
        })
    );
    assert_eq!(ast.expr(tail), Some(&Expr::Comptime { operand }));
    let block = ast.block(body).unwrap();
    assert_eq!(block.statements(), [statement]);
    assert_eq!(block.tail(), Some(tail));

    let text = |node: NodeId| source.text_of(ast.provenance(node).unwrap());
    assert_eq!(text(binding.into()), "value");
    assert_eq!(text(statement.into()), "comptime let value = answer();");
    assert_eq!(text(initializer.into()), "answer()");
    assert_eq!(text(tail.into()), "comptime value");
    assert_eq!(text(operand.into()), "value");
    assert_eq!(
        text(body.into()),
        "{\n    comptime let value = answer();\n    comptime value\n}"
    );
    let range = |node: NodeId| ast.provenance(node).unwrap().span().unwrap().range();
    assert!(range(statement.into()).contains_range(range(binding.into())));
    assert!(range(tail.into()).contains_range(range(operand.into())));

    // A block without statements, and a binding without a name.
    assert_eq!(Block::new(Some(tail)).statements(), []);
    let missing = ast
        .alloc_binding(Binding::new(None), source.range(10, 10))
        .unwrap();
    assert_eq!(ast.binding(missing).unwrap().name(), None);
    assert_eq!(missing.to_string(), "binding1");
    assert_eq!(statement.to_string(), "stmt0");
}

#[test]
fn literal_values_are_unbounded_and_not_range_checked() {
    let source = Source::new("big.bs", "x");
    let mut ast = single_file(source.whole());
    let digits = "12345678901234567890123456789012345678901234567890";
    let value = IntValue::from_str_radix(digits, 10).unwrap();
    let literal = ast
        .alloc_expr(Expr::IntLiteral(value.clone()), source.whole())
        .unwrap();

    let Some(Expr::IntLiteral(stored)) = ast.expr(literal) else {
        panic!("expected an integer literal");
    };
    assert_eq!(stored, &value);
    assert_eq!(stored.to_string(), digits);
    assert_eq!(stored.to_u64(), None);
    assert!(stored > &IntValue::from(u64::MAX));
}

#[test]
fn literal_values_compare_numerically_across_radixes() {
    let parse = |digits: &str, radix| IntValue::from_str_radix(digits, radix).unwrap();
    let i32_max = IntValue::from(2_147_483_647);

    assert_eq!(parse("7FFFFFFF", 16), i32_max);
    assert_eq!(parse("17777777777", 8), i32_max);
    assert_eq!(parse("1111111111111111111111111111111", 2), i32_max);
    assert!(parse("2147483648", 10) > i32_max);
    assert!(parse("80000000", 16) > i32_max);
    assert!(parse("0000000000000000000000002147483646", 10) < i32_max);
    assert_eq!(parse("ff", 16), parse("FF", 16));

    let beyond_u64 = parse("10000000000000000", 16);
    assert_eq!(beyond_u64.to_string(), "18446744073709551616");
    assert_eq!(beyond_u64.to_u64(), None);
    assert_eq!(parse("ffffffffffffffff", 16).to_u64(), Some(u64::MAX));
    assert_eq!(parse("123456789", 10).to_u64(), Some(123_456_789));
    assert_eq!(
        parse("123456789abcdef0123456789abcdef", 16).to_string(),
        "1512366075204170929049582354406559215"
    );
}

#[test]
fn malformed_digit_sequences_are_rejected() {
    assert_eq!(
        IntValue::from_str_radix("", 10),
        Err(ParseIntValueError::Empty)
    );
    assert_eq!(
        IntValue::from_str_radix("102", 2),
        Err(ParseIntValueError::InvalidDigit {
            digit: '2',
            offset: 2,
            radix: 2
        })
    );
    assert_eq!(
        IntValue::from_str_radix("1_000", 10),
        Err(ParseIntValueError::InvalidDigit {
            digit: '_',
            offset: 1,
            radix: 10
        })
    );
    assert_eq!(
        IntValue::from_str_radix("1", 37),
        Err(ParseIntValueError::InvalidRadix { radix: 37 })
    );
    assert_eq!(
        IntValue::from_str_radix("1", 1),
        Err(ParseIntValueError::InvalidRadix { radix: 1 })
    );
    assert_eq!(
        IntValue::from_str_radix("é", 16).unwrap_err().to_string(),
        "invalid digit 'é' at byte offset 0 for radix 16"
    );
    assert_eq!(
        ParseIntValueError::Empty.to_string(),
        "cannot parse an integer from an empty digit sequence"
    );
    assert_eq!(
        ParseIntValueError::InvalidRadix { radix: 1 }.to_string(),
        "radix 1 is not in the range 2 to 36"
    );
}

#[test]
fn references_to_unknown_nodes_are_rejected() {
    let source = Source::new("answer.bs", REFERENCE_SOURCE);
    let (reference, ids) = reference_ast(&source);
    // A fresh AST has none of the reference AST's nodes.
    let mut ast = single_file(source.whole());

    assert_eq!(
        ast.alloc_block(Block::new(Some(ids.literal)), source.whole()),
        Err(AstError::UnknownNode {
            node: ids.literal.into()
        })
    );
    let callee = ast
        .alloc_expr(Expr::Name("f".into()), source.whole())
        .unwrap();
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee: ids.call,
                args: ArgumentList::new(Vec::new(), source.whole())
            },
            source.whole()
        ),
        Err(AstError::UnknownNode {
            node: ids.call.into()
        })
    );
    assert_eq!(
        ast.alloc_expr(
            Expr::Call {
                callee,
                args: ArgumentList::new(vec![callee, ids.call], source.whole())
            },
            source.whole()
        ),
        Err(AstError::UnknownNode {
            node: ids.call.into()
        })
    );

    let params = ast
        .alloc_param_list(ParamList::new(), source.whole())
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), source.whole())
        .unwrap();
    let body = ast.alloc_block(Block::new(None), source.whole()).unwrap();
    let unknown_params = Function::new(None, ids.main_params, return_type, body);
    assert_eq!(
        ast.add_function(file_module(&ast), unknown_params, source.whole()),
        Err(AstError::UnknownNode {
            node: ids.main_params.into()
        })
    );
    let unknown_return_type = Function::new(None, params, ids.main_return_type, body);
    assert_eq!(
        ast.add_function(file_module(&ast), unknown_return_type, source.whole()),
        Err(AstError::UnknownNode {
            node: ids.main_return_type.into()
        })
    );
    let unknown_body = Function::new(None, params, return_type, ids.main_body);
    assert_eq!(
        ast.add_function(file_module(&ast), unknown_body, source.whole()),
        Err(AstError::UnknownNode {
            node: ids.main_body.into()
        })
    );
    ast.begin(first_module(&ast)).unwrap();
    assert_eq!(
        ast.rename_function(ids.main, None),
        Err(AstError::UnknownNode {
            node: ids.main.into()
        })
    );

    // Rejected allocations leave the AST unchanged.
    assert_eq!(ast.functions(file_module(&ast)).count(), 0);
    assert_eq!(ast.function(ids.main), None);
    assert_eq!(ast.param_list(ids.main_params), None);
    assert_eq!(ast.type_expr(ids.main_return_type), None);
    assert_eq!(ast.block(ids.main_body), None);
    assert_eq!(ast.expr(ids.call), None);
    assert_eq!(ast.provenance(ids.main), None);
    assert_eq!(ast.provenance(ids.main_params), None);
    assert_eq!(ast.provenance(ids.main_return_type), None);
    assert_eq!(ast.provenance(ids.main_body), None);
    assert_eq!(ast.provenance(ids.call), None);
    assert_eq!(
        reference.param_list(ids.main_params),
        Some(&ParamList::new())
    );
}

#[test]
fn references_to_unknown_compile_time_nodes_are_rejected() {
    let source = Source::new("answer.bs", REFERENCE_SOURCE);
    let ids = reference_ids();
    // A fresh AST has none of the reference AST's nodes.
    let mut ast = single_file(source.whole());
    let callee = ast
        .alloc_expr(Expr::Name("f".into()), source.whole())
        .unwrap();
    let binding = ast
        .alloc_binding(Binding::new(None), source.whole())
        .unwrap();
    assert_eq!(
        ast.alloc_expr(Expr::Comptime { operand: ids.call }, source.whole()),
        Err(AstError::UnknownNode {
            node: ids.call.into()
        })
    );
    // `binding1` of another AST does not exist in `ast`, which has only
    // `binding0`.
    let mut other = single_file(source.whole());
    other
        .alloc_binding(Binding::new(None), source.whole())
        .unwrap();
    let unknown_binding = other
        .alloc_binding(Binding::new(None), source.whole())
        .unwrap();
    assert_eq!(
        ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding: unknown_binding,
                initializer: callee,
            },
            source.whole()
        ),
        Err(AstError::UnknownNode {
            node: unknown_binding.into()
        })
    );
    assert_eq!(
        ast.alloc_stmt(
            Stmt::ComptimeLet {
                binding,
                initializer: ids.call
            },
            source.whole()
        ),
        Err(AstError::UnknownNode {
            node: ids.call.into()
        })
    );
    let initializer = other.alloc_expr(Expr::Error, source.whole()).unwrap();
    let unknown_statement = other
        .alloc_stmt(
            Stmt::ComptimeLet {
                binding: unknown_binding,
                initializer,
            },
            source.whole(),
        )
        .unwrap();
    assert_eq!(
        ast.alloc_block(
            Block::with_statements(vec![unknown_statement], None),
            source.whole()
        ),
        Err(AstError::UnknownNode {
            node: unknown_statement.into()
        })
    );
    assert_eq!(ast.stmt(unknown_statement), None);
    assert_eq!(ast.binding(unknown_binding), None);
    assert_eq!(ast.provenance(unknown_statement), None);
    assert_eq!(ast.provenance(unknown_binding), None);
}

#[test]
fn ast_errors_have_messages() {
    assert_eq!(
        AstError::UnknownNode {
            node: NodeId::Expr(reference_ids().call)
        }
        .to_string(),
        "expr2 does not exist in this AST"
    );
    assert_eq!(
        AstError::TooManyNodes {
            kind: NodeKind::Block
        }
        .to_string(),
        "an AST cannot have more than 4294967295 blocks"
    );
    assert_eq!(
        AstError::TooManyNodes {
            kind: NodeKind::Stmt
        }
        .to_string(),
        "an AST cannot have more than 4294967295 statements"
    );
    assert_eq!(
        AstError::TooManyNodes {
            kind: NodeKind::Binding
        }
        .to_string(),
        "an AST cannot have more than 4294967295 bindings"
    );
    assert_eq!(
        AstError::TooManyNodes {
            kind: NodeKind::ComptimeBlock
        }
        .to_string(),
        "an AST cannot have more than 4294967295 compile-time blocks"
    );
}

/// A compile-time block with an expression statement, the unit literal and
/// a token-sequence literal.
const BLOCK_SOURCE: &str = "comptime {\n    emit(unit);\n    `{ x }`\n}\n";

/// Builds the AST of [`BLOCK_SOURCE`] by hand, as lowering would.
fn block_ast(source: &Source) -> (Ast, ComptimeBlockId) {
    let mut ast = single_file(source.whole());
    let callee = ast
        .alloc_expr(Expr::Name("emit".into()), source.nth("emit", 0))
        .unwrap();
    let unit = ast.alloc_expr(Expr::Unit, source.nth("unit", 0)).unwrap();
    let call = ast
        .alloc_expr(
            Expr::Call {
                callee,
                args: ArgumentList::new(vec![unit], source.nth("(unit)", 0)),
            },
            source.nth("emit(unit)", 0),
        )
        .unwrap();
    let statement = ast
        .alloc_stmt(Stmt::Expr { expr: call }, source.nth("emit(unit);", 0))
        .unwrap();
    let span = |provenance: Provenance| provenance.span().unwrap();
    let tokens = TokenSequence::new(vec![
        Token::new(SyntaxKind::Whitespace, " ", span(source.range(33, 34))),
        Token::new(SyntaxKind::Ident, "x", span(source.range(34, 35))),
        Token::new(SyntaxKind::Whitespace, " ", span(source.range(35, 36))),
    ]);
    let tail = ast
        .alloc_expr(Expr::TokenSequence(tokens), source.nth("`{ x }`", 0))
        .unwrap();
    let body = ast
        .alloc_block(
            Block::with_statements(vec![statement], Some(tail)),
            source.between("{", 0, "\n}"),
        )
        .unwrap();
    let block = ast
        .add_comptime_block(
            file_module(&ast),
            ComptimeBlock::new(body),
            source.between("comptime", 0, "\n}"),
        )
        .unwrap();
    (ast, block)
}

#[test]
fn compile_time_block_dump() {
    let source = Source::new("block.bs", BLOCK_SOURCE);
    let (ast, block) = block_ast(&source);
    assert_eq!(
        ast.decls(file_module(&ast)).collect::<Vec<_>>(),
        [DeclId::from(block)]
    );
    assert_eq!(ast.functions(file_module(&ast)).count(), 0);
    assert_eq!(
        source.dump(&ast),
        r#"file @ file #0 0..41
  comptime block: comptime0 comptime@1:1 @ 0..40
    body: block0 @ 9..40
      statement: stmt0 expression @ 15..26
        expression: expr2 call @ 15..25
          callee: expr0 name "emit" @ 15..19
          arguments: list @ 19..25
            argument: expr1 unit @ 20..24
      tail: expr3 tokens @ 31..38
        token: Whitespace " " @ 33..34
        token: Ident "x" @ 34..35
        token: Whitespace " " @ 35..36
"#
    );
    // The tokens keep their kinds, texts and spans.
    let tail = ast
        .block(ast.comptime_block(block).unwrap().body())
        .unwrap()
        .tail()
        .unwrap();
    let Some(Expr::TokenSequence(tokens)) = ast.expr(tail) else {
        panic!()
    };
    let x = &tokens.tokens()[1];
    assert_eq!((x.kind(), x.text()), (SyntaxKind::Ident, "x"));
    assert_eq!(source.sources.resolve(x.span()).ok(), Some("x"));
}

#[test]
fn hand_built_compile_time_block_equals_the_lowered_one() {
    let source = Source::new("block.bs", BLOCK_SOURCE);
    let (ast, _) = block_ast(&source);
    let parse = backseat_syntax::parse(source.file, BLOCK_SOURCE).unwrap();
    assert!(parse.diagnostics().is_empty());
    assert_eq!(lower(&parse).unwrap(), ast);
}

#[test]
fn compile_time_blocks_are_named_by_the_position_of_comptime() {
    let text = "function f() ~> I32 { 1 }\n\n  comptime { }\ncomptime {}";
    let source = Source::new("names.bs", text);
    let parse = backseat_syntax::parse(source.file, text).unwrap();
    let ast = lower(&parse).unwrap();
    let lines = source.lines();
    let names: Vec<String> = ast
        .comptime_blocks(file_module(&ast))
        .map(|(id, _)| ast.comptime_block_name(id, &lines))
        .collect();
    assert_eq!(names, ["comptime@3:3", "comptime@4:1"]);

    // Without a position in the line index, or without the block, the
    // name has no line and column.
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let short = LineIndex::new("").unwrap();
    assert_eq!(ast.comptime_block_name(block, &short), "comptime@?:?");
    let empty = single_file(source.whole());
    assert_eq!(empty.comptime_block_name(block, &lines), "comptime@?:?");
    assert_eq!(empty.comptime_block(block), None);
}

#[test]
fn compile_time_names_show_a_one_based_position_or_question_marks() {
    let lines = LineIndex::new("a\n  b").unwrap();
    let start = lines.line_col(4.into()).unwrap();
    assert_eq!(backseat_ast::comptime_name(Some(start)), "comptime@2:3");
    assert_eq!(backseat_ast::comptime_name(None), "comptime@?:?");
}

/// The IDs of the reference program's AST.
fn reference_ids() -> ReferenceIds {
    reference_ast(&Source::new("answer.bs", REFERENCE_SOURCE)).1
}

/// The one module of the AST of a single file.
fn file_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}

/// An AST with one module, with the empty path, whose root has
/// `provenance`: the store of a single file without declarations.
fn single_file(provenance: Provenance) -> Ast {
    let mut ast = Ast::new();
    ast.add_module(backseat_base::ModulePath::empty(), provenance)
        .unwrap();
    ast
}

/// The first module of `ast` in module-path order, whose transaction a
/// test begins.
fn first_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}
