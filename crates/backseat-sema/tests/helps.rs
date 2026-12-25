//! Regression tests of the audit of helps and notes against the wording rule of development §6
//! (#373, #366, #369): a help is given only where its fix applies, otherwise it is adapted or left
//! out, and notes name the case at hand. Each test shows the corrected output as a reviewed
//! `insta` snapshot in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use common::Analyzed;

impl Analyzed {
    /// Parses and lowers the file `text`, which has no syntax errors.
    fn new(text: &str) -> Self {
        Self::parse("helps.bs", text)
    }

    /// The helps of every diagnostic of the file, in order.
    fn helps(&self) -> Vec<Vec<String>> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.help().to_vec())
            .collect()
    }
}

#[test]
fn e0038_offers_the_transfer_only_for_a_binding_of_type_i32() {
    // #366: only an `I32` can be transferred (`E0039`), so a binding of a `Type`, a
    // `TokenSequence`, the unit value or a function gets no help.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let T = I32;
    comptime let tokens = `{ a }`;
    comptime let nothing = unit;
    comptime let f = answer;
    comptime let n = 1;
    T;
    tokens;
    nothing;
    f;
    n
}
",
    );
    assert_eq!(analyzed.codes(), ["E0038"; 5]);
    let none: Vec<String> = Vec::new();
    assert_eq!(
        analyzed.helps(),
        [
            none.clone(),
            none.clone(),
            none.clone(),
            none,
            vec!["transfer its value to runtime with `comptime n`".to_owned()],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0054_on_the_left_side_of_a_path_has_no_help() {
    // #369: the left side of a path must be a type; passing the value along does not make the
    // path valid. In a `comptime` operand, the help still applies.
    let analyzed = Analyzed::new(
        "function f(x: I32) ~> I32 {
    x::g()
}

function g(y: I32) ~> I32 {
    comptime y
}

function main() ~> I32 {
    f(1);
    g(2)
}
",
    );
    assert_eq!(analyzed.codes(), ["E0054", "E0054"]);
    assert_eq!(
        analyzed.helps(),
        [
            vec![],
            vec![
                "pass the value as an argument of the function that is called at compile time"
                    .to_owned()
            ],
        ]
    );
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(
            diagnostic.notes(),
            ["a parameter has a value only while its function runs"]
        );
    }
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0048_shows_a_call_that_applies_for_each_intrinsic_and_created_function() {
    // `comptime FieldType(P, 0)` and `comptime field_name(P, 0)` would transfer a `Type` and a
    // `TokenSequence` (`E0039`), so these intrinsics get the helps of a function that returns
    // their type; a static function of a created type has no name that source code can write,
    // so the help shows the call as written.
    let analyzed = Analyzed::new(
        "class P {
    x: I32;
}

function Box() ~> Type {
    class {
        function count() ~> I32 {
            field_count(P)
        }

        function tokens() ~> TokenSequence {
            `{ a }`
        }
    }
}

function main() ~> I32 {
    FieldType(P, 0);
    field_name(P, 0);
    Box()::tokens();
    Box()::count()
}
",
    );
    assert_eq!(analyzed.codes(), ["E0048"; 4]);
    assert_eq!(
        analyzed.helps(),
        [
            vec![
                "call it from a compile-time block or a `comptime` expression, e.g. \
                 `comptime field_count(P)`"
                    .to_owned()
            ],
            vec![
                "call it in a type position, e.g. `x: FieldType(P, 0)`, or inside `comptime`"
                    .to_owned()
            ],
            vec![
                "call it from a compile-time block or a `comptime let` initializer, e.g. \
                 `comptime let tokens = field_name(P, 0);`"
                    .to_owned()
            ],
            vec![
                "call it from a compile-time block or a `comptime let` initializer, e.g. \
                 `comptime let tokens = Box()::tokens();`"
                    .to_owned()
            ],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0005_names_the_member_for_the_case_at_hand() {
    // The help to use `This::` keeps the call's arguments as `…` and is left out where the name
    // is not called (a path that is not called is `E0023`); the note on a field names the code
    // that has no object, a compile-time block here, and is given once although the block's
    // diagnostic is rendered again after the last block.
    let analyzed = Analyzed::new(
        "class Counter {
    x: I32;

    function helper(a: I32) ~> I32 {
        a
    }

    function called() ~> I32 {
        helper(1)
    }

    function named() ~> I32 {
        helper;
        0
    }

    comptime {
        x;
    }
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0005"; 3]);
    assert_eq!(
        analyzed.helps(),
        [vec!["use `This::helper(…)`".to_owned()], vec![], vec![]]
    );
    let notes: Vec<&[String]> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(backseat_diagnostics::Diagnostic::notes)
        .collect();
    assert_eq!(
        notes,
        [
            &[][..],
            &[][..],
            &[
                "`x` is a field of `Counter`; a compile-time block has no object whose fields it \
               could read"
                    .to_owned()
            ][..],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_help_moves_a_later_block_before_what_needed_its_name() {
    // A field's type needs `Make`, which a later block among the declarations injects: the
    // block moves before the class. A field's type needs `Made`, which a later block of its own
    // class injects: the block moves before the field.
    let analyzed = Analyzed::new(
        "class P {
    x: Make();
}

class Q {
    y: This::Made();

    comptime {
        inject(`{ function Made() ~> Type { I32 } }`);
    }
}

comptime {
    inject(`{ function Make() ~> Type { I32 } }`);
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0005", "E0059"]);
    assert_eq!(
        analyzed.helps(),
        [
            vec!["move that block before `P`".to_owned()],
            vec!["move that block before the field `y`".to_owned()],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_help_moves_the_class_of_a_later_block_that_cannot_leave_it() {
    // A block of `R` needs `helper`, which a later block among the declarations injects: that
    // block moves before `R`, as it cannot move among the members of `R`. A block among the
    // declarations needs `Q::made`, which a later block of `Q` injects: the block cannot leave
    // `Q`, so `Q` moves.
    let analyzed = Analyzed::new(
        "function use_helper() ~> TokenSequence {
    comptime let n = helper();
    `{ }`
}

function use_made() ~> TokenSequence {
    comptime let n = Q::made();
    `{ }`
}

class R {
    comptime {
        use_helper();
    }
}

comptime {
    use_made();
}

class Q {
    comptime {
        inject(`{ function made() ~> I32 { 1 } }`);
    }
}

comptime {
    inject(`{ function helper() ~> I32 { 1 } }`);
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0005", "E0059"]);
    assert_eq!(
        analyzed.helps(),
        [
            vec!["move that block before `R`".to_owned()],
            vec!["move `Q` before this one".to_owned()],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0058_at_creation_has_the_help_of_its_position() {
    // A class type as a parameter type and as the return type of a static function of a
    // created type: the class itself is passed as a `Type`, or returned as one.
    let analyzed = Analyzed::new(
        "function Make() ~> Type {
    class {
        function f() ~> This {
            0
        }
    }
}

function Take() ~> Type {
    class {
        function g(p: This) ~> I32 {
            0
        }
    }
}

function main() ~> I32 {
    comptime field_count(Make());
    comptime field_count(Take())
}
",
    );
    assert_eq!(analyzed.codes(), ["E0058", "E0058"]);
    assert_eq!(
        analyzed.helps(),
        [
            vec!["return the class itself, with the return type `Type`".to_owned()],
            vec!["pass the class itself as a compile-time parameter `T: Type`".to_owned()],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn e0005_in_a_type_position_and_a_block_is_hinted_once() {
    // A type position has no object either; the help for the block's call of a static function
    // is given once, although the block's diagnostic is rendered again after the last block.
    let analyzed = Analyzed::new(
        "function Make(n: I32) ~> Type {
    I32
}

class C {
    x: I32;

    function helper() ~> I32 {
        1
    }

    function f() ~> Make(x) {
        0
    }

    comptime {
        helper();
    }
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0005", "E0005"]);
    assert_eq!(
        analyzed.helps(),
        [vec![], vec!["use `This::helper()`".to_owned()]]
    );
    assert_eq!(
        analyzed.db.diagnostics().unwrap()[0].notes(),
        ["`x` is a field of `C`; a type position has no object whose fields it could read"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}
