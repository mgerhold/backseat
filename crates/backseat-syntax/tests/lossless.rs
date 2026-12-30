//! Losslessness and robustness of the lexer, the structural parser and the
//! expression stage over a corpus of valid, invalid and generated inputs,
//! including the compile-time syntax of decision 0009, the compile-time
//! blocks, statements, unit literal and token sequences of decisions 0013
//! and 0016, the parameters, extern declarations and unsafe blocks of
//! decision 0017, the imports, exports and project files of decision 0025,
//! the initializations of decision 0026, and the runs, reserved characters
//! and hygiene marker `#` of decisions 0032 and 0035:
//! the concatenated token texts and the CST text (of the structural and of
//! the full CST) equal the input, the tokens and the CSTs are well-formed and
//! follow the trivia attachment rule, every diagnostic span lies within the
//! input and has a label text (#115), the CST structure does not depend on
//! trivia, the CST depth is bounded, and neither lexing nor parsing panics
//! (a panic fails the test).
//!
//! Generated inputs come from a fixed-seed pseudo-random generator, so the
//! corpus is deterministic and failures are reproducible.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, TextRange, TextSize};
use backseat_diagnostics::Severity;
use backseat_syntax::cst::{AstNode as _, Block, Expr};
use backseat_syntax::{
    Associativity, OperatorEnvironment, Parse, SyntaxKind, SyntaxNode, lex, parse,
    parse_project_file, parse_structure, parse_with_environment,
};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The second reference program of Milestone 2, `examples/comptime-let.bs`
/// (decision 0009).
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The first reference program of Milestone 3a, `examples/inject-answer.bs`
/// (decision 0016, Examples).
const INJECT_ANSWER_PROGRAM: &str = include_str!("../../../examples/inject-answer.bs");

/// The second reference program of Milestone 3a, `examples/inject-helper.bs`
/// (decision 0016, Examples).
const INJECT_HELPER_PROGRAM: &str = include_str!("../../../examples/inject-helper.bs");

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017,
/// Examples).
const FIRST_OUTPUT_PROGRAM: &str = include_str!("../../../examples/hi.bs");

/// The reference program of Milestone 3b, `examples/reflect.bs` (decision
/// 0021 §15).
const REFLECT_PROGRAM: &str = include_str!("../../../examples/reflect.bs");

/// The example `pick` of decision 0017 (Examples): parameters at runtime
/// and at compile time.
const PICK_PROGRAM: &str = "function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
";

/// The example `print` of decision 0017 (Examples): a helper with a
/// parameter.
const PRINT_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
";

/// The modules of the companion programs of decision 0025 (Examples): "A
/// legal circular import" (`main`, `shapes`, `census`), "A cross-module
/// cycle" (`a`, `b`), "Imports and names" (`main`, `census`), "Unsupported
/// forms", "An ambiguous first segment", "An exposed class", "Extern
/// functions in several modules" (`a`, `b`) and "Formatting imports".
const MODULE_PROGRAMS: &[&str] = &[
    "import shapes::Point;

function main() ~> I32 {
    Point::seen()
}
",
    "import census::count;

export class Point {
    x: I32;

    comptime {
        inject(`{
            function seen() ~> I32 {
                $(field_count(Self))
            }
        }`);
    }

    y: I32;
}

export function total() ~> I32 {
    count()
}
",
    "import shapes::Point;

export function count() ~> I32 {
    Point::seen()
}
",
    "import b::two;

export function one() ~> I32 { 1 }

comptime {
    two();
}
",
    "import a::one;

export function two() ~> I32 { 2 }

comptime {
    one();
}
",
    "import shape::Point;
import shapes::Pointt;
import census::helper;
import census::count;

function count() ~> I32 {
    0
}

function main() ~> I32 {
    count()
}
",
    "function helper() ~> I32 {
    1
}

export function count() ~> I32 {
    helper()
}
",
    "import shapes::*;
import shapes::Point as P;
import geometry::shapes;
import shapes::Point::seen;
",
    "function shapes() ~> I32 {
    0
}

export function count() ~> I32 {
    shapes::size()
}
",
    "class Hidden {
    x: I32;
}

export class Shape {
    h: Hidden;
}
",
    "export unsafe extern function putchar(c: I32) ~> I32;\n",
    "unsafe extern function putchar(c: I32) ~> Unit;\n",
    "// geometry helpers

import shapes::Point; // the class
// counts the points
import census::count;
function main() ~> I32 {
    0
}
",
];

/// The programs of decision 0026 (Examples), each module as a file: the
/// reference program's `shapes` and `derive`, the companion "future events
/// only", and the examples of what an initialization rejects, of
/// registrations in the wrong place, of a failed hook run and of a name of
/// the handler's module.
const INIT_PROGRAMS: &[&str] = &[
    "// src/shapes.bs
import census::count;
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
",
    "// src/derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
",
    "function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}

class Before {
    a: I32;
}

comptime {
    on_class_complete(add_fields);
}

class After {
    a: I32;
    b: I32;
}

function main() ~> I32 {
    After::fields()
}
",
    "init {
    inject(`{ function f() ~> I32 { 1 } }`);
    read_env(`{ PORT }`);
    helper();
}

function helper() ~> Unit { }
",
    "function add_tag(T: Type) ~> Unit {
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
",
    "// src/shapes.bs
import derive::add_tag;

init {
    on_class_complete(add_tag);
}

export class Point {
    tag: I32;
}
",
    "// src/derive.bs
function helper() ~> I32 {
    1
}

export function add_one(T: Type) ~> Unit {
    inject(`{ function one() ~> I32 { helper() } }`);
}
",
];

/// Project files (decision 0025, §1): the reference program's, and invalid
/// ones.
const PROJECT_FILES: &[&str] = &[
    "// project.bs\nproject shapes_demo;\n",
    "project a; project b;",
    "project ShapesDemo;",
    "project shapes-demo;",
    "project ;",
    "/* c */ import a::b; project x; function main() ~> I32 { 0 } € project",
    "project `{ ; }` x;",
];

