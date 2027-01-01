//! Before/after tests for the formatting of classes, paths, anonymous classes and splices:
//! decision 0020, §12 (`docs/decisions/0020-classes-and-type-values.md`) and decision 0021, §15
//! (`docs/decisions/0021-reflection.md`), amendments of decision 0008, with the owner's answers
//! on #339.
//!
//! Every case is also checked against the guarantees of decision 0008, §9, for its input, its
//! expected output and every prefix of its input; so are the reference program of Milestone 3b
//! (`reflect.bs`) and its compressed form, the examples of decisions 0020 and 0021 and
//! generated inputs.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/cases.rs"]
mod cases;

#[path = "support/generate.rs"]
mod generate;

use cases::{assert_formats, cases};
use generate::{Random, declarations};
use guarantees::{assert_guarantees, format};

cases! {
    // Class layout (decision 0020, §12).

    /// `class Point {` at column 1, members one level deeper, `}` alone at column 1.
    class_layout:
        "class   Point{x:I32;y : I32 ;}"
        => "class Point {\n    x: I32;\n    y: I32;\n}\n";
    /// A truly empty class is `class P { }`, also with blank lines between the braces.
    empty_class:
        "class P {}\nclass Q {\n\n}\n"
        => "class P { }\n\nclass Q { }\n";
    /// `class Name;` stays on one line, with one blank line to other declarations (decision
    /// 0033, §15). A nested class, whatever its form, is not supported yet and stays as written.
    shorthand_class:
        "export  class Marker ;class Point{x:I32;}\nclass  Q;"
        => "export class Marker;\n\nclass Point {\n    x: I32;\n}\n\nclass Q;\n";
    /// A function without a body is on one line, with or without a signature, its attributes
    /// on their own lines above it (decision 0033, §15; decision 0036, §15).
    function_without_body:
        "[[intrinsic::read_env]] export function read_env( name:TokenSequence )~>I32 ;\nfunction  Memoize ;"
        => "[[intrinsic::read_env]]\nexport function read_env(name: TokenSequence) ~> I32;\n\nfunction Memoize;\n";
    /// A long function without a body is split like a header (decision 0017, §9).
    long_function_without_body:
        "function a_rather_long_function_name(first_parameter: TokenSequence, second_parameter: TokenSequence) ~> I32;"
        => "function a_rather_long_function_name(\n    first_parameter: TokenSequence,\n    second_parameter: TokenSequence,\n) ~> I32;\n";
    /// A comment-only class has one comment per line.
    comment_only_class:
        "class P { /* a */ /* b */ }"
        => "class P {\n    /* a */\n    /* b */\n}\n";
    /// A comment after `{` moves into the class.
    comment_after_brace_moves_into_class:
        "class P { // c\n  x: I32; }"
        => "class P {\n    // c\n    x: I32;\n}\n";
    /// `{ // c` followed by `}` is a comment-only class.
    comment_after_brace_of_comment_only_class:
        "class P { // c\n}"
        => "class P {\n    // c\n}\n";
    /// Comments between `class`, the name and `{` are in continuation positions.
    comments_in_class_header:
        "class/* a */P/* b */{ x: I32; }"
        => "class /* a */ P /* b */ {\n    x: I32;\n}\n";
    /// A line comment in the header puts the rest on a continuation line; the members stay one level deeper than `class`.
    line_comment_in_class_header:
        "class P // the point\n{ x: I32; }"
        => "class P // the point\n    {\n    x: I32;\n}\n";

    // Blank lines between members (decision 0020, §12).

    /// Exactly one blank line around static functions and blocks, whatever the member next to them.
    blank_line_around_functions_and_blocks:
        "class P {\n    x: I32;\n    function f() ~> I32 { 1 }\n    comptime { }\n\n\n\n    function g() ~> I32 { 2 }\n    y: I32;\n}"
        => "class P {\n    x: I32;\n\n    function f() ~> I32 {\n        1\n    }\n\n    comptime { }\n\n    function g() ~> I32 {\n        2\n    }\n\n    y: I32;\n}\n";
    /// Between two fields, zero or one blank line is kept; several become one.
    blank_lines_between_fields_are_kept_as_zero_or_one:
        "class P {\n    a: I32;\n    b: I32;\n\n    c: I32;\n\n\n\n    d: I32;\n}"
        => "class P {\n    a: I32;\n    b: I32;\n\n    c: I32;\n\n    d: I32;\n}\n";
    /// No blank line after the `{` line or before the `}`.
    no_blank_line_after_brace_or_before_closing_brace:
        "class P {\n\n\n    x: I32;\n\n\n}"
        => "class P {\n    x: I32;\n}\n";
    /// Where a blank line is required and the gap has comments but none, it goes directly after the first member.
    comments_between_function_and_field:
        "class P {\n    function f() ~> I32 { 1 } // f\n    // About x.\n    x: I32;\n}"
        => "class P {\n    function f() ~> I32 {\n        1\n    } // f\n\n    // About x.\n    x: I32;\n}\n";
    /// Between two fields, blank lines next to comments become at most one, and none is added.
    comments_between_fields:
        "class P {\n    a: I32; // a\n    // About b.\n    b: I32;\n\n\n    // About c.\n\n\n    c: I32;\n}"
        => "class P {\n    a: I32; // a\n    // About b.\n    b: I32;\n\n    // About c.\n\n    c: I32;\n}\n";
    /// Exactly one blank line separates a class from the declarations before and after it.
    blank_line_around_class_among_declarations:
        "function f() ~> I32 { 1 }\nclass P { x: I32; }\n\n\n\nclass Q { }\nfunction main() ~> I32 { 0 }"
        => "function f() ~> I32 {\n    1\n}\n\nclass P {\n    x: I32;\n}\n\nclass Q { }\n\nfunction main() ~> I32 {\n    0\n}\n";

    // Fields (decision 0020, §12).

    /// `x: I32;`: no space before `:`, one after it, `;` directly after the type.
    field_spacing:
        "class P { x :I32 ; }"
        => "class P {\n    x: I32;\n}\n";
    /// Types are not aligned across fields.
    fields_are_not_aligned:
        "class P {\n    a:      I32;\n    longer: I32;\n}"
        => "class P {\n    a: I32;\n    longer: I32;\n}\n";
    /// Comments between the name, `:`, the type and `;` are in continuation positions.
    comments_in_fields:
        "class P {\n    x/* a */:/* b */I32/* c */; // d\n    y // e\n    : I32;\n}"
        => "class P {\n    x /* a */ : /* b */ I32 /* c */ ; // d\n    y // e\n        : I32;\n}\n";

    // Static functions and blocks (decision 0020, §12).

    /// Static functions and blocks are formatted like their module-level forms, one level deeper.
    static_functions_and_blocks_one_level_deeper:
        "class P{function f(a:I32)~>I32{comptime let x=a;unsafe{g(x)}}comptime{f(1);}}"
        => "class P {\n    function f(a: I32) ~> I32 {\n        comptime let x = a;\n        unsafe {\n            g(x)\n        }\n    }\n\n    comptime {\n        f(1);\n    }\n}\n";

    // Paths (decision 0020, §12).

    /// Paths are written `Point::seen()`, without spaces around `::`.
    path_spacing:
        "function main() ~> I32 { Point :: seen ( ) }"
        => "function main() ~> I32 {\n    Point::seen()\n}\n";
    /// Comments around `::` are in continuation positions.
    comments_around_colon_colon:
        "function main() ~> I32 { Point/* a */::/* b */seen() }"
        => "function main() ~> I32 {\n    Point /* a */ :: /* b */ seen()\n}\n";
    /// A line comment after `::` puts the rest on a continuation line.
    line_comment_after_colon_colon:
        "function main() ~> I32 { Point:: // a\nseen() }"
        => "function main() ~> I32 {\n    Point:: // a\n        seen()\n}\n";
    /// Chains are written like calls: `Outer(I32)::Make()::get()`.
    chained_paths:
        "class P { x: Outer ( I32 ) :: Make ( ) ; }\nfunction main() ~> I32 { Outer(I32)::Make()::get() }"
        => "class P {\n    x: Outer(I32)::Make();\n}\n\nfunction main() ~> I32 {\n    Outer(I32)::Make()::get()\n}\n";

    // Type positions with calls (decision 0020, §12; owner, #339).

    /// Calls in type positions are written like calls.
    calls_in_type_positions:
        "class P { x: Box( I32 , Box(I32) ); }\nfunction f(x: Box( I32 )) ~> Box( I32 ) { 0 }"
        => "class P {\n    x: Box(I32, Box(I32));\n}\n\nfunction f(x: Box(I32)) ~> Box(I32) {\n    0\n}\n";
    /// A field's argument list is split by the width, with the field's `;` following.
    field_argument_list_split_by_width:
        "class P {\n    value: combine_all_values(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa);\n}"
        => "class P {\n    value: combine_all_values(\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n    );\n}\n";
    /// A call on the left of `::` counts everything up to the token after the path's last call (owner, #339).
    call_on_the_left_of_a_path_split_by_width:
        "class P {\n    value: Outer(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaax)::Make();\n}"
        => "class P {\n    value: Outer(\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaax,\n    )::Make();\n}\n";
    /// Argument lists in header type positions are never split because of the width.
    header_type_positions_not_split_by_width:
        "function f(x: Box(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa)) ~> Box(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) { 0 }"
        => "function f(\n    x: Box(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa),\n) ~> Box(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) {\n    0\n}\n";
    /// An author's trailing comma or a comment that forces a line break splits an argument list in a header type position.
    header_type_position_split_by_trailing_comma:
        "function f(x: Box(I32,), y: Box(I32 // c\n)) ~> Box(I32,) { 0 }"
        => "function f(\n    x: Box(\n        I32,\n    ),\n    y: Box(\n        I32, // c\n    ),\n) ~> Box(\n    I32,\n) {\n    0\n}\n";

    // Anonymous classes (decision 0020, §12; owner, #339).

    /// In a field, `inner: class {` ends the line, the members are one level deeper than the field and `};` is at the field's level.
    anonymous_class_in_a_field:
        "class Outer { inner: class { x: I32; y: I32; }; other: class {}; }"
        => "class Outer {\n    inner: class {\n        x: I32;\n        y: I32;\n    };\n    other: class { };\n}\n";
    /// As an argument or a tail expression, whatever follows its `}` follows directly.
    anonymous_class_as_an_argument_and_tail:
        "function f() ~> I32 { g(class { x: I32; }, 1); class { } }"
        => "function f() ~> I32 {\n    g(class {\n        x: I32;\n    }, 1);\n    class { }\n}\n";
    /// In a header, the anonymous class is one level deeper than the line on which `class` stands.
    anonymous_class_in_a_header:
        "function f(x: class { a: I32; }) ~> class { } { 0 }"
        => "function f(x: class {\n    a: I32;\n}) ~> class { } {\n    0\n}\n";
    /// In a split parameter list, the members are one level deeper than the parameter's line (owner, #339).
    anonymous_class_in_a_split_parameter_list:
        "function f(x: class { a: I32; }, y: I32,) ~> I32 { 0 }"
        => "function f(\n    x: class {\n        a: I32;\n    },\n    y: I32,\n) ~> I32 {\n    0\n}\n";
    /// A field inside an anonymous class inside a header follows the field rule (owner, #339).
    field_in_anonymous_class_in_header_follows_field_rule:
        "function f(x: class { value: Box(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaxxxx); }) ~> I32 { 0 }"
        => "function f(x: class {\n    value: Box(\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaxxxx,\n    );\n}) ~> I32 {\n    0\n}\n";
    /// Anonymous classes nest, each one level deeper than the line of its `class`.
    nested_anonymous_classes:
        "class P { a: class { b: class { c: I32; }; function f() ~> I32 { g(class { d: I32; }) } }; }"
        => "class P {\n    a: class {\n        b: class {\n            c: I32;\n        };\n\n        function f() ~> I32 {\n            g(class {\n                d: I32;\n            })\n        }\n    };\n}\n";
    /// Comments in an anonymous class follow the class rules.
    comments_in_anonymous_class:
        "class P { a: class { // c\n x: I32; /* d */ }; b: class { /* e */ }; }"
        => "class P {\n    a: class {\n        // c\n        x: I32; /* d */\n    };\n    b: class {\n        /* e */\n    };\n}\n";

    // Syntax errors (decision 0020, §12; owner, #339).

    /// Only the erroneous members stay verbatim, with their leading comments (decision 0020, "Syntax errors in a class").
    decision_example_syntax_errors_in_a_class:
        "class Point {\n    x: I32 = 0;\n\n    // Leading.\n    public function seen() ~> I32 {\n        1\n    }\n\n    y:I32;\n  z  :  I32;\n}\nfunction main() ~> I32 { Point::seen() }"
        => "class Point {\n    x: I32 = 0;\n\n    // Leading.\n    public function seen() ~> I32 {\n        1\n    }\n\n    y: I32;\n    z: I32;\n}\n\nfunction main() ~> I32 {\n    Point::seen()\n}\n";
    /// An unclosed class is kept verbatim as a whole, up to the next `class`.
    unclosed_class_is_kept:
        "class A { x:I32;\nfunction  f()~>I32{0}\nclass B{y:I32;}"
        => "class A { x:I32;\nfunction  f()~>I32{0}\nclass B {\n    y: I32;\n}\n";
    /// A diagnostic on the class header keeps the whole class verbatim.
    erroneous_class_header_keeps_the_class:
        "class { x:I32; }\nclass P Q { x:I32; }\nfunction main()~>I32{0}"
        => "class { x:I32; }\nclass P Q { x:I32; }\nfunction main() ~> I32 {\n    0\n}\n";
    /// A diagnostic on the class's closing delimiter keeps the whole class verbatim.
    erroneous_closing_brace_keeps_the_class:
        "class P { x:I32; }`\nfunction main()~>I32{0}"
        => "class P { x:I32; }`\nfunction main() ~> I32 {\n    0\n}\n";
    /// A stray-token run in a class is erroneous text; the members around it are formatted.
    stray_tokens_in_a_class_are_kept:
        "class P {\n    a:I32;\n    42 + {  } ;\n    b:I32;\n}"
        => "class P {\n    a: I32;\n    42 + {  } ;\n    b: I32;\n}\n";
    /// Verbatim regions separated only by trivia merge.
    adjacent_erroneous_members_merge:
        "class P {\n  a:I32 = 1;\n  b : I32 = 2;\n    c:I32;\n}"
        => "class P {\n  a:I32 = 1;\n  b : I32 = 2;\n    c: I32;\n}\n";
    /// A missing `;` of the last member keeps only that member verbatim (owner, #339).
    missing_semicolon_of_the_last_field:
        "class Q {  x:I32;  y:I32 }\nclass R { function f() ~> I32 { 1 } y : I32 }"
        => "class Q {\n    x: I32;  y:I32 }\n\nclass R {\n    function f() ~> I32 {\n        1\n    } y : I32 }\n";
    /// A missing `;` before the next field keeps only that field verbatim (owner, #339).
    missing_semicolon_before_the_next_field:
        "class Q {\n    x : I32\n    y : I32;\n}"
        => "class Q {\n    x : I32\n    y: I32;\n}\n";
    /// An error inside an anonymous class makes the member that contains it erroneous.
    erroneous_member_in_anonymous_class_keeps_its_field:
        "class P {\n    a : class { x: I32 = 1; };\n    b : I32;\n}"
        => "class P {\n    a : class { x: I32 = 1; };\n    b: I32;\n}\n";
    /// A static function with a syntax error is kept verbatim with its leading comments.
    erroneous_static_function_is_kept:
        "class P {\n    // f\n    function f() I32 { 1 }\n    x :I32;\n}"
        => "class P {\n    // f\n    function f() I32 { 1 }\n    x: I32;\n}\n";

    // Token-sequence literals (decision 0021, §15; owner, #339).

    /// The reference program of decision 0021, §15, before and after.
    decision_example_reference_program:
        "class Point {\n    x: I32;\n\n    comptime {\n        inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`);\n    }\n\n    y: I32;\n}\n\nfunction main() ~> I32 {\n    Point::seen()\n}\n"
        => "class Point {\n    x: I32;\n\n    comptime {\n        inject(`{\n            function seen() ~> I32 {\n                $(field_count(Self))\n            }\n        }`);\n    }\n\n    y: I32;\n}\n\nfunction main() ~> I32 {\n    Point::seen()\n}\n";
    /// The example "A spliced name" of decision 0021, §15.
    decision_example_spliced_name:
        "function mirror(T: Type) ~> TokenSequence {\n    `{ $(field_name(T, 0)): I32; function $(field_name(T, 0))() ~> I32 { 0 } }`\n}\n"
        => "function mirror(T: Type) ~> TokenSequence {\n    `{\n        $(field_name(T, 0)): I32;\n\n        function $(field_name(T, 0))() ~> I32 {\n            0\n        }\n    }`\n}\n";
    /// The example "Class members" of decision 0021, §15.
    decision_example_class_members:
        "class Pair {\n    comptime {\n        inject(`{ a: I32; b: I32; function size() ~> I32 { 2 } }`);\n    }\n}\n"
        => "class Pair {\n    comptime {\n        inject(`{\n            a: I32;\n            b: I32;\n\n            function size() ~> I32 {\n                2\n            }\n        }`);\n    }\n}\n";
    /// A splice is written `$(expression)`, without inner spaces.
    splice_spacing:
        "function f() ~> TokenSequence { `{ function g() ~> I32 { $( h( 1 ) ) } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        function g() ~> I32 {\n            $(h(1))\n        }\n    }`\n}\n";
    /// Splices are units where a name or a type may stand, also of classes and extern declarations.
    splices_as_names_and_types:
        "function f() ~> TokenSequence { `{ class $(n) { $(m): $(T); } unsafe extern function $(e)(c: $(T)) ~> $(T); }` }"
        => "function f() ~> TokenSequence {\n    `{\n        class $(n) {\n            $(m): $(T);\n        }\n\n        unsafe extern function $(e)(c: $(T)) ~> $(T);\n    }`\n}\n";
    /// A splice is never split and gets no trailing comma; a call inside it splits with the splice's `)` following.
    call_in_a_splice_splits:
        "function f() ~> TokenSequence {\n    `{ function g() ~> I32 { $(combine(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa)) } }`\n}"
        => "function f() ~> TokenSequence {\n    `{\n        function g() ~> I32 {\n            $(combine(\n                aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n                aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,\n            ))\n        }\n    }`\n}\n";
    /// Comments inside a splice are in continuation positions.
    comments_in_a_splice:
        "function f() ~> TokenSequence { `{ function g() ~> I32 { $(/* a */ h() // b\n) } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        function g() ~> I32 {\n            $( /* a */ h() // b\n                )\n        }\n    }`\n}\n";
    /// A literal inside a splice is formatted relative to its own line.
    literal_in_a_splice:
        "function f() ~> TokenSequence { `{ function g() ~> TokenSequence { $(wrap(`{ function h() ~> I32 { 1 } }`)) } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        function g() ~> TokenSequence {\n            $(wrap(`{\n                function h() ~> I32 {\n                    1\n                }\n            }`))\n        }\n    }`\n}\n";
    /// A marked path is one unit (decision 0035, §2): nothing after `#`, nothing around `::`.
    marked_paths_are_units:
        "function f() ~> TokenSequence { `{ function g(x: #shapes :: Point) ~> I32 { #add_i32(1,#shapes::Point::make( )) } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        function g(x: #shapes::Point) ~> I32 {\n            #add_i32(1, #shapes::Point::make())\n        }\n    }`\n}\n";
    /// A marked path where a name is declared makes the contents fail to parse, so they are kept as written.
    marked_path_in_a_declaring_position_is_kept:
        "function f() ~> TokenSequence {   `{ function #helper() ~> I32 { 0 } }`   }"
        => "function f() ~> TokenSequence {\n    `{ function #helper() ~> I32 { 0 } }`\n}\n";
    /// A splice in another position, such as a parameter name, makes the contents fail to parse, so they are kept as written.
    splice_in_a_parameter_name_is_kept:
        "function f() ~> TokenSequence {   `{ function g($(n): I32) ~> I32 { 0 } }`   }"
        => "function f() ~> TokenSequence {\n    `{ function g($(n): I32) ~> I32 { 0 } }`\n}\n";
    /// A syntax error in a splice is a diagnostic of the file and keeps its declaration verbatim.
    syntax_error_in_a_splice_keeps_the_declaration:
        "function f() ~> TokenSequence {  `{ x: $(); }`  }\nfunction main()~>I32{0}"
        => "function f() ~> TokenSequence {  `{ x: $(); }`  }\nfunction main() ~> I32 {\n    0\n}\n";
    /// In a class, a syntax error in a splice keeps only its member verbatim.
    syntax_error_in_a_splice_keeps_the_member:
        "class P {\n    comptime {  inject(`{ x: $(,); }`);  }\n    comptime {  inject(`{ y: I32; }`);  }\n}"
        => "class P {\n    comptime {  inject(`{ x: $(,); }`);  }\n    comptime {\n        inject(`{\n            y: I32;\n        }`);\n    }\n}\n";
    /// Contents that parse both ways (only functions, only comments) are formatted as declarations.
    contents_that_are_both_are_declarations:
        "function f() ~> TokenSequence { g(`{ function a() ~> I32 { 1 } function b() ~> I32 { 2 } }`, `{ // c\n}`) }"
        => "function f() ~> TokenSequence {\n    g(`{\n        function a() ~> I32 {\n            1\n        }\n\n        function b() ~> I32 {\n            2\n        }\n    }`, `{\n        // c\n    }`)\n}\n";
    /// Class members in a literal follow the class-body rules, comments included.
    class_members_with_comments:
        "function f() ~> TokenSequence { `{ // fields\n a: I32;\n\n\n b: I32; comptime { } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        // fields\n        a: I32;\n\n        b: I32;\n\n        comptime { }\n    }`\n}\n";
    /// Imports in a literal are formatted and sorted like those of a file (decision 0025, §18;
    /// #393 replaces the rule of #386 that kept such contents as written).
    imports_in_a_literal_are_formatted:
        "comptime {\n    inject(`{\n        import shapes :: Point ;import census::count;\n    }`);\n}\n"
        => "comptime {\n    inject(`{\n        import census::count;\n        import shapes::Point;\n    }`);\n}\n";
    /// An exported declaration in a literal is formatted.
    exported_declaration_in_a_literal:
        "function f() ~> TokenSequence { `{ export   function g() ~> I32 { 1 } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        export function g() ~> I32 {\n            1\n        }\n    }`\n}\n";
    /// A class declaration in a literal is formatted as a declaration.
    class_declaration_in_a_literal:
        "function f() ~> TokenSequence { `{ class P { x: I32; function f() ~> I32 { 1 } } }` }"
        => "function f() ~> TokenSequence {\n    `{\n        class P {\n            x: I32;\n\n            function f() ~> I32 {\n                1\n            }\n        }\n    }`\n}\n";
}

