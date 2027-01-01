//! The grammar declarations in the AST (decision 0032, §5, §6, §18;
//! decision 0033, §8, §10): operator and precedence declarations, the
//! prelude directive and operator imports, lowered from the CST, with their
//! accessors and their lines in the dump, compared with a reviewed `insta`
//! snapshot.
#![cfg(test)]

use backseat_ast::{Ast, ModuleId, lower};
use backseat_base::{LineIndex, SourceMap};
use backseat_syntax::{Fixity, parse};

/// A file with the directive, an operator import, a name import and the
/// declarations of decision 0032, interleaved with functions and a class.
const TEXT: &str = "prelude = false;

import digits::operator <>;
import digits::Joining;

export precedence Wide above Joining below Multiplicative, core::Tight,;

function f() ~> I32 { 0 }

export infix operator ~~ (Wide, right) = digits::chain;

class C {}

prefix operator - (core::Negation) = negate;
precedence Lonely;
infix operator => (Wide) = bad;
postfix operator ! (Wide) = bang;
";

/// Lowers `text` as a single file and returns the AST and its only
/// module.
fn lowered(text: &str) -> (Ast, ModuleId) {
    let mut sources = SourceMap::new();
    let file = sources.add("main.bs", text).unwrap();
    let ast = lower(&parse(file, text).unwrap()).unwrap();
    let module = ast.modules().next().unwrap();
    (ast, module)
}

#[test]
fn the_declarations_are_lowered() {
    let (ast, module) = lowered(TEXT);
    assert!(ast.prelude(module).unwrap().opts_out());
    let imports: Vec<_> = ast.imports(module).map(|(_, import)| import).collect();
    assert_eq!(imports[0].operator(), Some("<>"));
    assert!(!imports[0].is_erroneous());
    assert_eq!(imports[0].segments().len(), 1);
    assert_eq!(imports[1].operator(), None);
    // Declarations whose symbol or fixity the parser rejected are not
    // lowered.
    let operators: Vec<_> = ast.operators(module).collect();
    assert_eq!(operators.len(), 2);
    let (id, chain) = operators[0];
    assert!(chain.is_exported());
    assert_eq!(chain.fixity(), Fixity::Infix);
    assert_eq!(chain.symbol(), "~~");
    assert_eq!(chain.group()[0].text(), "Wide");
    assert_eq!(chain.associativity().unwrap().text(), "right");
    assert_eq!(chain.transformer().len(), 2);
    assert!(ast.operator_provenance(id).is_some());
    let (_, negation) = operators[1];
    assert_eq!(negation.fixity(), Fixity::Prefix);
    assert!(negation.associativity().is_none());
    let groups: Vec<_> = ast.precedence_decls(module).collect();
    assert_eq!(groups.len(), 2);
    let (id, wide) = groups[0];
    assert!(wide.is_exported());
    assert_eq!(wide.name().text(), "Wide");
    assert_eq!(wide.above().len(), 1);
    assert_eq!(wide.below().len(), 2);
    assert_eq!(ast.precedence(id), Some(wide));
    assert!(ast.precedence_provenance(id).is_some());
    assert!(!groups[1].1.is_exported());
}

#[test]
fn the_dump_shows_the_declarations_in_source_order() {
    let (ast, _) = lowered(TEXT);
    insta::assert_snapshot!(ast.dump(&LineIndex::new(TEXT).unwrap()));
}

#[test]
fn a_file_without_directive_has_none() {
    let (ast, module) = lowered("prelude = true;\nfunction prelude() ~> I32 { 0 }\n");
    assert!(!ast.prelude(module).unwrap().opts_out());
    let (ast, module) = lowered("function prelude() ~> I32 { 0 }\n");
    assert!(ast.prelude(module).is_none());
    assert_eq!(ast.operators(module).count(), 0);
}

#[test]
fn erroneous_operator_imports_are_marked() {
    for text in [
        "import m::operator =;\n",
        "import m::operator <> x;\n",
        "import m::operator <>\n",
    ] {
        let (ast, module) = lowered(text);
        let (_, import) = ast.imports(module).next().unwrap();
        assert!(import.is_erroneous(), "{text}");
    }
}