/// Hand-written valid and invalid inputs.
const CORPUS: &[&str] = &[
    "",
    // Runs, runs next to fixed tokens and comments, reserved characters and
    // the marker `#` (decision 0032, §1; decision 0035, §1).
    "a+=b x*-1 x * -1 ~~> a::-b a!=b x..y ::: -> => */ <> |> == +-*/%<>=&|^~:",
    "+//c\n+/* c */-~><::+:: :- -:",
    "! ? . @ # $ \\ ' \" ` [ ] ## [[ ]] +#- !! ..",
    "function main() ~> I32 { comptime let x =-1; a <> b; x*-1 }",
    "function f(x:-I32, y::I32) ~> I32 { #x }",
    "class A { x:-I32; #y: I32; }",
    "import a::**; import b::*-; import c::-*;",
    "#x function main() ~> I32 { `{ #helper(1) `{ #x }` $(#y) $(`{ #z }`) }` }",
    "comptime { inject(`{ #helper }`); }",
    // Trivia after `#` is labeled on the trivia (`E0021`), so it is left out here.
    "function f() ~> TokenSequence { `{ #a::b #c :: /* c */ d #+ #1 #`{ #g }` # }` }",
    " ",
    "\n",
    "\r\n",
    "\r",
    "\r\r\n\n\r",
    "function",
    "_",
    "function main() ~> I32 {\r\n    answer()\r\n}\r\n",
    "function main() I32 { 42 }",
    "function main() ~> I32 { 1 + 2; }",
    "// comment",
    "// comment\r",
    "/* block */",
    "/* /* nested */ */",
    "/* /* unterminated */",
    "/*/",
    "/*",
    "*/",
    "~/* */>",
    "~>~>~~>>",
    "0x 0b102 0X1F 1__000 1_000_ 0x_FF 007 42u8 0x1g 42é 1.5",
    "0",
    "0_",
    "00",
    "0x_",
    "9999999999999999999999999999999999999999",
    "cafe\u{301} größe 数 _1 __",
    "\u{FEFF}",
    "\u{FEFF}\u{FEFF}",
    "a\u{FEFF}b",
    "€→🦀",
    "\u{0}\u{1}\u{7F}\u{85}\u{A0}\u{2028}\u{2029}\u{3000}",
    "// \u{202E} \u{2066}\n/* \u{202A}\r */",
    "٣ x٣ \u{301}",
    "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
    // Structural errors.
    "function answer() ~> I32 {\n    42\n\nfunction main() ~> I32 {\n    answer()\n}\n",
    "function main() ~> {\n    42\n}\n",
    "function main() {\n    42\n}\n",
    "function main(x, y: I32) ~> I32 { 42 }",
    "function main(x ~> I32 { 42 }",
    "function a() ~> I32 { 1 }\n+ 1 }\nfunction b() ~> I32 { 2 }\n",
    "function main() ~> I32 + 1 { 42 }",
    "function main() ~> I32 42 }\nfunction b() ~> I32 { 2 }",
    "function main(\nfunction b() ~> I32 { 2 }",
    "function function main() ~> I32 {}",
    "function main main() ~> I32 {}",
    "function ma€in() ~> I32 { 0x }",
    "function main) ~> }",
    "} } { { function",
    "// leading\nfunction/* a */answer/* b */(/* c */)/* d */~>/* e */I32/* f */{/* g */42/* h */}// i\n",
    // Expressions.
    "function main() ~> I32 { answer }",
    "function main() ~> I32 { f()() }",
    "function main() ~> I32 { 42() }",
    "function main() ~> I32 { f(1, g(x), h()(2),) }",
    "function main() ~> I32 {\n    f( // c\n        a, /* d */\n        b,\n    ) // e\n}",
    "function main() ~> I32 { answer(,) }",
    "function main() ~> I32 { f(1,,2) }",
    "function main() ~> I32 { f(,1) }",
    "function main() ~> I32 { 1 + 2 }",
    "function main() ~> I32 { f(1 + 2, 3) }",
    "function main() ~> I32 { -1 }",
    "function main() ~> I32 { 42; }",
    "function main() ~> I32 { ; f(;, 1;) }",
    "function main() ~> I32 { 1 2 }",
    "function main() ~> I32 { (42) }",
    "function main() ~> I32 { f((1, 2), { 3, ) }, 4) }",
    "function main() ~> I32 { { 42 } }",
    "function main() ~> I32 { f { 42 } }",
    "function main() ~> I32 { f()) }",
    "function main() ~> I32 { _ }",
    "function main() ~> I32 { f(1 2) }",
    "function main() ~> I32 { f(g(1 }",
    "function main() ~> I32 { f(1, }",
    "function main() ~> I32 { f(a€b) € }",
    "function main() ~> I32 { function f() ~> I32 {} }",
    "function main() ~> I32 { ~> , ) }",
    // Compile-time syntax (decision 0009).
    "function main() ~> I32 {\n    comptime answer()\n}\n",
    "function main() ~> I32 { comptime f()() }",
    "function main() ~> I32 { f(comptime g(), comptime 1,) }",
    "function main() ~> I32 { comptime let x = 1; comptime let x = x; comptime x }",
    "function main() ~> I32 { comptime let x = 1; }",
    "function main() ~> I32 {\n    // c\n    comptime /* a */ let /* b */ x /* c */ = /* d */ 1 /* e */ ; // f\n    comptime x // g\n}",
    "function main() ~> I32 { comptime comptime x }",
    "function main() ~> I32 { comptime f(comptime g()) }",
    "function main() ~> I32 { comptime let x = comptime f(); x }",
    "function main() ~> I32 { comptime let x = comptime let y = 1; 2; }",
    "function main() ~> I32 { let value = 42; value }",
    "function main() ~> I32 { comptime { answer() } }",
    "function main() ~> I32 { comptime let = 1; comptime let x 42; }",
    "function main() ~> I32 { comptime let x: I32 = 1; comptime x }",
    "function main() ~> I32 { comptime let x = ; comptime let; comptime let }",
    "function main() ~> I32 {\n    comptime let value = answer()\n    comptime value\n}\n",
    "function main() ~> I32 { comptime ; comptime ) comptime }",
    "function main() ~> I32 { 1 comptime let x = 1; 42; x; }",
    "function main() ~> I32 { f(comptime let x = 1) let comptime }",
    "function main() ~> I32 { comptime let x = f(1;, comptime) + = ;",
    "function let() ~> I32 { 1 }\nfunction comptime() ~> I32 { 2 }",
    "comptime let x = 1;\nfunction main() ~> I32 { 42 }",
    // Compile-time blocks, statements and the unit literal (decision 0013).
    "comptime { }",
    "comptime {}\ncomptime { // c\n}\n",
    "comptime /* a */ { answer(); answer() }",
    "function main() ~> I32 { nothing(); comptime let value = 42; nothing(); comptime value }",
    "function nothing() ~> Unit { unit }\nfunction f() ~> unit { }",
    "function unit() ~> I32 { unit() }",
    "comptime { f();; ; }",
    "comptime { comptime let x = answer(); }",
    "comptime { let x = 1; }",
    "comptime { comptime answer(); comptime { } }",
    "function main() ~> I32 { comptime { 42 } }",
    "function main() ~> I32 { 1 2 }",
    "comptime answer();\ncomptime\ncomptime let x = 1;\nfunction main() ~> I32 { 0 }",
    "function main( comptime { } ~> I32",
    "function main() ~> comptime { }",
    "comptime { 42",
    "comptime",
    "42 comptime { } 43 function",
    // Token sequences (decision 0016).
    "comptime { inject(`{ function answer() ~> I32 { 42 } }`); }",
    "comptime { inject(`{ /* }` */ // }`\n }`); }",
    "comptime { inject(`{ function f() ~> I32 { 1 } ); }",
    "comptime { inject(`{ function f() ~> I32 { 42 }`); }",
    "function main() ~> I32 { 42 }`",
    "function main() ~> I32 { f() `{ x }` }",
    "function main() ~> I32 { { 1 }` }",
    "function make() ~> TokenSequence { `{ function make() ~> TokenSequence { `{ x }` } }` }",
    "function main() ~> I32 { f(`{ , ) }`, `{ ( }`, + `{ x }`) }",
    "`{ function f() ~> I32 { 1 } }`\nfunction main() ~> I32 { 0 }",
    "`{ function f() ~> I32 { 1 }\nfunction main() ~> I32 { 0 }",
    "function main(`{ ) }`) ~> I32 { 0 }",
    "function main() `{ ~> }` I32 { 0 }",
    "` { }`{ ``{ }}` `",
    "comptime { `{ `{ }",
    "comptime { `{ { } }`; `{",
    "function main() ~> I32 { comptime let x = `{ y }`; comptime `{ comptime }` }",
    // Parameters, extern declarations and unsafe blocks (decision 0017).
    "function f(a: I32, b: Unit,) ~> I32 { b }",
    "function f(a: I32 , /* c */ b /* d */ : /* e */ TokenSequence) ~> I32 { a }",
    "function f(x) ~> I32 { 0 }",
    "function f(,) ~> I32 { 0 }
function g(a: I32,,) ~> I32 { 0 }",
    "function f(x I32, y: , z: 42, : I32, w: unit) ~> I32 { 0 }",
    "function f(a: I32 b: I32) I32 { 0 }",
    "function f(a: g(x, y), b: I32) ~> I32 { 0 }",
    "function f(a: I32 ~> I32 { 0 }",
    "function f(a: `{ ) }`) ~> I32 { 0 }",
    "unsafe extern function putchar(c: I32) ~> I32;
unsafe extern function exit(status: I32) ~> Unit;",
    "extern function putchar(c: I32) ~> I32;",
    "extern function (c: I32) ~> I32;",
    "unsafe function f() ~> I32 { 0 }",
    "unsafe extern \"C\" function f() ~> I32;",
    "unsafe extern \"C function f() ~> I32;",
    "extern \" { } function f() ~> I32;",
    "unsafe extern function f() ~> I32 { 0 }
function main() ~> I32 { 0 }",
    "unsafe extern function f() ~> I32 { `{ } }`
function main() ~> I32 { 0 }",
    "unsafe extern function f() { 0 }",
    "unsafe extern function f(c: I32 ~> I32;",
    "unsafe extern function f() ~> I32",
    "unsafe extern f() ~> I32;",
    "unsafe 42 function f() ~> I32;",
    "unsafe unsafe extern function f() ~> I32;",
    "extern extern function f() ~> I32;",
    "unsafe",
    "extern",
    "function f() ~> I32;",
    "function unsafe() ~> I32 { 0 }
function extern() ~> I32 { 0 }",
    "function main() ~> I32 { unsafe { } }",
    "function main() ~> I32 { unsafe { f(); g(); 0 } }",
    "function main() ~> I32 { unsafe { f(); }; unsafe { 1 } }",
    "function main() ~> I32 { unsafe { f(); } 0 }",
    "function main() ~> I32 { f(unsafe { 1 }, comptime unsafe { 2 }) }",
    "function main() ~> I32 { unsafe { unsafe { unsafe { 1 } } } }",
    "function main() ~> I32 { unsafe { f }() }",
    "function main() ~> I32 { unsafe { f }(1)(2); unsafe { T }::f() }",
    "function main() ~> I32 { unsafe putchar(1) }",
    "function main() ~> I32 { unsafe extern function f() ~> I32; 0 }",
    "function main() ~> I32 { unsafe }",
    "function main() ~> I32 { unsafe { comptime let x = 1; x } }",
    "function main() ~> I32 { unsafe { let x = 1; } }",
    "function main() ~> I32 { unsafe { f(1 } }",
    "function main() ~> I32 { unsafe { 1 2 } 3 }",
    "function main() ~> I32 { unsafe { comptime 1 } }",
    "function main() ~> I32 { comptime unsafe { comptime 1 } }",
    "function main() ~> I32 { comptime let x = unsafe { 1 }; unsafe { x } }",
    "function main() ~> I32 { unsafe { `{ } }` } }",
    "function main() ~> I32 { unsafe { { 1 } } }",
    "function main() ~> I32 { unsafe { 1 }`",
    "function main() ~> I32 { unsafe {",
    "function main() ~> I32 { f(unsafe { , 1) }",
    "comptime { unsafe { f(); } unsafe { comptime let x = 1; } }",
    "comptime { inject(`{ unsafe extern function f() ~> I32; }`); }",
    // Milestone 3b: classes, members, type positions, paths, anonymous
    // classes and splices (decisions 0020, 0021 and 0022).
    "class Point { x: I32; y: I32; }",
    "class A { function f() ~> I32 { 1 } comptime { } x: Box(I32); }",
    "class A { x: I32 = 0; public function f() ~> I32 { 1 } y: I32; }",
    "class A { public private x: I32; protected }",
    "class A { 42 + { ; } `{ ; }`; x: I32; }",
    "class A { class B { x: I32; } unsafe extern function f() ~> I32; }",
    "class A { comptime f(); x I32; y: ; z: I32 w: I32; }",
    "class A { x: I32;\n\nclass B { }",
    "class { x: I32; }",
    "class A",
    "class A x: I32; }",
    "class A { }`",
    "class A { ) }` y: I32; }",
    "public function f() ~> I32 { 0 }",
    "function f(x::I32, y: Box(I32)::T, z: class { a: I32; }) ~> P::Make() { 0 }",
    "function f(a: Box(I32 { 0 }",
    "function f(a: class { x: I32;",
    "function f(a: Box(comptime I32)) ~> Box(class { }) { 0 }",
    "function f(\nclass A { }",
    "function main() ~> I32 { Box(I32)::get() }",
    "function main() ~> I32 { a::b::c(); f()::g; a::; ::a; 1::a }",
    "function main() ~> I32 { class { x: I32; }; class A { }; class; class { comptime { } } }",
    "function main() ~> I32 { pick(class { }, class { y: I32; }) }",
    "function main() ~> I32 { unsafe { class B { } } }",
    "comptime { inject(`{ x: $(f(g(1), `{ ) }`)); y: $(g()); }`); }",
    "comptime { inject(`{ `{ $(nested) }` $(outer) $ (x) }`); }",
    "comptime { inject(`{ $() $( /* c */ ) $(1 2) $(comptime x) }`); }",
    "comptime { inject(`{ $(1 }`); }",
    "comptime { inject(`{ $(",
    "$(x) class A { $(y) }",
    // Unclosed anonymous classes end before the next `class` that starts a
    // member (decision 0020, §2).
    "function f(x: class { a: class { b: I32; }; c: I32;\nfunction g() ~> Unit { }\nclass B { }",
    "function f() ~> class { a: class { b: I32; };\nclass B { }",
    "function f(x: Box(I32, class { a: I32;\nclass B { }",
    "function f() ~> I32 { pick(class { a: class { b: I32; }; c: I32;\nclass B { }",
    "comptime { unsafe { f(class { `{ class { }` a: I32;\nclass B { }",
    "class A { x: class { a: class { b: I32; };\nclass B { }",
    // Imports, `export` and `project` (decision 0025).
    "import a::b; import c; export function f() ~> I32 { 0 } import d::e;",
    "import a::*; import a::B as C; import a::{b, c}; export import a::b; import ; import a::",
    "import a::{b, `{ } }` {c}; import a b c; import $(x);",
    "export class A { export x: I32; } export comptime { } export unsafe extern function f();",
    "unsafe export extern function f() ~> I32; export export 1 export",
    "class A { import a::b; x: I32\nexport class B { project: I32; }",
    "project x; function project() ~> I32 { project() } project y",
    "function f(x: I32 import a::b; function g() export class C { }",
    // Initializations (decision 0026).
    "init { } init { on_class_complete(f) } export init { } function f() ~> I32 { 0 } init { }",
    "init; init init $(x) init { comptime let x = 1; comptime f(); } import a::b;",
    "class A { init { } x: I32; public init; init y: I32; }",
    "function main() ~> I32 { init { } } init { init { }; `{ init { } }`; }",
    "init { on_class_complete(f)",
    "comptime { inject(`{ init { } export init { } }`); }",
    // Operators and parentheses (decision 0032).
    // With bound names, marked paths and attributes (decisions 0035, 0036).
    "[[a]] function main() ~> I32 { `{ #a + #b::c * (#d) $(x + -y) #+ #(1) }`; -(x) + #y }",
    "[[a, b]] export function f() ~> I32 { [[c]] -1 + 2; (#x) * [[d]] }",
    "class C { [[a]] x: Array(I32, 2 * -5); [[b]] function g() ~> I32 { -a ** b } }",
    "function main() ~> I32 { -a * (b + c) - d |> f(x) ** -2 ** 3 }",
    "function main() ~> I32 { (42) + ((f))(x) + (comptime f)(x); (1 + 2) * 3 }",
    "function main() ~> I32 { a == b == c; a + b %% c; a %% b + c * d; - -x; --x; x*--y }",
    "function main() ~> I32 { a <+ b + c; -a ** b; -a * b; -a + b }",
    "function main() ~> I32 { (); (a, b); (1 }",
    "function main() ~> I32 { (Point)::seen(); x * comptime y; -comptime f() }",
    "function main() ~> I32 { 1 +; f(1 +, 2); f(1 + ); (1 + ) a = b; a : b; a => b }",
    "function f() ~> I32 + 1 { 0 } function g(x: -I32, y: (I32)) ~> Array(I32, 2 * 5) { 0 }",
    "class C { x: Array(I32, 2 * -5); y: (I32); z: *I32; }",
    "function main() ~> I32 { `{ $(a + b) $(-(c)) }`; unsafe { -1 + 2 } }",
];