#[test]
fn every_case_satisfies_the_guarantees() {
    for (name, input, expected) in CASES {
        assert_eq!(&assert_guarantees(input), expected, "case {name}");
        assert_eq!(
            &assert_guarantees(expected),
            expected,
            "case {name} (expected output)"
        );
    }
}

#[test]
fn every_prefix_of_every_case_satisfies_the_guarantees() {
    for (_, input, _) in CASES {
        for (end, _) in input.char_indices().skip(1) {
            assert_guarantees(input.get(..end).unwrap());
        }
    }
}

/// The messages of the diagnostics of formatting `input`.
fn messages(input: &str) -> Vec<String> {
    format(input)
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message().to_owned())
        .collect()
}

/// The texts of the verbatim regions of formatting `input`.
fn regions(input: &str) -> Vec<&str> {
    format(input)
        .verbatim_regions()
        .iter()
        .map(|region| {
            input
                .get(usize::from(region.start())..usize::from(region.end()))
                .unwrap()
        })
        .collect()
}

#[test]
fn only_erroneous_members_are_verbatim_regions() {
    // The example of decision 0020: `x` and `seen` (with its leading comment) are kept, `y` is
    // formatted.
    let input = "class Point {\n    x: I32 = 0;\n\n    // Leading.\n    public function seen() ~> I32 {\n        1\n    }\n\n    y:I32;\n}\n";
    assert_eq!(
        messages(input),
        [
            "expected `;`, found `=`",
            "access modifiers are not supported yet"
        ]
    );
    assert_eq!(
        regions(input),
        [
            "\n    x: I32 = 0;\n\n    // Leading.\n    public function seen() ~> I32 {\n        1\n    }\n\n    "
        ]
    );
    assert_eq!(format(input).text(), input.replace("y:I32", "y: I32"));
}

#[test]
fn missing_parts_of_members_keep_only_that_member() {
    // The empty label directly after the member (owner, #339) makes only the member erroneous,
    // not the class's `}` or the next field; the messages keep the token that was found.
    let input = "class Q {  x:I32;  y:I32 }\n";
    assert_eq!(messages(input), ["expected `;`, found `}`"]);
    assert_eq!(regions(input), ["  y:I32 "]);
    let input = "class Q {\n    x : I32\n    y : I32;\n}\n";
    assert_eq!(messages(input), ["expected `;`, found `y`"]);
    assert_eq!(regions(input), ["\n    x : I32\n    "]);
}

#[test]
fn erroneous_classes_are_kept_whole() {
    for input in [
        // An unclosed class (`E0022` on its `{`).
        "class A { x:I32;\n",
        // A diagnostic on the header.
        "class P Q { x:I32; }\n",
        // A diagnostic on the closing delimiter.
        "class P { x:I32; }`\n",
    ] {
        assert_eq!(messages(input).len(), 1, "{input}");
        assert_eq!(regions(input), [input], "{input}");
        assert_eq!(format(input).text(), input);
    }
}

#[test]
fn syntax_errors_in_splices_are_diagnostics_of_the_file() {
    let input = "function f() ~> TokenSequence {  `{ x: $(); }`  }\n";
    assert_eq!(messages(input), ["expected an expression, found `)`"]);
    assert_eq!(regions(input), [input]);
}