/// Lexes `text` in `file` and checks every invariant of the result.
fn check(file: FileId, text: &str) {
    let lexed = lex(file, text).unwrap();
    assert_eq!(lexed.text(), text);

    // Losslessness: the token texts concatenate to the input.
    let concatenated: String = lexed
        .tokens()
        .iter()
        .map(|&token| lexed.token_text(token))
        .collect();
    assert_eq!(concatenated, text, "not lossless");

    // The tokens are non-empty, contiguous and cover the input.
    let mut end = TextSize::new(0);
    for &token in lexed.tokens() {
        assert_eq!(token.range().start(), end, "gap or overlap in {text:?}");
        assert!(!token.range().is_empty(), "empty token in {text:?}");
        end = token.range().end();
    }
    assert_eq!(usize::from(end), text.len());

    // Every diagnostic is an error whose primary label lies within the input
    // on character boundaries.
    for diagnostic in lexed.diagnostics() {
        assert_eq!(diagnostic.severity(), Severity::Error);
        let span = diagnostic.primary_label().unwrap().span();
        assert_eq!(span.file(), file);
        let range = span.range();
        assert!(!range.is_empty(), "empty label in {text:?}");
        assert!(usize::from(range.end()) <= text.len());
        assert!(text.is_char_boundary(range.start().into()));
        assert!(text.is_char_boundary(range.end().into()));
    }

    // Lexing is deterministic.
    let again = lex(file, text).unwrap();
    assert_eq!(again.tokens(), lexed.tokens());
    assert_eq!(again.diagnostics(), lexed.diagnostics());

    check_cst(file, text);
}