#[test]
fn valid_classes_have_no_diagnostics_and_no_verbatim_regions() {
    let formatted = format(
        "class P { x: I32; inner: class { y: I32; }; function f() ~> I32 { P::g() } comptime { inject(`{ $(n): $(T); }`); } }",
    );
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
}

/// Asserts that `input` is formatted to `expected`, that the guarantees hold, and that line
/// `line` (counted from 0) of `expected` is `width` columns wide.
fn assert_formats_with_line(input: &str, expected: &str, line: usize, width: usize) {
    assert_formats(input, expected);
    assert_eq!(assert_guarantees(input), expected);
    assert_eq!(expected.lines().nth(line).unwrap().chars().count(), width);
}

#[test]
fn header_in_a_class_is_measured_at_its_level() {
    // `    function <name>(a: I32, b: I32) ~> I32 {` is 38 columns plus the name.
    let class =
        |name: &str| format!("class P {{ function {name}(a: I32, b: I32) ~> I32 {{ a }} }}");
    let fits = "f".repeat(62);
    assert_formats_with_line(
        &class(&fits),
        &format!(
            "class P {{\n    function {fits}(a: I32, b: I32) ~> I32 {{\n        a\n    }}\n}}\n"
        ),
        1,
        100,
    );
    let too_long = "f".repeat(63);
    assert_formats_with_line(
        &class(&too_long),
        &format!(
            "class P {{\n    function {too_long}(\n        a: I32,\n        b: I32,\n    ) ~> I32 {{\n        a\n    }}\n}}\n"
        ),
        1,
        77,
    );
}

#[test]
fn field_is_measured_up_to_its_semicolon() {
    // `    value: Box(<name>);` is 17 columns plus the name.
    let class = |name: &str| format!("class P {{ value: Box({name}); }}");
    let fits = "a".repeat(83);
    assert_formats_with_line(
        &class(&fits),
        &format!("class P {{\n    value: Box({fits});\n}}\n"),
        1,
        100,
    );
    let too_long = "a".repeat(84);
    assert_formats_with_line(
        &class(&too_long),
        &format!("class P {{\n    value: Box(\n        {too_long},\n    );\n}}\n"),
        2,
        93,
    );
}

#[test]
fn call_on_the_left_of_a_path_is_measured_up_to_the_token_after_the_last_call() {
    // `    value: Outer(<name>)::Make();` is 27 columns plus the name (owner, #339).
    let class = |name: &str| format!("class P {{ value: Outer({name})::Make(); }}");
    let fits = "a".repeat(73);
    assert_formats_with_line(
        &class(&fits),
        &format!("class P {{\n    value: Outer({fits})::Make();\n}}\n"),
        1,
        100,
    );
    let too_long = "a".repeat(74);
    assert_formats_with_line(
        &class(&too_long),
        &format!("class P {{\n    value: Outer(\n        {too_long},\n    )::Make();\n}}\n"),
        2,
        83,
    );
    // The same in a body: everything up to the `;` after `::get()` counts.
    // `    Outer(<name>)::Make()::get();` is 27 columns plus the name.
    let body = |name: &str| format!("function main() ~> I32 {{ Outer({name})::Make()::get(); 0 }}");
    let fits = "a".repeat(73);
    assert_formats_with_line(
        &body(&fits),
        &format!("function main() ~> I32 {{\n    Outer({fits})::Make()::get();\n    0\n}}\n"),
        1,
        100,
    );
    let too_long = "a".repeat(74);
    assert_formats_with_line(
        &body(&too_long),
        &format!(
            "function main() ~> I32 {{\n    Outer(\n        {too_long},\n    )::Make()::get();\n    0\n}}\n"
        ),
        2,
        83,
    );
}