/// An environment with operators of every kind (decision 0032): the groups
/// `Pipeline < Additive < Multiplicative < Negation < Power`, a
/// non-associative `==` below `Additive`, an unrelated `%%`, a prefix `-`
/// and `--`, and an operator `<+` of an error group.
fn operators() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let pipeline = environment.add_group("Pipeline");
    let comparison = environment.add_group("Comparison");
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    let power = environment.add_group("Power");
    let mixing = environment.add_group("Mixing");
    let unknown = environment.add_error_group("Unknown");
    for (higher, lower) in [
        (comparison, pipeline),
        (additive, comparison),
        (multiplicative, additive),
        (negation, multiplicative),
        (power, negation),
    ] {
        environment.add_relation(higher, lower).unwrap();
    }
    environment.add_infix("|>", pipeline, Associativity::Left);
    environment.add_infix("==", comparison, Associativity::None);
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("-", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_infix("**", power, Associativity::Right);
    environment.add_infix("%%", mixing, Associativity::Left);
    environment.add_infix("<+", unknown, Associativity::Left);
    environment.add_prefix("-", negation);
    environment.add_prefix("--", negation);
    environment
}

/// The parsing entry points: the structural parser alone, both stages with
/// the empty environment and both stages with [`operators`].
fn parsers() -> [fn(FileId, &str) -> Parse; 3] {
    [
        |file, text| parse_structure(file, text).unwrap(),
        |file, text| parse(file, text).unwrap(),
        |file, text| parse_with_environment(file, text, &operators()).unwrap(),
    ]
}

/// The maximum depth of a CST node below the root: a token group is at depth
/// 3, a statement in it at depth 4, and the tree of an expression is at most
/// 256 nodes high. An unsafe block counts as one of these levels; its body,
/// token group and statement nodes add three more. An anonymous class counts
/// as one level as well (decision 0020, §2); its body, a static function in
/// it, the function's body, token group and statement add five more.
const MAX_NODE_DEPTH: usize = 4 + 6 * 256;

/// Parses `text` in `file` with every entry point and checks every invariant
/// of the CSTs and the diagnostics.
fn check_cst(file: FileId, text: &str) {
    let [structure, full, with_operators] = parsers().map(|parser| parser(file, text));
    for parse in [&structure, &full, &with_operators] {
        check_parse(file, text, parse);
    }
    for parse in [&full, &with_operators] {
        check_expressions(text, parse);
        // The expression stage adds diagnostics to those of the structural
        // parser, which keep their order.
        let mut all = parse.diagnostics().iter().peekable();
        for diagnostic in structure.diagnostics() {
            while all.next_if(|other| *other != diagnostic).is_some() {}
            assert_eq!(all.next(), Some(diagnostic), "missing in {text:?}");
        }
    }
    // Parsing is deterministic.
    for (parser, parse) in parsers()
        .into_iter()
        .zip([&structure, &full, &with_operators])
    {
        let again = parser(file, text);
        assert_eq!(again.green(), parse.green());
        assert_eq!(again.diagnostics(), parse.diagnostics());
    }
}

/// Checks the expression nodes of `parse`, a full CST: every token group
/// contains statements, then at most one expression, then at most one error
/// node, and nothing else; the statement and expression nodes have the
/// expected children; and no node is deeper than [`MAX_NODE_DEPTH`].
fn check_expressions(text: &str, parse: &Parse) {
    for group in parse
        .syntax()
        .descendants()
        .filter(|node| node.kind() == SyntaxKind::TokenGroup)
    {
        let kinds: Vec<_> = group.children().map(|node| node.kind()).collect();
        let statements = kinds
            .iter()
            .take_while(|&&kind| matches!(kind, SyntaxKind::ComptimeLet | SyntaxKind::ExprStmt))
            .count();
        let valid = match &kinds[statements..] {
            [] | [SyntaxKind::ErrorNode] => true,
            [expression] | [expression, SyntaxKind::ErrorNode] => Expr::can_cast(*expression),
            _ => false,
        };
        assert!(valid, "token group children {kinds:?} in {text:?}");
    }
    for node in parse.syntax().descendants() {
        let children: Vec<_> = node.children().map(|child| child.kind()).collect();
        let kind = node.kind();
        if matches!(
            kind,
            SyntaxKind::Literal | SyntaxKind::NameRef | SyntaxKind::UnitLiteral
        ) {
            assert_eq!(children, [], "{text:?}");
        } else if check_milestone_3b_node(text, kind, &children) {
            // Checked there.
        } else if kind == SyntaxKind::ExprStmt {
            assert_eq!(children.len(), 1, "{text:?}");
            assert!(Expr::can_cast(children[0]), "{text:?}");
            assert_eq!(
                node.last_token().map(|token| token.kind()),
                Some(SyntaxKind::Semicolon),
                "{text:?}"
            );
        } else if kind == SyntaxKind::ComptimeBlock {
            assert_eq!(children, [SyntaxKind::Block], "{text:?}");
        } else if kind == SyntaxKind::UnsafeBlock {
            // The body, unless no `{` follows `unsafe`.
            let valid = matches!(children.as_slice(), [] | [SyntaxKind::Block]);
            assert!(valid, "unsafe block children {children:?} in {text:?}");
        } else if kind == SyntaxKind::Block {
            assert_eq!(children, [SyntaxKind::TokenGroup], "{text:?}");
        } else if kind == SyntaxKind::ParameterList {
            assert!(
                children
                    .iter()
                    .all(|&kind| matches!(kind, SyntaxKind::Parameter | SyntaxKind::ErrorNode)),
                "{text:?}"
            );
        } else if kind == SyntaxKind::Parameter {
            let valid = matches!(
                children.as_slice(),
                [] | [SyntaxKind::TypeName | SyntaxKind::TypeExpr]
            );
            assert!(valid, "parameter children {children:?} in {text:?}");
        } else if kind == SyntaxKind::Call {
            assert_eq!(children.len(), 2, "{text:?}");
            assert!(Expr::can_cast(children[0]), "{text:?}");
            assert_eq!(children[1], SyntaxKind::ArgumentList, "{text:?}");
        } else if kind == SyntaxKind::ArgumentList {
            assert!(
                children
                    .iter()
                    .all(|&kind| Expr::can_cast(kind) || kind == SyntaxKind::ErrorNode),
                "{text:?}"
            );
        } else if matches!(kind, SyntaxKind::ComptimeLet | SyntaxKind::ComptimeExpr) {
            // At most the initializer or operand, and the error node of the
            // rest of the body if the depth limit is reached in it.
            let valid = match children.as_slice() {
                [] | [SyntaxKind::ErrorNode] => true,
                [expression] | [expression, SyntaxKind::ErrorNode] => Expr::can_cast(*expression),
                _ => false,
            };
            assert!(valid, "{kind:?} children {children:?} in {text:?}");
        } else if matches!(
            kind,
            SyntaxKind::ParenExpr | SyntaxKind::InfixExpr | SyntaxKind::PrefixExpr
        ) {
            check_operator_node(text, kind, &children);
        } else if kind == SyntaxKind::ErrorNode {
            // Only attributes, which an error node of the structural parser
            // may hold (decision 0036, §6), are nodes inside an error node.
            assert!(
                children.iter().all(|&kind| matches!(
                    kind,
                    SyntaxKind::Attribute | SyntaxKind::AttributeArgs | SyntaxKind::ErrorNode
                )),
                "error node children {children:?} in {text:?}"
            );
        } else if kind == SyntaxKind::Attribute {
            let valid = matches!(children.as_slice(), [] | [SyntaxKind::AttributeArgs]);
            assert!(valid, "attribute children {children:?} in {text:?}");
        } else if kind == SyntaxKind::AttributeArgs {
            assert_eq!(children, [], "{text:?}");
        }
        let depth = node.ancestors().count() - 1;
        assert!(depth <= MAX_NODE_DEPTH, "node too deep in {text:?}");
    }
}