#[test]
fn call_on_the_left_of_a_path_is_measured_up_to_a_non_empty_argument_list_after_it() {
    // `    value: Outer(<name>)::Make(` is 25 columns plus the name: the non-empty argument list
    // of `Make` may be split after its `(`, as the `(` after a call.
    let class = |name: &str| format!("class P {{ value: Outer({name})::Make(I32); }}");
    let fits = "a".repeat(75);
    assert_formats_with_line(
        &class(&fits),
        &format!("class P {{\n    value: Outer({fits})::Make(\n        I32,\n    );\n}}\n"),
        1,
        100,
    );
    let too_long = "a".repeat(76);
    assert_formats_with_line(
        &class(&too_long),
        &format!("class P {{\n    value: Outer(\n        {too_long},\n    )::Make(I32);\n}}\n"),
        2,
        85,
    );
}

#[test]
fn anonymous_class_as_a_return_type_is_measured_up_to_class() {
    // `function <name>(a: I32) ~> class {` is 28 columns plus the name; the header is split
    // only in its parameter list.
    let function = |name: &str| format!("function {name}(a: I32) ~> class {{ x: I32; }} {{ 0 }}");
    let fits = "f".repeat(72);
    assert_formats_with_line(
        &function(&fits),
        &format!("function {fits}(a: I32) ~> class {{\n    x: I32;\n}} {{\n    0\n}}\n"),
        0,
        100,
    );
    let too_long = "f".repeat(73);
    assert_formats_with_line(
        &function(&too_long),
        &format!(
            "function {too_long}(\n    a: I32,\n) ~> class {{\n    x: I32;\n}} {{\n    0\n}}\n"
        ),
        0,
        83,
    );
}

/// A function whose body is a call of `combine_all_values` with a name of `length` columns and
/// `class` as its arguments, followed by `;`.
fn call_with_anonymous_class(length: usize, class: &str) -> String {
    let name = "a".repeat(length);
    format!("function main() ~> I32 {{\n    combine_all_values({name}, {class});\n}}\n")
}

#[test]
fn anonymous_class_in_a_call_is_measured_up_to_its_first_line_break() {
    // `    combine_all_values(<name>, class {` is 32 columns plus the name; the call is not
    // forced into the split layout by the multi-line class.
    let fits = call_with_anonymous_class(68, "class { x: I32; }");
    let expected = fits.replace("class { x: I32; });", "class {\n        x: I32;\n    });");
    assert_formats_with_line(&fits, &expected, 1, 100);

    let name = "a".repeat(69);
    let too_long = call_with_anonymous_class(69, "class { x: I32; }");
    let expected = format!(
        "function main() ~> I32 {{\n    combine_all_values(\n        {name},\n        class {{\n            x: I32;\n        }},\n    );\n}}\n"
    );
    assert_formats(&too_long, &expected);
    assert_eq!(assert_guarantees(&too_long), expected);
}