/// Checks the children `children` of a parenthesized expression or an
/// operator application of `kind` in the full CST of `text`: the operands or
/// the contents, each possibly missing, and the error node of the rest of
/// the body or of the parentheses.
fn check_operator_node(text: &str, kind: SyntaxKind, children: &[SyntaxKind]) {
    let operands = children
        .iter()
        .take_while(|&&child| Expr::can_cast(child))
        .count();
    let most = if kind == SyntaxKind::InfixExpr { 2 } else { 1 };
    let valid = operands <= most && matches!(&children[operands..], [] | [SyntaxKind::ErrorNode]);
    assert!(valid, "{kind:?} children {children:?} in {text:?}");
}

/// Checks the children `children` of a node of `kind` in the full CST of
/// `text` if it is a node of the syntax of Milestone 3b (decisions 0020,
/// 0021 and 0022), and returns whether it is one.
fn check_milestone_3b_node(text: &str, kind: SyntaxKind, children: &[SyntaxKind]) -> bool {
    // One expression, and the error node of the rest of a splice or of an
    // expression that is too deep.
    let expression = |children: &[SyntaxKind]| match children {
        [SyntaxKind::ErrorNode] => true,
        [expression] | [expression, SyntaxKind::ErrorNode] => Expr::can_cast(*expression),
        _ => false,
    };
    if kind == SyntaxKind::TokenSequence {
        // Only the splices and the marked paths of the literal are nodes
        // (decision 0021, §4; decision 0035, §2).
        assert!(
            children
                .iter()
                .all(|&kind| matches!(kind, SyntaxKind::Splice | SyntaxKind::MarkedPath)),
            "{text:?}"
        );
    } else if kind == SyntaxKind::MarkedPath {
        // A marked path's tokens only.
        assert_eq!(children, [], "{text:?}");
    } else if kind == SyntaxKind::Splice {
        assert!(
            children.is_empty() || expression(children),
            "splice children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::TypeExpr {
        assert!(
            expression(children),
            "type children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::Path {
        assert_eq!(children.len(), 1, "{text:?}");
        assert!(Expr::can_cast(children[0]), "{text:?}");
    } else if kind == SyntaxKind::ClassExpr {
        assert!(
            matches!(children, [] | [SyntaxKind::ClassBody]),
            "class children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::Class {
        // Error nodes of the header recovery, then at most one body.
        let header = children
            .strip_suffix(&[SyntaxKind::ClassBody])
            .unwrap_or(children);
        assert!(
            header.iter().all(|&kind| kind == SyntaxKind::ErrorNode),
            "class children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::ClassBody {
        assert!(
            children.iter().all(|&kind| matches!(
                kind,
                SyntaxKind::Field
                    | SyntaxKind::Function
                    | SyntaxKind::ComptimeBlock
                    | SyntaxKind::ExternDecl
                    | SyntaxKind::ErrorNode
            )),
            "class body children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::ImportDecl {
        // The skipped rest of an erroneous import (decision 0025, §6).
        assert!(
            children.iter().all(|&kind| kind == SyntaxKind::ErrorNode),
            "import children {children:?} in {text:?}"
        );
    } else if kind == SyntaxKind::ProjectDecl {
        // Outside `project.bs`, only the three tokens (decision 0025, §1).
        assert_eq!(children, [], "{text:?}");
    } else if kind == SyntaxKind::Field {
        // Its attributes (decision 0036), the type position, and the error
        // node of the skipped rest.
        let is_type =
            |kind: SyntaxKind| matches!(kind, SyntaxKind::TypeName | SyntaxKind::TypeExpr);
        let attributes = children
            .iter()
            .take_while(|&&kind| kind == SyntaxKind::Attribute)
            .count();
        let valid = match &children[attributes..] {
            [] | [SyntaxKind::ErrorNode] => true,
            [ty] | [ty, SyntaxKind::ErrorNode] => is_type(*ty),
            _ => false,
        };
        assert!(valid, "field children {children:?} in {text:?}");
    } else {
        return false;
    }
    true
}

/// Checks every invariant of `parse`, the CST of `text` in `file`, and its
/// diagnostics.
fn check_parse(file: FileId, text: &str, parse: &Parse) {
    let root = parse.syntax();
    assert_eq!(root.kind(), SyntaxKind::SourceFile);

    // Losslessness: the CST text is the input, and its tokens are the
    // lexer's tokens.
    assert_eq!(root.to_string(), text, "CST not lossless");
    let lexed = lex(file, text).unwrap();
    let cst_tokens: Vec<_> = root
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .map(|token| (token.kind(), token.text_range()))
        .collect();
    let lexer_tokens: Vec<_> = lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), token.range()))
        .collect();
    assert_eq!(cst_tokens, lexer_tokens, "CST tokens differ in {text:?}");

    // Node and token kinds are used as intended, and the trivia attachment
    // rule holds.
    for element in root.descendants_with_tokens() {
        assert_eq!(element.kind().is_node(), element.as_node().is_some());
    }
    for node in root.descendants() {
        check_trivia_attachment(&node, text);
    }

    // The lexical diagnostics are included, and every diagnostic is an
    // error whose primary label lies within the input on character
    // boundaries, in order, and has a label text, so that the renderer never
    // draws an empty label line (#115). Syntax diagnostics may have empty
    // spans.
    let mut lexical = lexed.diagnostics().as_slice().to_vec();
    lexical.sort_by_key(|diagnostic| diagnostic.primary_label().unwrap().span().range().start());
    let mut lexical = lexical.iter().peekable();
    for diagnostic in parse.diagnostics() {
        if lexical.peek() == Some(&diagnostic) {
            lexical.next();
        }
    }
    assert_eq!(
        lexical.next(),
        None,
        "lexical diagnostic missing in {text:?}"
    );
    let mut previous_start = TextSize::new(0);
    for diagnostic in parse.diagnostics() {
        assert_eq!(diagnostic.severity(), Severity::Error);
        let label = diagnostic.primary_label().unwrap();
        assert!(
            label.message().is_some_and(|message| !message.is_empty()),
            "diagnostic without a label text in {text:?}: {diagnostic:?}"
        );
        let span = label.span();
        assert_eq!(span.file(), file);
        let range = span.range();
        assert!(usize::from(range.end()) <= text.len());
        assert!(text.is_char_boundary(range.start().into()));
        assert!(text.is_char_boundary(range.end().into()));
        assert!(range.start() >= previous_start, "unordered in {text:?}");
        previous_start = range.start();
    }
}

/// Checks the trivia attachment rule for `node`: a token group may start
/// and end with trivia; every other node except the root starts with a
/// non-trivia token and ends with one, unless it ends with an unclosed body,
/// which extends to the end of the file.
fn check_trivia_attachment(node: &SyntaxNode, text: &str) {
    if matches!(node.kind(), SyntaxKind::SourceFile | SyntaxKind::TokenGroup) {
        return;
    }
    let Some(first) = node.first_token() else {
        panic!("empty {:?} node in {text:?}", node.kind());
    };
    assert!(
        !first.kind().is_trivia(),
        "{node:?} starts with trivia in {text:?}"
    );
    // `last_token` is `None` if the node ends with an empty token group;
    // then the last token in preorder decides.
    let last = node.last_token().or_else(|| {
        node.descendants_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .last()
    });
    if last.is_none_or(|last| last.kind().is_trivia()) {
        let unclosed_body = node
            .descendants()
            .filter_map(Block::cast)
            .any(|block| block.r_brace().is_none());
        assert!(unclosed_body, "{node:?} ends with trivia in {text:?}");
        assert_eq!(
            usize::from(node.text_range().end()),
            text.len(),
            "{node:?} in {text:?}"
        );
    }
}

/// The structure of a CST without trivia: the node kinds (entered and left)
/// and the non-trivia tokens with their texts, in preorder.
fn skeleton(parse: &Parse) -> Vec<String> {
    parse
        .syntax()
        .preorder_with_tokens()
        .filter_map(|event| match event {
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Node(node)) => {
                Some(format!("{:?}", node.kind()))
            }
            rowan::WalkEvent::Leave(rowan::NodeOrToken::Node(_)) => Some("end".to_owned()),
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Token(token))
                if !token.kind().is_trivia() =>
            {
                Some(format!("{:?} {:?}", token.kind(), token.text()))
            }
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Token(_))
            | rowan::WalkEvent::Leave(rowan::NodeOrToken::Token(_)) => None,
        })
        .collect()
}

/// Checks that the CST structure and the messages of the diagnostics
/// outside trivia do not change when every trivia token of `text` is
/// replaced by a single space (decision 0008, §7: which functions exist
/// depends only on non-trivia tokens).
fn check_trivia_independence(file: FileId, text: &str) {
    let lexed = lex(file, text).unwrap();
    let trivia: Vec<TextRange> = lexed
        .tokens()
        .iter()
        .filter(|token| token.kind().is_trivia())
        .map(|token| token.range())
        .collect();
    let canonical: String = lexed
        .tokens()
        .iter()
        .map(|&token| {
            if token.kind().is_trivia() {
                " "
            } else {
                lexed.token_text(token)
            }
        })
        .collect();
    for parser in parsers() {
        check_trivia_independence_of(file, text, &canonical, &trivia, parser);
    }
}

/// Checks that `parser` produces the same CST structure and messages of the
/// diagnostics outside `trivia` for `text` and for `canonical`, the text
/// with every trivia token replaced by a space.
fn check_trivia_independence_of(
    file: FileId,
    text: &str,
    canonical: &str,
    trivia: &[TextRange],
    parser: fn(FileId, &str) -> Parse,
) {
    let messages = |text: &str, trivia: &[TextRange]| -> Vec<String> {
        parser(file, text)
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                let range = diagnostic.primary_label().unwrap().span().range();
                !trivia
                    .iter()
                    .any(|token| !range.is_empty() && token.contains_range(range))
            })
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect()
    };
    assert_eq!(
        skeleton(&parser(file, text)),
        skeleton(&parser(file, canonical)),
        "{text:?}"
    );
    assert_eq!(messages(text, trivia), messages(canonical, &[]), "{text:?}");
}

/// A file ID for the tests. The lexer only uses it for diagnostic spans, so
/// it need not belong to a file with the lexed text.
fn file_id() -> FileId {
    SourceMap::new().add("test.bs", "").unwrap()
}

/// Checks every prefix of `text` that ends on a character boundary.
fn check_prefixes(file: FileId, text: &str) {
    for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
        check(file, text.get(..end).unwrap());
    }
}

#[test]
fn every_prefix_of_the_reference_program() {
    let file = file_id();
    check_prefixes(file, REFERENCE_PROGRAM);
    check_prefixes(file, &REFERENCE_PROGRAM.replace('\n', "\r\n"));
}

#[test]
fn every_prefix_of_the_comptime_let_reference_program() {
    let file = file_id();
    check_prefixes(file, COMPTIME_LET_PROGRAM);
    check_prefixes(file, &COMPTIME_LET_PROGRAM.replace('\n', "\r\n"));
    for (end, _) in COMPTIME_LET_PROGRAM
        .char_indices()
        .chain([(COMPTIME_LET_PROGRAM.len(), ' ')])
    {
        check_trivia_independence(file, COMPTIME_LET_PROGRAM.get(..end).unwrap());
    }
}

#[test]
fn every_prefix_of_the_milestone_3a1_programs() {
    let file = file_id();
    for program in [FIRST_OUTPUT_PROGRAM, PICK_PROGRAM, PRINT_PROGRAM] {
        check_prefixes(file, program);
        check_prefixes(file, &program.replace('\n', "\r\n"));
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            check_trivia_independence(file, program.get(..end).unwrap());
        }
    }
}

#[test]
fn every_prefix_of_the_milestone_3a_reference_programs() {
    let file = file_id();
    for program in [INJECT_ANSWER_PROGRAM, INJECT_HELPER_PROGRAM] {
        check_prefixes(file, program);
        check_prefixes(file, &program.replace('\n', "\r\n"));
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            check_trivia_independence(file, program.get(..end).unwrap());
        }
    }
}

#[test]
fn every_prefix_of_the_milestone_3b_reference_program() {
    let file = file_id();
    check_prefixes(file, REFLECT_PROGRAM);
    check_prefixes(file, &REFLECT_PROGRAM.replace('\n', "\r\n"));
    for (end, _) in REFLECT_PROGRAM
        .char_indices()
        .chain([(REFLECT_PROGRAM.len(), ' ')])
    {
        check_trivia_independence(file, REFLECT_PROGRAM.get(..end).unwrap());
    }
}

#[test]
fn every_prefix_of_the_milestone_3c1_companion_programs() {
    let file = file_id();
    for program in MODULE_PROGRAMS {
        check_prefixes(file, program);
        check_prefixes(file, &program.replace('\n', "\r\n"));
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            check_trivia_independence(file, program.get(..end).unwrap());
        }
    }
}

#[test]
fn every_prefix_of_the_milestone_3c2_examples() {
    let file = file_id();
    for program in INIT_PROGRAMS {
        check_prefixes(file, program);
        check_prefixes(file, &program.replace('\n', "\r\n"));
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            check_trivia_independence(file, program.get(..end).unwrap());
        }
    }
}

#[test]
fn every_prefix_of_the_project_files() {
    let file = file_id();
    for text in PROJECT_FILES.iter().chain(CORPUS).chain(MODULE_PROGRAMS) {
        for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let prefix = text.get(..end).unwrap();
            for suggested_name in [None, Some("demo"), Some("Demo")] {
                check_project_file(file, prefix, suggested_name);
            }
        }
    }
}