#[test]
fn empty_anonymous_class_in_a_call_is_nine_columns() {
    // `    combine_all_values(<name>, class { });` is 36 columns plus the name.
    let fits = call_with_anonymous_class(64, "class {}");
    let expected = fits.replace("class {}", "class { }");
    assert_formats_with_line(&fits, &expected, 1, 100);

    let name = "a".repeat(65);
    let too_long = call_with_anonymous_class(65, "class {}");
    let expected = format!(
        "function main() ~> I32 {{\n    combine_all_values(\n        {name},\n        class {{ }},\n    );\n}}\n"
    );
    assert_formats(&too_long, &expected);
    assert_eq!(assert_guarantees(&too_long), expected);
}

#[test]
fn field_with_an_anonymous_class_is_measured_up_to_class() {
    // `    value: Box(<name>, class {` is 24 columns plus the name.
    let class = |name: &str| format!("class P {{ value: Box({name}, class {{ x: I32; }}); }}");
    let fits = "a".repeat(76);
    assert_formats_with_line(
        &class(&fits),
        &format!("class P {{\n    value: Box({fits}, class {{\n        x: I32;\n    }});\n}}\n"),
        1,
        100,
    );
    let too_long = "a".repeat(77);
    assert_formats_with_line(
        &class(&too_long),
        &format!(
            "class P {{\n    value: Box(\n        {too_long},\n        class {{\n            x: I32;\n        }},\n    );\n}}\n"
        ),
        2,
        86,
    );
}

/// `depth` nested literals, each in a splice in the contents of the one around it, with the
/// innermost one holding `function f() ~> I32 { 1 }`, all on one line, as the tail expression of
/// a function.
fn literal_nest_in_splices(depth: usize) -> String {
    let mut literal = "`{ function f() ~> I32 { 1 } }`".to_owned();
    for _ in 1..depth {
        literal = format!("`{{ function g() ~> TokenSequence {{ $(w({literal})) }} }}`");
    }
    format!("function main() ~> TokenSequence {{ {literal} }}")
}

#[test]
fn literals_in_splices_count_toward_the_nesting_limit() {
    // With 16 nested literals, every literal is formatted.
    let output = assert_guarantees(&literal_nest_in_splices(16));
    assert!(output.lines().all(|line| !line.contains("`{ ")), "{output}");
    // The 17th literal is kept as written.
    let output = assert_guarantees(&literal_nest_in_splices(17));
    let kept: Vec<_> = output.lines().filter(|line| line.contains("`{ ")).collect();
    assert_eq!(kept.len(), 1, "{output}");
    assert_eq!(kept[0].trim_start(), "`{ function f() ~> I32 { 1 } }`,");
}

/// The reference program of Milestone 3b, `examples/reflect.bs`.
const REFLECT_PROGRAM: &str = include_str!("../../../examples/reflect.bs");

/// The reference program of Milestone 3b in its compressed form, with the literal on one line,
/// as decision 0019 spells it: kept inline on purpose, as the input that the formatter turns
/// into the example file.
const REFLECT_COMPRESSED: &str = "class Point {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
";

#[test]
fn reference_program_is_unchanged() {
    assert!(format(REFLECT_PROGRAM).diagnostics().is_empty());
    assert_eq!(assert_guarantees(REFLECT_PROGRAM), REFLECT_PROGRAM);
    assert_eq!(assert_guarantees(REFLECT_COMPRESSED), REFLECT_PROGRAM);
}

#[test]
fn every_prefix_of_the_reference_program_and_its_compressed_form_satisfies_the_guarantees() {
    for program in [REFLECT_PROGRAM, REFLECT_COMPRESSED] {
        for end in 0..=program.len() {
            assert_guarantees(program.get(..end).unwrap());
        }
    }
}

/// The examples of decision 0020 (section Examples) that have no literal, as the decision
/// spells them.
const DECISION_0020_EXAMPLES: &[&str] = &[
    "class P {
    function Make() ~> Type {
        I32
    }
}

class Q {
    value: P::Make();
}
",
    "class Outer {
    inner: class {
        x: I32;
    };

    other: class { };
}
",
    "class Counter {
    function helper() ~> I32 {
        1
    }

    function twice() ~> I32 {
        Self::helper()
    }
}
",
    "class Point {
    function origin() ~> Self {
        0
    }
}
",
    "class Point {
    x: I32;
}

function main() ~> I32 {
    Point::x()
}
",
    "class Point {
    x: I32 = 0;

    public function seen() ~> I32 {
        1
    }

    y: I32;
}
",
];

/// The examples of decision 0021 (section Examples), as the decision spells them, with their
/// literals on one line. The reference program of both decisions is [`REFLECT_COMPRESSED`].
const DECISION_0021_EXAMPLES: &[&str] = &[
    "class Point {
    comptime {
        Self::later();
    }

    function later() ~> I32 {
        1
    }
}
",
    "class Point {
    comptime {
        Self::seen();
    }

    comptime {
        inject(`{ function seen() ~> I32 { 1 } }`);
    }
}
",
    "class P {
    x: I32;

    comptime {
        inject(`{ y: I32; }`);
        FieldType(Self, 5);
    }

    comptime {
        inject(`{ function count() ~> I32 { $(field_count(Self)) } }`);
    }
}
",
    "class P {
    a: Nope;

    comptime {
        inject(`{ function size() ~> I32 { $(field_count(Self)) } }`);
        FieldType(Self, 0);
    }
}
",
    "class P {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_name(Self, 0)) } }`);
    }
}
",
    "function emit() ~> Unit {
    inject(`{ function f() ~> Unit { $(unit) } }`);
}
",
];