/// Parses `text` in `file` as a project file and checks the invariants of
/// the CST and the diagnostics: the CST is lossless and has the lexer's
/// tokens, follows the trivia attachment rule and has the expected shape,
/// every diagnostic is an error whose primary label lies within the input
/// and has a label text, at most one `E0063` is reported, and parsing is
/// deterministic.
fn check_project_file(file: FileId, text: &str, suggested_name: Option<&str>) {
    let parse = parse_project_file(file, text, suggested_name).unwrap();
    let root = parse.syntax();
    assert_eq!(root.kind(), SyntaxKind::ProjectFile);
    assert_eq!(root.to_string(), text, "CST not lossless");
    let lexed = lex(file, text).unwrap();
    let cst_tokens: Vec<_> = root
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .map(|token| (token.kind(), token.text_range()))
        .collect();
    let lexer_tokens: Vec<_> = lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), token.range()))
        .collect();
    assert_eq!(cst_tokens, lexer_tokens, "CST tokens differ in {text:?}");
    for node in root.descendants() {
        if node.kind() != SyntaxKind::ProjectFile {
            check_trivia_attachment(&node, text);
        }
        let children: Vec<_> = node.children().map(|child| child.kind()).collect();
        let kind = node.kind();
        let valid = if kind == SyntaxKind::ProjectFile {
            children
                .iter()
                .all(|&kind| matches!(kind, SyntaxKind::ProjectDecl | SyntaxKind::ErrorNode))
        } else if kind == SyntaxKind::ProjectDecl {
            matches!(children.as_slice(), [] | [SyntaxKind::ErrorNode])
        } else {
            kind == SyntaxKind::ErrorNode && children.is_empty()
        };
        assert!(valid, "{:?} children {children:?} in {text:?}", node.kind());
    }
    let declarations = root
        .children()
        .filter(|node| node.kind() == SyntaxKind::ProjectDecl)
        .count();
    assert!(declarations <= 1, "{text:?}");
    let mut previous_start = TextSize::new(0);
    let mut project_file_errors = 0;
    for diagnostic in parse.diagnostics() {
        assert_eq!(diagnostic.severity(), Severity::Error);
        let label = diagnostic.primary_label().unwrap();
        assert!(label.message().is_some_and(|message| !message.is_empty()));
        let range = label.span().range();
        assert!(usize::from(range.end()) <= text.len());
        assert!(text.is_char_boundary(range.start().into()));
        assert!(range.start() >= previous_start, "unordered in {text:?}");
        previous_start = range.start();
        if diagnostic
            .code()
            .is_some_and(|code| code.as_str() == "E0063")
        {
            project_file_errors += 1;
        }
    }
    assert!(project_file_errors <= 1, "{text:?}");
    // A name only with a declaration.
    assert!(parse.name().is_none() || declarations == 1, "{text:?}");
    let again = parse_project_file(file, text, suggested_name).unwrap();
    assert_eq!(again.green(), parse.green());
    assert_eq!(again.diagnostics(), parse.diagnostics());
}

#[test]
fn corpus_and_all_its_prefixes() {
    let file = file_id();
    for text in CORPUS {
        check_prefixes(file, text);
    }
}

#[test]
fn cst_structure_does_not_depend_on_trivia() {
    let file = file_id();
    for text in CORPUS.iter().copied().chain([REFERENCE_PROGRAM]) {
        for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
            check_trivia_independence(file, text.get(..end).unwrap());
        }
    }
}

/// A xorshift64 pseudo-random generator with a fixed seed.
struct Rng(u64);

impl Rng {
    /// The next pseudo-random number.
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A pseudo-random index below `len`.
    fn below(&mut self, len: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(len).unwrap()).unwrap()
    }
}

/// Fragments that exercise the lexer's decisions, combined at random.
const FRAGMENTS: &[&str] = &[
    "function",
    "main",
    "_",
    "a",
    "Z",
    "é",
    "e",
    "\u{301}",
    "数",
    "0",
    "1",
    "7",
    "9",
    "0x",
    "0o",
    "0b",
    "0X",
    "f",
    "u8",
    "__",
    "/",
    "*",
    "/*",
    "*/",
    "//",
    "~",
    ">",
    "~>",
    "(",
    ")",
    "{",
    "}",
    ",",
    ".",
    "+",
    ";",
    " ",
    "\t",
    "\n",
    "\r",
    "\r\n",
    "\u{FEFF}",
    "\u{202E}",
    "\u{A0}",
    "€",
    "🦀",
    "\u{0}",
    "٣",
    "comptime",
    "let",
    "comptimes",
    "=",
    "==",
    "unit",
    "`",
    "`{",
    "}`",
    "unsafe",
    "extern",
    "unsafes",
    ":",
    "\"",
    "class",
    "public",
    "private",
    "protected",
    "classes",
    "::",
    "$",
    "$(",
    "import",
    "export",
    "project",
    "-",
    "<",
    "%",
    "&",
    "|",
    "^",
    "+=",
    "|>",
    "#",
    "!",
    "?",
    "@",
    "[",
    "]",
];

#[test]
fn generated_fragment_sequences() {
    let file = file_id();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..5_000 {
        let len = rng.below(24);
        let text: String = (0..len)
            .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
            .collect();
        check(file, &text);
    }
}

/// Fragments of function declarations, combined at random to produce
/// inputs close to valid declarations.
const STRUCTURAL_FRAGMENTS: &[&str] = &[
    "function",
    " ",
    " ",
    "\n",
    "main",
    "I32",
    "(",
    ")",
    "~>",
    "{",
    "}",
    "42",
    "answer()",
    "+",
    ",",
    "_",
    "// c\n",
    "/* c */",
    "€",
    "function main() ~> I32 {",
    "function f() ~> I32 { 1 }",
    "comptime",
    "let",
    ";",
    "=",
    "comptime let x = 1;",
    "comptime {",
    "comptime { f(); }",
    "`{",
    "}`",
    "`{ function f() ~> I32 { 1 } }`",
    "unit",
    "unsafe",
    "extern",
    "unsafe extern function",
    ":",
    "x: I32",
    "x: I32, ",
    "\"C\"",
    "unsafe extern function f(c: I32) ~> I32;",
    "unsafe { f(); }",
    "class",
    "class A {",
    "class A { x: I32; }",
    "x: Box(I32);",
    "public ",
    "::",
    "$(",
    "Box(",
    "class { ",
    "import a::b;",
    "import ",
    "export ",
    "project x;",
    "a::",
    "as",
    "init",
    "init { }",
    "init { on_class_complete(f); }",
];

#[test]
fn generated_structural_sequences() {
    let file = file_id();
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let text: String = (0..len)
            .map(|_| STRUCTURAL_FRAGMENTS[rng.below(STRUCTURAL_FRAGMENTS.len())])
            .collect();
        check(file, &text);
        check_trivia_independence(file, &text);
    }
}

#[test]
fn generated_arbitrary_characters() {
    let file = file_id();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let text: String = (0..len)
            .map(|_| {
                // Mostly ASCII, sometimes any Unicode scalar value.
                let raw = if rng.below(4) == 0 {
                    u32::try_from(rng.next() % 0x11_0000).unwrap()
                } else {
                    u32::try_from(rng.next() % 0x80).unwrap()
                };
                char::from_u32(raw).unwrap_or('\u{FFFD}')
            })
            .collect();
        check(file, &text);
    }
}

/// Fragments of bodies, combined at random to produce inputs close to
/// valid and invalid expressions.
const EXPRESSION_FRAGMENTS: &[&str] = &[
    "f",
    "answer",
    "42",
    "0x",
    "(",
    "(",
    ")",
    ")",
    ",",
    ",",
    " ",
    "\n",
    "+",
    ";",
    "_",
    "{",
    "}",
    "// c\n",
    "/* c */",
    "€",
    "f(",
    "g()",
    "1,",
    "~>",
    "comptime ",
    "comptime ",
    "let ",
    "x",
    "=",
    ";",
    "comptime let x = ",
    "comptime let ",
    "unit",
    "`{ ",
    "`{ ",
    " }`",
    " }`",
    "`",
    "f();",
    "unsafe { ",
    "unsafe { ",
    "unsafe ",
    "extern ",
    "::",
    "a::b",
    "class { ",
    "class ",
    "x: I32; ",
    "$(",
    "$( ",
    "public ",
];

#[test]
fn generated_block_sequences() {
    let file = file_id();
    let mut rng = Rng(0x4F1B_BCDC_BFA5_3E0B);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let body: String = (0..len)
            .map(|_| EXPRESSION_FRAGMENTS[rng.below(EXPRESSION_FRAGMENTS.len())])
            .collect();
        let text = format!("comptime {{ {body} }}");
        check(file, &text);
        check_trivia_independence(file, &text);
        check(file, &format!("comptime {{ {body}"));
    }
}

#[test]
fn generated_expression_sequences() {
    let file = file_id();
    let mut rng = Rng(0x8CB9_2BA7_2F3D_8DD7);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let body: String = (0..len)
            .map(|_| EXPRESSION_FRAGMENTS[rng.below(EXPRESSION_FRAGMENTS.len())])
            .collect();
        let text = format!("function main() ~> I32 {{ {body} }}");
        check(file, &text);
        check_trivia_independence(file, &text);
        // Also as an unclosed body.
        check(file, &format!("function main() ~> I32 {{ {body}"));
    }
}