#[test]
fn decision_examples_are_formatted_idempotently() {
    // The examples without a literal are formatted already; the last one keeps its erroneous
    // members.
    for example in DECISION_0020_EXAMPLES
        .iter()
        .chain(&DECISION_0021_EXAMPLES[..1])
    {
        assert_eq!(assert_guarantees(example), *example);
    }
    // In the others, only the literals change: their contents are formatted, each line one
    // level deeper than the line that opens the literal.
    for example in &DECISION_0021_EXAMPLES[1..] {
        assert!(format(example).diagnostics().is_empty());
        let formatted = assert_guarantees(example);
        assert_ne!(formatted, *example);
        assert!(
            formatted.lines().all(|line| !line.contains("`{ ")),
            "{formatted}"
        );
        assert_eq!(assert_guarantees(&formatted), formatted);
    }
    assert_formats(
        DECISION_0021_EXAMPLES[2],
        "class P {
    x: I32;

    comptime {
        inject(`{
            y: I32;
        }`);
        FieldType(Self, 5);
    }

    comptime {
        inject(`{
            function count() ~> I32 {
                $(field_count(Self))
            }
        }`);
    }
}
",
    );
}

#[test]
fn every_prefix_of_the_examples_satisfies_the_guarantees() {
    for example in DECISION_0020_EXAMPLES.iter().chain(DECISION_0021_EXAMPLES) {
        for end in 0..=example.len() {
            assert_guarantees(example.get(..end).unwrap());
        }
    }
}

/// Pieces of erroneous or unusual input inserted into generated inputs.
const PIECES: &[&str] = &[
    "class", "function", ":", "::", ",", "(", ")", "{", "}", ";", "=", "public", "$(", "`{", "}`",
    "\n", "// c\n", "/* c */",
];

/// Whitespace and comments without errors.
const TRIVIA: &[&str] = &[
    " ",
    "\n",
    "\n\n",
    "\t",
    "\r\n",
    "// c\n",
    "  // c \n\n",
    "/* c */",
    "/* a\n   b */",
    "\n/* own line */\n",
];

/// The non-trivia tokens of valid declarations with classes, paths, anonymous classes and
/// splices, between which the generator inserts trivia.
const TEMPLATES: &[&[&str]] = &[
    &[
        "class",
        " ",
        "Point",
        "{",
        "x",
        ":",
        "I32",
        ";",
        "comptime",
        "{",
        "inject",
        "(",
        "`{",
        "function",
        " ",
        "seen",
        "(",
        ")",
        "~>",
        "I32",
        "{",
        "$(",
        "field_count",
        "(",
        "Self",
        ")",
        ")",
        "}",
        "}`",
        ")",
        ";",
        "}",
        "y",
        ":",
        "I32",
        ";",
        "}",
    ],
    &[
        "function", " ", "main", "(", ")", "~>", "I32", "{", "Point", "::", "seen", "(", ")", "}",
    ],
    &[
        "class", " ", "Outer", "{", "inner", ":", "class", "{", "x", ":", "I32", ";", "y", ":",
        "Box", "(", "I32", ",", "class", "{", "}", ")", ";", "}", ";", "function", " ", "f", "(",
        "a", ":", "class", "{", "b", ":", "I32", ";", "}", ")", "~>", "I32", "{", "g", "(",
        "class", "{", "c", ":", "I32", ";", "}", ",", "1", ")", "}", "value", ":", "Outer", "(",
        "I32", ")", "::", "Make", "(", ")", ";", "}",
    ],
    &[
        "function",
        " ",
        "mirror",
        "(",
        "T",
        ":",
        "Type",
        ")",
        "~>",
        "TokenSequence",
        "{",
        "`{",
        "$(",
        "field_name",
        "(",
        "T",
        ",",
        "0",
        ")",
        ")",
        ":",
        "$(",
        "T",
        ")",
        ";",
        "function",
        " ",
        "$(",
        "n",
        ")",
        "(",
        ")",
        "~>",
        "I32",
        "{",
        "$(",
        "w",
        "(",
        "`{",
        "a",
        ":",
        "I32",
        ";",
        "}`",
        ")",
        ")",
        "}",
        "}`",
        "}",
    ],
    &["class", " ", "Empty", "{", "}"],
];

#[test]
fn generated_inputs_satisfy_the_guarantees() {
    let mut random = Random(339);
    let mut valid_with_comments = 0;
    let mut valid_literals_with_comments = 0;
    for _ in 0..2000 {
        let input = declarations(&mut random, TEMPLATES, PIECES, TRIVIA);
        let output = assert_guarantees(&input);
        if format(&input).diagnostics().is_empty() && output.contains("/*") && output != input {
            valid_with_comments += 1;
            if output.contains("`{\n") {
                valid_literals_with_comments += 1;
            }
        }
    }
    // Many generated inputs are valid, have comments and are reformatted, also with literals.
    assert!(valid_with_comments > 300, "{valid_with_comments}");
    assert!(
        valid_literals_with_comments > 100,
        "{valid_literals_with_comments}"
    );
}