/// Fragments of operator expressions (decision 0032), combined at random.
const OPERATOR_FRAGMENTS: &[&str] = &[
    "x",
    "f",
    "1",
    "(",
    "(",
    ")",
    ")",
    ",",
    " ",
    "\n",
    "// c\n",
    "/* c */",
    "+",
    "-",
    "--",
    "*",
    "**",
    "|>",
    "==",
    "%%",
    "<+",
    "<>",
    "=",
    "!",
    "::",
    "comptime ",
    "unit",
    ";",
    "`{ $(",
    " }`",
    "#",
    "#x",
    "[[a]] ",
    "[[",
    "]]",
];

#[test]
fn generated_operator_sequences() {
    let file = file_id();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let body: String = (0..len)
            .map(|_| OPERATOR_FRAGMENTS[rng.below(OPERATOR_FRAGMENTS.len())])
            .collect();
        let text = format!("function main() ~> I32 {{ {body} }}");
        check(file, &text);
        check_trivia_independence(file, &text);
        check(file, &format!("function main() ~> I32 {{ {body}"));
    }
}

#[test]
fn deeply_nested_expressions() {
    let file = file_id();
    for depth in [126, 127, 128, 129, 255, 256, 257, 20_000] {
        let calls = format!("{}{}", "f(".repeat(depth), ")".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {calls} }}"));
        check(file, &format!("function main() ~> I32 {{ {calls}"));
        let chain = format!("f{}", "()".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {chain} }}"));
        let arguments = format!("f({})", "f(1, ".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {arguments} }}"));
        let mixed = format!("{}{}", "f()(".repeat(depth), ")".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {mixed} }}"));
    }
    check(
        file,
        &format!("function main() ~> I32 {{ {} }}", "(".repeat(100_000)),
    );
    check(
        file,
        &format!("function main() ~> I32 {{ f{} }}", ")".repeat(100_000)),
    );
    check(
        file,
        &format!("function main() ~> I32 {{ f({}) }}", ",".repeat(100_000)),
    );
    // Operators and parentheses add a level each (decision 0032, §14).
    for depth in [126, 127, 128, 254, 255, 256, 257, 20_000] {
        let parens = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {parens} }}"));
        check(file, &format!("function main() ~> I32 {{ {parens}"));
        let chain = format!("x{}", " + x".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {chain} }}"));
        let right = format!("x{}", " ** x".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {right} }}"));
        let prefixes = format!("{}x", "- ".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {prefixes} }}"));
        let mixed = format!("{}x{}", "-(x + ".repeat(depth), ")".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {mixed} }}"));
    }
    // Compile-time expressions add a level each (decision 0009, §3).
    for depth in [126, 127, 128, 255, 256, 257, 20_000] {
        let comptimes = "comptime ".repeat(depth);
        check(file, &format!("function main() ~> I32 {{ {comptimes}x }}"));
        check(
            file,
            &format!("function main() ~> I32 {{ comptime let x = {comptimes}x; x }}"),
        );
        let mixed = format!("{}x{}", "f(comptime ".repeat(depth), ")".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {mixed} }}"));
        check(file, &format!("function main() ~> I32 {{ {mixed}"));
        let calls = format!("{}{}", "f(".repeat(depth), ")".repeat(depth));
        check(
            file,
            &format!("function main() ~> I32 {{ comptime let x = {calls}; comptime {calls} }}"),
        );
    }
    check(
        file,
        &format!(
            "function main() ~> I32 {{ {} x }}",
            "comptime let x = 1;".repeat(100_000)
        ),
    );
    // Unsafe blocks add a level each (decision 0017, Grammar).
    for depth in [126, 127, 128, 255, 256, 257, 20_000] {
        let blocks = format!("{}x{}", "unsafe { ".repeat(depth), " }".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {blocks} }}"));
        check(file, &format!("function main() ~> I32 {{ {blocks}"));
        let statements = format!("{}x{}", "unsafe { f(); ".repeat(depth), " }".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {statements} }}"));
        let mixed = format!(
            "{}x{}",
            "f(unsafe { comptime ".repeat(depth),
            " })".repeat(depth)
        );
        check(file, &format!("function main() ~> I32 {{ {mixed} }}"));
        let calls = format!("{}{}", "f(".repeat(depth), ")".repeat(depth));
        check(
            file,
            &format!("function main() ~> I32 {{ unsafe {{ unsafe {{ {calls} }} }} }}"),
        );
    }
}

#[test]
fn deeply_nested_classes_paths_and_splices() {
    let file = file_id();
    // Anonymous classes, paths and splices add levels too (decision 0020,
    // §2; decision 0021, §4).
    // Each nested class parses the classes inside it again, so the deepest
    // inputs are the slowest; the limit is between 256 and 257.
    for depth in [1, 2, 85, 86, 256, 257] {
        let classes = format!(
            "{}x{}",
            "class { function f() ~> I32 { ".repeat(depth),
            " } }".repeat(depth)
        );
        check(file, &format!("function main() ~> I32 {{ {classes} }}"));
        if depth < 256 {
            check(file, &format!("function main() ~> I32 {{ {classes}"));
        }
        let fields = format!(
            "{}I32{}",
            "x: class { y: ".repeat(depth),
            "; }".repeat(depth)
        );
        check(file, &format!("class P {{ {fields}; }}"));
        check(file, &format!("function f() ~> {fields} {{ 0 }}"));
        let arguments = format!(
            "{}I32{}",
            "x: Box(class { y: Box(".repeat(depth),
            "); })".repeat(depth)
        );
        check(file, &format!("class P {{ {arguments}; }}"));
        let path = format!("P{}", "::f()".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {path} }}"));
        check(file, &format!("class P {{ x: {path}; }}"));
        let splices = format!("{}x{}", "`{ $(".repeat(depth), ") }`".repeat(depth));
        check(file, &format!("function main() ~> I32 {{ {splices} }}"));
        check(file, &format!("function main() ~> I32 {{ {splices}"));
        let mixed = format!(
            "{}x{}",
            "f(`{ $(class { function g() ~> I32 { unsafe { comptime ".repeat(depth),
            " } } }) }`)".repeat(depth)
        );
        check(file, &format!("function main() ~> I32 {{ {mixed} }}"));
    }
}

#[test]
fn large_inputs_do_not_overflow_the_stack() {
    let file = file_id();
    check(file, &"/*".repeat(100_000));
    check(
        file,
        &format!("{}{}", "/*".repeat(100_000), "*/".repeat(100_000)),
    );
    check(file, &"9".repeat(100_000));
    check(file, &format!("0x{}", "_".repeat(100_000)));
    check(file, &"€".repeat(100_000));
    check(file, &"x".repeat(100_000));
    check(file, &"\r".repeat(100_000));
    check(
        file,
        &format!("function main() ~> I32 {}", "{".repeat(100_000)),
    );
    check(file, &"}".repeat(100_000));
    check(file, &"function ".repeat(100_000));
    check(file, &"unsafe ".repeat(20_000));
    check(file, &"extern ".repeat(20_000));
    check(
        file,
        &format!("function f({}) ~> I32 {{}}", "x: I32, ".repeat(20_000)),
    );
    check(
        file,
        &format!(
            "function main() ~> I32 {{ {} }}",
            "unsafe { ".repeat(100_000)
        ),
    );
    check(
        file,
        &format!(
            "function main() ~> I32 {{ {} }}",
            "unsafe { f(); } ".repeat(20_000)
        ),
    );
    check(file, &format!("function main({}", "(".repeat(100_000)));
    check(file, &"function main() ~> I32 {}\n".repeat(10_000));
    check(file, &"comptime {}\n".repeat(10_000));
    check(file, &"`{".repeat(100_000));
    check(file, &"}`".repeat(100_000));
    check(file, &format!("comptime {{ {} }}", "`{ {".repeat(100_000)));
    check(
        file,
        &format!(
            "comptime {{ {}{} }}",
            "`{ {".repeat(100_000),
            "} }`".repeat(100_000)
        ),
    );
}
