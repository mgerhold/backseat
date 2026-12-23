//! Before/after tests for each rule of decision 0008 (`docs/decisions/0008-formatting-rules.md`),
//! grouped by its sections. The examples of the decision are used verbatim where possible.
//!
//! Every case is also checked against the guarantees of §9 (idempotence, preserved tokens and
//! comments, verbatim regions), for its input, its expected output and every prefix of its
//! input.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/cases.rs"]
mod cases;

use cases::{assert_formats, cases};
use guarantees::{assert_guarantees, format};

cases! {
    // §1 Indentation.

    /// Four spaces per level; tabs and spaces at the start of lines are discarded.
    indentation_is_four_spaces:
        "function main() ~> I32 {\n\t\t42\n}\n"
        => "function main() ~> I32 {\n    42\n}\n";

    // §2 Line endings, final newline and trailing whitespace.

    /// The CRLF example of the decision.
    crlf_becomes_lf:
        "function answer() ~> I32 {\r\n    42\r\n}\r\n"
        => "function answer() ~> I32 {\n    42\n}\n";
    /// CRLF inside a block comment becomes LF (decision example).
    crlf_in_block_comment_becomes_lf:
        "/* a\r\n   b */\r\nfunction main() ~> I32 { 42 }\r\n"
        => "/* a\n   b */\nfunction main() ~> I32 {\n    42\n}\n";
    /// A missing final newline is added.
    final_newline_is_added:
        "function main() ~> I32 { 42 }"
        => "function main() ~> I32 {\n    42\n}\n";
    /// Several final newlines become one.
    extra_final_newlines_are_removed:
        "function main() ~> I32 { 42 }\n\n\n"
        => "function main() ~> I32 {\n    42\n}\n";
    /// An empty file becomes a single `\n`.
    empty_file_becomes_newline:
        "" => "\n";
    /// A whitespace-only file becomes a single `\n`.
    whitespace_only_file_becomes_newline:
        " \t\r\n\n  " => "\n";
    /// Trailing whitespace is removed from all lines, including inside comments.
    trailing_whitespace_is_removed:
        "function main() ~> I32 {  \n    /* first   \n       second */ \n    42 // done \t\n}  \n"
        => "function main() ~> I32 {\n    /* first\n       second */\n    42 // done\n}\n";

    // §3 Blank lines.

    /// Exactly one blank line between functions: one is inserted.
    blank_line_is_inserted_between_functions:
        "function a() ~> I32 { 1 }\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n}\n\nfunction b() ~> I32 {\n    2\n}\n";
    /// Exactly one blank line between functions: several become one.
    blank_lines_between_functions_become_one:
        "function a() ~> I32 { 1 }\n\n\n\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n}\n\nfunction b() ~> I32 {\n    2\n}\n";
    /// Blank lines at the start and end of the file are removed.
    blank_lines_at_file_start_and_end_are_removed:
        "\n\n\nfunction main() ~> I32 { 42 }\n\n\n"
        => "function main() ~> I32 {\n    42\n}\n";
    /// Inside a body, blank lines next to comments become one; none after `{` or before `}`.
    blank_lines_in_body_next_to_comments:
        "function main() ~> I32 {\n\n    // first\n\n\n    // second\n\n    42\n\n    // last\n\n}\n"
        => "function main() ~> I32 {\n    // first\n\n    // second\n\n    42\n\n    // last\n}\n";
    /// Blank lines that are not next to a comment are removed.
    blank_lines_without_comments_in_body_are_removed:
        "function main() ~> I32 {\n\n    42\n\n}\n"
        => "function main() ~> I32 {\n    42\n}\n";
    /// Comments between functions without a blank line: it goes after the first function.
    blank_line_goes_after_first_function:
        "function a() ~> I32 { 1 }\n// About b.\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n}\n\n// About b.\nfunction b() ~> I32 {\n    2\n}\n";
    /// ... after its trailing comment, if any.
    blank_line_goes_after_trailing_comment:
        "function a() ~> I32 { 1 } // end of a\n// About b.\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n} // end of a\n\n// About b.\nfunction b() ~> I32 {\n    2\n}\n";
    /// Blank lines between comments between functions become one each.
    blank_lines_between_comments_between_functions:
        "function a() ~> I32 { 1 }\n\n\n// Section.\n\n\n// About b.\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n}\n\n// Section.\n\n// About b.\nfunction b() ~> I32 {\n    2\n}\n";
    /// Comments at the start and end of the file keep single blank lines between them.
    comments_at_file_start_and_end:
        "\n\n// Header.\n\n\n// More.\nfunction main() ~> I32 { 42 }\n\n// Footer.\n\n\n"
        => "// Header.\n\n// More.\nfunction main() ~> I32 {\n    42\n}\n\n// Footer.\n";
    /// A file with only comments.
    file_with_only_comments:
        "  // just a comment  \n\n\n/* and another */  "
        => "// just a comment\n\n/* and another */\n";
    /// Split argument lists: blank lines next to comments become one; none after `(` or before
    /// `)`.
    blank_lines_in_split_argument_list:
        "function main() ~> I32 {\n    combine(\n\n        // first\n\n        answer(),\n\n\n        // second\n        answer(),\n\n    )\n}\n"
        => "function main() ~> I32 {\n    combine(\n        // first\n\n        answer(),\n\n        // second\n        answer(),\n    )\n}\n";

    // §4 Function declarations and bodies.

    /// Header spacing: `function name() ~> Type {`.
    header_spacing_is_normalized:
        "function\tmain\n(\n)\n~>\nI32\n{\n42\n}"
        => "function main() ~> I32 {\n    42\n}\n";
    /// A truly empty body is `{ }` (decision example).
    empty_body:
        "function main() ~> I32 {}"
        => "function main() ~> I32 { }\n";
    /// An empty body with blank lines is `{ }` as well (decision example).
    empty_body_with_blank_lines:
        "function main() ~> I32 {\n\n}\n"
        => "function main() ~> I32 { }\n";
    /// A comment-only body is multi-line (decision example).
    comment_only_body:
        "function main() ~> I32 { /* nothing yet */ }"
        => "function main() ~> I32 {\n    /* nothing yet */\n}\n";
    /// A comment on the `{` line moves into the body (decision example).
    comment_on_brace_line_moves_into_body:
        "function main() ~> I32 { // TODO\n}\n"
        => "function main() ~> I32 {\n    // TODO\n}\n";
    /// In a comment-only body, each comment is on its own line (amendment of 2026-12-03).
    comment_only_body_puts_each_comment_on_its_own_line:
        "function main() ~> I32 { /* a */ /* b */ }"
        => "function main() ~> I32 {\n    /* a */\n    /* b */\n}\n";
    /// ... also after a comment on the `{` line and with blank lines between the comments.
    comment_only_body_with_line_comment_and_blank_line:
        "function main() ~> I32 { // a\n    /* b */ /* c */\n\n\n    /* d */\n}\n"
        => "function main() ~> I32 {\n    // a\n    /* b */\n    /* c */\n\n    /* d */\n}\n";
    /// Call spacing: `f(a, b)`, `f()`.
    call_spacing:
        "function main() ~> I32 { combine ( answer ( ) , 42 , f() ) }"
        => "function main() ~> I32 {\n    combine(answer(), 42, f())\n}\n";

    // §5 Comments.

    /// The commented example of the decision.
    commented_example:
        "// The answer, computed the long way.\nfunction   answer( )~>I32{42}\nfunction main ( ) ~> I32\n{\n        // Delegate to `answer`.\n    answer( )   // trailing comment\n\n\n}\n"
        => "// The answer, computed the long way.\nfunction answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    // Delegate to `answer`.\n    answer() // trailing comment\n}\n";
    /// Comments in unusual positions get single spaces (decision example).
    comments_in_unusual_positions:
        "function/* kw */main/* name */(/* params */)~>/* type */I32/* body */{\n    answer/* callee */(/* args */)\n}\n"
        => "function /* kw */ main /* name */ ( /* params */ ) ~> /* type */ I32 /* body */ {\n    answer /* callee */ ( /* args */ )\n}\n";
    /// A line comment inside the header forces a continuation line (decision example).
    line_comment_in_header_forces_continuation_line:
        "function main() // explains the return type\n~> I32 { 42 }\n"
        => "function main() // explains the return type\n    ~> I32 {\n    42\n}\n";
    /// An own-line comment inside the header is on a continuation line as well.
    own_line_comment_in_header:
        "function main()\n// explains the return type\n~> I32 { 42 }\n"
        => "function main()\n    // explains the return type\n    ~> I32 {\n    42\n}\n";
    /// A multi-line block comment moves as a whole: left (decision example).
    multi_line_block_comment_moves_left:
        "function main() ~> I32 {\n        /* first\n           second */\n    42\n}\n"
        => "function main() ~> I32 {\n    /* first\n       second */\n    42\n}\n";
    /// ... right; lines that are empty stay empty.
    multi_line_block_comment_moves_right:
        "function main() ~> I32 {\n/* first\n   second\n  \n     third */\n42\n}\n"
        => "function main() ~> I32 {\n    /* first\n       second\n\n         third */\n    42\n}\n";
    /// ... never below column 1; a tab counts as one column.
    multi_line_block_comment_never_moves_below_column_1:
        "function main() ~> I32 {\n            /* first\n  second\n\t\t third\n          fourth */\n    42\n}\n"
        => "function main() ~> I32 {\n    /* first\nsecond\nthird\n  fourth */\n    42\n}\n";
    /// A trailing comment is one space after its code.
    trailing_comment_is_one_space_after_code:
        "function main() ~> I32 {\n    42      // the answer\n}\n"
        => "function main() ~> I32 {\n    42 // the answer\n}\n";
    /// A leading comment starts the line; its element follows after one space.
    leading_comment_keeps_its_element_on_the_line:
        "function main() ~> I32 {\n        /* note */    42\n}\n"
        => "function main() ~> I32 {\n    /* note */ 42\n}\n";
    /// Comments are classified pairwise: line breaks between comments are kept.
    comment_sequences_keep_their_line_breaks:
        "function main() ~> I32 {\n    /* a */   /* b */\n  /* c */\n    42\n}\n"
        => "function main() ~> I32 {\n    /* a */ /* b */\n    /* c */\n    42\n}\n";
    /// A multi-line block comment forces a line break after it (amendment of 2026-12-03): in the
    /// header, the code continues on a continuation line.
    multi_line_block_comment_in_header_forces_continuation_line:
        "function /* a\n   b */ main() ~> I32 { 42 }"
        => "function /* a\n   b */\n    main() ~> I32 {\n    42\n}\n";
    /// ... where the layout breaks anyway, nothing extra is added.
    multi_line_block_comment_before_expression:
        "function main() ~> I32 {\n    /* a\n       b */ 42\n}\n"
        => "function main() ~> I32 {\n    /* a\n       b */\n    42\n}\n";
    /// ... at the top level, the function starts on the next line.
    multi_line_block_comment_before_function:
        "/* a\n   b */ function main() ~> I32 { 42 }"
        => "/* a\n   b */\nfunction main() ~> I32 {\n    42\n}\n";
    /// ... between a callee and `(`, the `(` starts a continuation line.
    multi_line_block_comment_between_callee_and_paren:
        "function main() ~> I32 {\n    answer /* a\n              b */ ()\n}\n"
        => "function main() ~> I32 {\n    answer /* a\n              b */\n        ()\n}\n";
    /// ... in an argument list, it forces the split, and the next argument starts its line.
    multi_line_block_comment_in_argument_list:
        "function main() ~> I32 {\n    f(aaa, /* a\n           b */ bbb)\n}\n"
        => "function main() ~> I32 {\n    f(\n        aaa, /* a\n             b */\n        bbb,\n    )\n}\n";
    /// An inline comment after `{` moves with the expression (decision example).
    inline_comment_after_brace_moves_with_expression:
        "function main() ~> I32 { /* c */ 42 }"
        => "function main() ~> I32 {\n    /* c */ 42\n}\n";
    /// An inline comment before `}` stays on the expression's line (decision example).
    inline_comment_before_brace_stays:
        "function main() ~> I32 { 42 /* c */ }"
        => "function main() ~> I32 {\n    42 /* c */\n}\n";
    /// An inline comment at a split moves with the next argument (decision example).
    inline_comment_at_split_moves_with_argument:
        "function main() ~> I32 { f(aaa, /* c */ bbb,) }"
        => "function main() ~> I32 {\n    f(\n        aaa,\n        /* c */ bbb,\n    )\n}\n";
    /// An inline comment before `)` of a split list stays on the last argument's line.
    inline_comment_before_split_paren_stays:
        "function main() ~> I32 { f(aaa, bbb, /* c */ ) }"
        => "function main() ~> I32 {\n    f(\n        aaa,\n        bbb, /* c */\n    )\n}\n";
    /// A comment after the `(` of a call with arguments forces the split layout.
    comment_after_paren_forces_split:
        "function main() ~> I32 { f( /* c */ x) }"
        => "function main() ~> I32 {\n    f(\n        /* c */ x,\n    )\n}\n";
    /// A line comment after `(` starts the first argument line (decision example).
    line_comment_after_paren_starts_first_argument_line:
        "function main() ~> I32 {\n    f( // c\n    answer())\n}\n"
        => "function main() ~> I32 {\n    f(\n        // c\n        answer(),\n    )\n}\n";
    /// A line comment in an empty argument list splits it.
    line_comment_in_empty_argument_list:
        "function main() ~> I32 { f( // c\n) }"
        => "function main() ~> I32 {\n    f(\n        // c\n    )\n}\n";
    /// A comment between a callee and `(` forces a continuation line.
    comment_between_callee_and_paren_forces_continuation_line:
        "function main() ~> I32 {\n    answer // why\n    ()\n}\n"
        => "function main() ~> I32 {\n    answer // why\n        ()\n}\n";
    /// A comment before `,` shares the line with single spaces (decision example).
    comment_before_comma:
        "function main() ~> I32 { f(a/* note */,b) }"
        => "function main() ~> I32 {\n    f(a /* note */ , b)\n}\n";
    /// A trailing comment after `,` stays on the argument's line.
    trailing_comment_after_comma:
        "function main() ~> I32 {\n    f(\n        a,   // first\n        b,\n    )\n}\n"
        => "function main() ~> I32 {\n    f(\n        a, // first\n        b,\n    )\n}\n";
    /// A trailing comment inside a flat-looking call forces the split.
    trailing_comment_inside_call_forces_split:
        "function main() ~> I32 {\n    f(a, // first\n    b)\n}\n"
        => "function main() ~> I32 {\n    f(\n        a, // first\n        b,\n    )\n}\n";
    /// A comment that forces a line break before `,` puts the `,` on a continuation line.
    comment_before_comma_forces_continuation_line:
        "function main() ~> I32 {\n    f(a // first\n    , b)\n}\n"
        => "function main() ~> I32 {\n    f(\n        a // first\n            ,\n        b,\n    )\n}\n";

    // §6 Line width, calls and trailing commas.

    /// A call whose line is 101 columns wide is split (decision example).
    call_is_split_at_101_columns:
        "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_value)\n}\n"
        => "function main() ~> I32 {\n    combine_all_values(\n        first_contribution_value,\n        second_contribution_value,\n        third_contribution_value,\n    )\n}\n";
    /// A line of exactly 100 columns fits (decision example).
    call_of_100_columns_stays_flat:
        "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contributionvalue)\n}\n"
        => "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contributionvalue)\n}\n";
    /// The width counts Unicode scalar values, not bytes.
    width_counts_unicode_scalar_values:
        "function main() ~> I32 {\n    combine_all_välues(first_contribution_välue, second_contribution_välue, third_contributionvälue)\n}\n"
        => "function main() ~> I32 {\n    combine_all_välues(first_contribution_välue, second_contribution_välue, third_contributionvälue)\n}\n";
    /// Trailing comments are not counted in the width check.
    trailing_comment_is_not_counted:
        "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contributionvalue) // long\n}\n"
        => "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contributionvalue) // long\n}\n";
    /// Inline comments in the call are counted.
    inline_comment_in_call_is_counted:
        "function main() ~> I32 {\n    combine_all_values(first_contribution_value, second_contribution_value, /* c */ third_contrib_value)\n}\n"
        => "function main() ~> I32 {\n    combine_all_values(\n        first_contribution_value,\n        second_contribution_value,\n        /* c */ third_contrib_value,\n    )\n}\n";
    /// Nested calls are split outermost first (decision example).
    nested_calls_are_split_outermost_first:
        "function main() ~> I32 {\n    outer_combination(inner_lookup(alpha_value, beta_value), second_inner_lookup(gamma_value, delta_value))\n}\n"
        => "function main() ~> I32 {\n    outer_combination(\n        inner_lookup(alpha_value, beta_value),\n        second_inner_lookup(gamma_value, delta_value),\n    )\n}\n";
    /// An inner call that still does not fit is split one level deeper (decision example).
    inner_call_is_split_when_it_does_not_fit:
        "function main() ~> I32 {\n    outer(short, build_structure(first_component_identifier, second_component_identifier, third_component_identifier))\n}\n"
        => "function main() ~> I32 {\n    outer(\n        short,\n        build_structure(\n            first_component_identifier,\n            second_component_identifier,\n            third_component_identifier,\n        ),\n    )\n}\n";
    /// An author's trailing comma keeps a short call split (decision example).
    trailing_comma_forces_split:
        "function main() ~> I32 {\n    combine(answer(), answer(),)\n}\n"
        => "function main() ~> I32 {\n    combine(\n        answer(),\n        answer(),\n    )\n}\n";
    /// The split form with a trailing comma stays (decision example).
    split_call_with_trailing_comma_stays:
        "function main() ~> I32 {\n    combine(\n        answer(),\n        answer(),\n    )\n}\n"
        => "function main() ~> I32 {\n    combine(\n        answer(),\n        answer(),\n    )\n}\n";
    /// Without the trailing comma, a split call that fits becomes flat (decision example).
    split_call_without_trailing_comma_becomes_flat:
        "function main() ~> I32 {\n    combine(\n        answer(),\n        answer()\n    )\n}\n"
        => "function main() ~> I32 {\n    combine(answer(), answer())\n}\n";
    /// A nested call with a trailing comma splits the calls around it.
    nested_trailing_comma_splits_outer_call:
        "function main() ~> I32 { f(g(1,)) }"
        => "function main() ~> I32 {\n    f(\n        g(\n            1,\n        ),\n    )\n}\n";
    /// The added comma follows the last argument directly, before a comment (decision example).
    added_comma_goes_before_comment:
        "function main() ~> I32 {\n    f(answer() // c\n    )\n}\n"
        => "function main() ~> I32 {\n    f(\n        answer(), // c\n    )\n}\n";
    /// An empty argument list never gets a comma.
    empty_argument_list_gets_no_comma:
        "function main() ~> I32 { f(g(),) }"
        => "function main() ~> I32 {\n    f(\n        g(),\n    )\n}\n";
    /// In a chain, the callee is laid out by the same rules: callee split.
    chained_call_with_split_callee:
        "function main() ~> I32 { f(1,)(2) }"
        => "function main() ~> I32 {\n    f(\n        1,\n    )(2)\n}\n";
    /// In a chain, the callee is laid out by the same rules: outer call split.
    chained_call_with_split_outer_call:
        "function main() ~> I32 { f(1)(2,) }"
        => "function main() ~> I32 {\n    f(1)(\n        2,\n    )\n}\n";
    /// Long names and headers cannot be split and stay as they are.
    long_lines_that_cannot_be_split_are_accepted:
        "function a_function_with_a_name_that_is_much_longer_than_anybody_would_ever_want_to_type() ~> I32 {\n    a_name_that_is_much_longer_than_anybody_would_ever_want_to_type_into_the_editor_window_today()\n}\n"
        => "function a_function_with_a_name_that_is_much_longer_than_anybody_would_ever_want_to_type() ~> I32 {\n    a_name_that_is_much_longer_than_anybody_would_ever_want_to_type_into_the_editor_window_today()\n}\n";

    // §7 Syntax errors.

    /// One valid and one erroneous function (decision example).
    valid_function_is_formatted_next_to_erroneous_one:
        "function answer()~>I32{42}\n\nfunction main() I32 {\n  answer( )\n}\n"
        => "function answer() ~> I32 {\n    42\n}\n\nfunction main() I32 {\n  answer( )\n}\n";
    /// The leading comments of an erroneous function are kept with it.
    leading_comments_of_erroneous_function_are_kept:
        "// About bad.  \n// More.\nfunction bad() I32 { 1 }\nfunction ok()~>I32{2}\n"
        => "// About bad.  \n// More.\nfunction bad() I32 { 1 }\nfunction ok() ~> I32 {\n    2\n}\n";
    /// Leading comments end at a blank line.
    leading_comments_end_at_blank_line:
        "// Unrelated.  \n\n// About bad.  \nfunction bad() I32 { 1 }\n"
        => "// Unrelated.\n\n// About bad.  \nfunction bad() I32 { 1 }\n";
    /// A comment on the same line before `function` is formatted with the function.
    same_line_comment_before_function:
        "/* c */   function   ok() ~> I32 { 1 }"
        => "/* c */ function ok() ~> I32 {\n    1\n}\n";
    /// A comment with a diagnostic on the same line before a valid function is kept verbatim.
    erroneous_comment_before_valid_function:
        "/* \u{202E} */   function   ok()~>I32{1}\n"
        => "/* \u{202E} */   function ok() ~> I32 {\n    1\n}\n";
    /// A comment with a diagnostic between functions is kept verbatim with its whitespace.
    erroneous_comment_between_functions:
        "function a()~>I32{1}\n\n// bidi \u{202E}  \n\nfunction b()~>I32{2}\n"
        => "function a() ~> I32 {\n    1\n}\n\n// bidi \u{202E}  \n\nfunction b() ~> I32 {\n    2\n}\n";
    /// Stray tokens are kept with their surrounding whitespace.
    stray_tokens_are_kept:
        "function a()~>I32{1}\n\n  + garbage ;  \nfunction b()~>I32{2}"
        => "function a() ~> I32 {\n    1\n}\n\n  + garbage ;  \nfunction b() ~> I32 {\n    2\n}\n";
    /// Verbatim text at the start of the file keeps CRLF and trailing whitespace.
    verbatim_text_at_file_start_is_unchanged:
        "function bad() I32 {\r\n  1\r\n}  \r\n\r\nfunction ok()~>I32{2}"
        => "function bad() I32 {\r\n  1\r\n}  \r\n\r\nfunction ok() ~> I32 {\n    2\n}\n";
    /// Verbatim text at the end of the file keeps a missing final newline.
    verbatim_text_at_file_end_is_unchanged:
        "function ok()~>I32{1}\nfunction bad() I32 { 2 }"
        => "function ok() ~> I32 {\n    1\n}\nfunction bad() I32 { 2 }";
    /// An unclosed `{` makes the rest of the file verbatim.
    unclosed_brace_is_kept_to_end_of_file:
        "function ok()~>I32{1}\n\nfunction bad() ~> I32 {\n  2  \n"
        => "function ok() ~> I32 {\n    1\n}\n\nfunction bad() ~> I32 {\n  2  \n";
    /// An unterminated block comment is kept to the end of the file.
    unterminated_block_comment_is_kept:
        "function ok()~>I32{1}\n/* open  \n"
        => "function ok() ~> I32 {\n    1\n}\n/* open  \n";
    /// Verbatim regions separated only by comments are merged.
    verbatim_regions_separated_by_comments_are_merged:
        "function a() I32 { 1 }\n// between   \n\nfunction b() I32 { 2 }\n"
        => "function a() I32 { 1 }\n// between   \n\nfunction b() I32 { 2 }\n";
    /// An error in a body makes the whole function verbatim.
    error_in_body_keeps_function:
        "function ok()~>I32{1}\nfunction bad() ~> I32 {  f(,)  }\n"
        => "function ok() ~> I32 {\n    1\n}\nfunction bad() ~> I32 {  f(,)  }\n";

    /// A function with a malformed statement is kept byte-for-byte; the others are formatted.
    error_in_statement_keeps_function:
        "function ok()~>I32{1}\nfunction bad() ~> I32 {\n  comptime let  x = f()\n  comptime  x\n}\n"
        => "function ok() ~> I32 {\n    1\n}\nfunction bad() ~> I32 {\n  comptime let  x = f()\n  comptime  x\n}\n";

    // Compile-time syntax (decision 0009 §11, amendment of 2026-12-04 for #127).

    /// The second reference program of Milestone 2 is unchanged (decision example).
    second_reference_program_is_unchanged:
        include_str!("../../../examples/comptime-let.bs")
        => include_str!("../../../examples/comptime-let.bs");
    /// The compile-time example of the decision.
    compile_time_example:
        "function main() ~> I32 {\n\n    comptime   let value=answer( ) ; comptime let other = value;\n\n\n    comptime/* the transfer */value\n\n}\n"
        => "function main() ~> I32 {\n    comptime let value = answer();\n    comptime let other = value;\n\n    comptime /* the transfer */ value\n}\n";
    /// A line comment inside a statement forces a continuation line (decision example).
    line_comment_in_statement_example:
        "function main() ~> I32 {\n    comptime let value = // explains the initializer\n    answer();\n    comptime value\n}\n"
        => "function main() ~> I32 {\n    comptime let value = // explains the initializer\n        answer();\n    comptime value\n}\n";
    /// `comptime` is followed by exactly one space and its operand.
    comptime_is_followed_by_one_space:
        "function main() ~> I32 { comptime\n\n   answer( ) }"
        => "function main() ~> I32 {\n    comptime answer()\n}\n";
    /// ... also as an argument.
    comptime_in_argument:
        "function main() ~> I32 { f(comptime   g(), comptime\n1) }"
        => "function main() ~> I32 {\n    f(comptime g(), comptime 1)\n}\n";
    /// A statement is `comptime let name = initializer;`.
    statement_spacing:
        "function main() ~> I32 {\n    comptime   let value=answer( ) ;\n    comptime value\n}\n"
        => "function main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n";
    /// Each statement is on its own line at the body's indentation, the tail expression too.
    statements_and_tail_expression_are_on_their_own_lines:
        "function main() ~> I32 { comptime let a = f(); comptime let b = g(a); comptime b }"
        => "function main() ~> I32 {\n    comptime let a = f();\n    comptime let b = g(a);\n    comptime b\n}\n";
    /// A body with statements only is multi-line.
    body_with_statements_only_is_multi_line:
        "function main() ~> I32 { comptime let a = 1; }"
        => "function main() ~> I32 {\n    comptime let a = 1;\n}\n";
    /// Blank lines between statements and before the tail expression are kept as one; none
    /// after `{` or before `}`; a missing blank line is not added.
    blank_lines_between_statements_become_one:
        "function main() ~> I32 {\n\n    comptime let a = 1;\n\n\n    comptime let b = 2;\n    comptime let c = 3;\n\n    comptime c\n\n}\nfunction f() ~> I32 {\n    comptime let a = 1;\n\n}\n"
        => "function main() ~> I32 {\n    comptime let a = 1;\n\n    comptime let b = 2;\n    comptime let c = 3;\n\n    comptime c\n}\n\nfunction f() ~> I32 {\n    comptime let a = 1;\n}\n";
    /// Comments between statements: own-line comments are re-indented, blank lines next to
    /// them become one, trailing comments stay after the `;`.
    comments_between_statements:
        "function main() ~> I32 {\n  // first\n    comptime let a = 1;   // one\n\n\n        // second\n\n    comptime let b = 2; /* two */\n    comptime b\n}\n"
        => "function main() ~> I32 {\n    // first\n    comptime let a = 1; // one\n\n    // second\n\n    comptime let b = 2; /* two */\n    comptime b\n}\n";
    /// An inline comment after `;` moves with the next statement, as at other layout line
    /// breaks.
    inline_comment_after_semicolon_moves_with_next_statement:
        "function main() ~> I32 { comptime let a = 1; /* c */ comptime a }"
        => "function main() ~> I32 {\n    comptime let a = 1;\n    /* c */ comptime a\n}\n";
    /// Block comments inside compile-time constructs stay inline with one space on each side.
    block_comments_in_compile_time_constructs:
        "function main() ~> I32 {\n    comptime/* a */let/* b */value/* c */=/* d */answer()/* e */;\n    comptime/* f */value\n}\n"
        => "function main() ~> I32 {\n    comptime /* a */ let /* b */ value /* c */ = /* d */ answer() /* e */ ;\n    comptime /* f */ value\n}\n";
    /// A line comment inside a statement puts the rest on a continuation line one level
    /// deeper; blank lines there are removed.
    line_comment_in_statement_forces_continuation_line:
        "function main() ~> I32 {\n    comptime let value = // why\n\n\n    answer();\n    comptime value\n}\n"
        => "function main() ~> I32 {\n    comptime let value = // why\n        answer();\n    comptime value\n}\n";
    /// ... as does a block comment that ends its line, here before `;`.
    block_comment_ending_its_line_forces_continuation_line:
        "function main() ~> I32 {\n    comptime let value = answer() /* c */\n    ;\n    comptime /* d */\n    value\n}\n"
        => "function main() ~> I32 {\n    comptime let value = answer() /* c */\n        ;\n    comptime /* d */\n        value\n}\n";
    /// A call in a statement is split when the line, with the text before the call and the `;`,
    /// does not fit (101 columns here, 100 without the `;`); the `;` follows the `)` directly.
    call_in_statement_is_split:
        "function main() ~> I32 {\n    comptime let value = combine_all_values(first_contribution_value, second_contribution_value_two);\n    comptime value\n}\n"
        => "function main() ~> I32 {\n    comptime let value = combine_all_values(\n        first_contribution_value,\n        second_contribution_value_two,\n    );\n    comptime value\n}\n";
    /// There is no line break after `comptime` or `=`: a line that cannot be split stays.
    no_line_break_after_comptime_or_equals:
        "function main() ~> I32 {\n    comptime let a_binding_with_a_very_long_name = a_function_with_an_even_longer_name_than_that_one();\n    comptime a_binding_with_a_very_long_name\n}\n"
        => "function main() ~> I32 {\n    comptime let a_binding_with_a_very_long_name = a_function_with_an_even_longer_name_than_that_one();\n    comptime a_binding_with_a_very_long_name\n}\n";

    // Compile-time blocks, expression statements and the unit literal (decision 0013 §8,
    // amendment of 2026-12-15 for #204).

    /// A block is `comptime {`; its contents follow the rules of a body, `}` is at column 1.
    compile_time_block_layout:
        "  comptime{f( ) ;g()}"
        => "comptime {\n    f();\n    g()\n}\n";
    /// A truly empty block is `comptime { }`.
    empty_compile_time_block:
        "comptime {}\ncomptime {\n\n}\n"
        => "comptime { }\n\ncomptime { }\n";
    /// A comment-only block is multi-line, one comment per line, also after the `{` line.
    comment_only_compile_time_block:
        "comptime { /* a */ /* b */ }\ncomptime { // TODO\n}\n"
        => "comptime {\n    /* a */\n    /* b */\n}\n\ncomptime {\n    // TODO\n}\n";
    /// Comments between `comptime` and `{` are in continuation positions, as in a header.
    comments_between_comptime_and_brace:
        "comptime/* a */{ f(); }\ncomptime // b\n{ f(); }\n"
        => "comptime /* a */ {\n    f();\n}\n\ncomptime // b\n    {\n    f();\n}\n";
    /// Comments inside a block follow the rules for body contents.
    comments_inside_compile_time_block:
        "comptime {\n  // first\n    f();   // one\n\n\n        /* second */ g( /* none */ );\n\n    h() /* last */\n\n}\n"
        => "comptime {\n    // first\n    f(); // one\n\n    /* second */ g( /* none */ );\n\n    h() /* last */\n}\n";
    /// Exactly one blank line between two declarations, whether functions or blocks.
    blank_lines_between_blocks_and_functions:
        "function a() ~> I32 { 1 }\ncomptime { a(); }\n\n\n\ncomptime { a(); }\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n}\n\ncomptime {\n    a();\n}\n\ncomptime {\n    a();\n}\n\nfunction b() ~> I32 {\n    2\n}\n";
    /// Comments between declarations stay with the declaration that follows them.
    comments_between_blocks_and_functions:
        "function a() ~> I32 { 1 } // end of a\n// About the block.\ncomptime { a(); }\n// About b.\nfunction b() ~> I32 { 2 }\n"
        => "function a() ~> I32 {\n    1\n} // end of a\n\n// About the block.\ncomptime {\n    a();\n}\n\n// About b.\nfunction b() ~> I32 {\n    2\n}\n";
    /// An expression statement is its expression followed directly by `;`; whatever follows
    /// starts a new line, and blank lines after statements become one.
    expression_statements_in_body:
        "function main() ~> I32 { f( ) ; comptime let a = 1; g(a) ;\n\n\n  0 }"
        => "function main() ~> I32 {\n    f();\n    comptime let a = 1;\n    g(a);\n\n    0\n}\n";
    /// A body with expression statements only is multi-line.
    body_with_expression_statements_only:
        "function emit() ~> Unit { f(); }"
        => "function emit() ~> Unit {\n    f();\n}\n";
    /// `unit` and `Unit` need no rule of their own.
    unit_literal_and_type:
        "function nothing()~>Unit{unit}\nfunction main() ~> I32 { f(unit, unit); 0 }"
        => "function nothing() ~> Unit {\n    unit\n}\n\nfunction main() ~> I32 {\n    f(unit, unit);\n    0\n}\n";
    /// The `;` of an expression statement must follow the call on its line in the width check
    /// (101 columns with the `;`).
    call_in_expression_statement_is_split:
        "comptime {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_valu);\n}\n"
        => "comptime {\n    combine_all_values(\n        first_contribution_value,\n        second_contribution_value,\n        third_contribution_valu,\n    );\n}\n";

    // Token-sequence literals (decision 0016, amendment of 2026-12-15 for #204).

    /// The first reference program of #189: the contents of the literal are declarations, so
    /// they are formatted one level deeper than the line with `` `{ ``, and `` }` `` is on its
    /// own line at that line's indentation. The input is spelled as in decision 0016 on purpose;
    /// the output is `examples/inject-answer.bs`.
    first_inject_reference_program:
        "function main() ~> I32 {\n    answer()\n}\n\ncomptime {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n"
        => include_str!("../../../examples/inject-answer.bs");
    /// The second reference program of #189; the output is `examples/inject-helper.bs`.
    second_inject_reference_program:
        "function emit() ~> Unit {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n\ncomptime {\n    emit();\n}\n\nfunction main() ~> I32 { answer() }\n"
        => include_str!("../../../examples/inject-helper.bs");
    /// The contents follow the rules of a file: one blank line between declarations, none at
    /// the start and end, comments keep their positions.
    literal_with_several_declarations:
        "function make() ~> TokenSequence {\n    `{\n\n\n  // The answer.\n  function answer()~>I32{42} function main() ~> I32 { answer() } // done\n\n\n}`\n}\n"
        => "function make() ~> TokenSequence {\n    `{\n        // The answer.\n        function answer() ~> I32 {\n            42\n        }\n\n        function main() ~> I32 {\n            answer()\n        } // done\n    }`\n}\n";
    /// A comment on the `` `{ `` line moves into the contents, as after `{`.
    comment_after_literal_opener_moves_into_contents:
        "comptime { inject(`{ // generated\n function f() ~> I32 { 1 } }`); }"
        => "comptime {\n    inject(`{\n        // generated\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// A multi-line block comment in the contents moves together with its first line.
    multi_line_block_comment_in_literal:
        "comptime { inject(`{ /* first\n                        second */\n function f() ~> I32 { 1 } }`); }"
        => "comptime {\n    inject(`{\n        /* first\n           second */\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// Compile-time blocks in the contents are formatted as well.
    compile_time_block_in_literal:
        "comptime { inject(`{ comptime { f(); } }`); }"
        => "comptime {\n    inject(`{\n        comptime {\n            f();\n        }\n    }`);\n}\n";
    /// Contents without any element give `` `{ }` ``.
    empty_literal:
        "comptime { f(`{}`); f(`{\n\n  }`) }"
        => "comptime {\n    f(`{ }`);\n    f(`{ }`)\n}\n";
    /// Contents with comments only are formatted by the rules of a file.
    comment_only_literal:
        "comptime { f(`{ /* nothing */ }`) }"
        => "comptime {\n    f(`{\n        /* nothing */\n    }`)\n}\n";
    /// Contents that are not declarations are kept as written.
    fragment_literal_is_kept:
        "function port() ~> I32 { comptime read_env(`{   PORT  }`) }\ncomptime { f(`{ 42 }`); f(`{ (  }`) }"
        => "function port() ~> I32 {\n    comptime read_env(`{   PORT  }`)\n}\n\ncomptime {\n    f(`{ 42 }`);\n    f(`{ (  }`)\n}\n";
    /// Contents with syntax errors are kept as written, also when they span lines; only line
    /// endings and trailing whitespace are normalized.
    erroneous_literal_contents_are_kept:
        "comptime {\n        inject(`{ function answer() I32 {   \r\n            42 /* c */\n   } }`);\n}\n"
        => "comptime {\n    inject(`{ function answer() I32 {\n            42 /* c */\n   } }`);\n}\n";
    /// Comments in contents that are kept are kept as well.
    comments_in_kept_literal:
        "comptime { f(`{ PORT // the port\n  /* more */ }`) }"
        => "comptime {\n    f(`{ PORT // the port\n  /* more */ }`)\n}\n";
    /// Nested literals are formatted by the same rule, relative to their own opening line.
    nested_literals:
        "function make() ~> TokenSequence { `{ function inner() ~> TokenSequence { `{ function answer() ~> I32 { 42 } }` } }` }"
        => "function make() ~> TokenSequence {\n    `{\n        function inner() ~> TokenSequence {\n            `{\n                function answer() ~> I32 {\n                    42\n                }\n            }`\n        }\n    }`\n}\n";
    /// A literal opens on a continuation line: its contents are one level deeper than that line.
    literal_on_continuation_line:
        "function make() ~> TokenSequence {\n    comptime let tokens = // generated\n    `{ function f() ~> I32 { 1 } }`;\n    tokens\n}\n"
        => "function make() ~> TokenSequence {\n    comptime let tokens = // generated\n        `{\n            function f() ~> I32 {\n                1\n            }\n        }`;\n    tokens\n}\n";
    /// A literal in a split argument list gets the trailing comma after `` }` ``.
    literal_in_split_argument_list:
        "comptime { combine(`{ function f() ~> I32 { 1 } }`, `{ x }`,) }"
        => "comptime {\n    combine(\n        `{\n            function f() ~> I32 {\n                1\n            }\n        }`,\n        `{ x }`,\n    )\n}\n";

    /// A literal whose contents are formatted does not force the enclosing call to split.
    /// Only the text up to `` `{ `` is measured, here 100 columns.
    call_with_formatted_literal_is_measured_up_to_the_opener:
        "comptime {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_v, `{ function f() ~> I32 { 1 } }`);\n}\n"
        => "comptime {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_v, `{\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// ... at 101 columns, the call is split.
    call_with_formatted_literal_is_split_when_the_opener_does_not_fit:
        "comptime {\n    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_va, `{ function f() ~> I32 { 1 } }`);\n}\n"
        => "comptime {\n    combine_all_values(\n        first_contribution_value,\n        second_contribution_value,\n        third_contribution_va,\n        `{\n            function f() ~> I32 {\n                1\n            }\n        }`,\n    );\n}\n";
    /// A literal kept as written on one line is measured as a whole (101 columns with the `;`).
    call_with_kept_literal_is_measured_as_a_whole:
        "comptime {\n    combine_all_values(first_contribution_value, second_contribution_value, `{ PORT_NUMBER_VALUE }`);\n}\n"
        => "comptime {\n    combine_all_values(\n        first_contribution_value,\n        second_contribution_value,\n        `{ PORT_NUMBER_VALUE }`,\n    );\n}\n";

    // §7 Syntax errors in the new syntax.

    /// A compile-time block with a syntax error is kept byte-for-byte, the function next to it
    /// is formatted.
    erroneous_compile_time_block_is_kept:
        "function a()~>I32{1}\n  comptime { comptime f(); }\nfunction b()~>I32{2}\n"
        => "function a() ~> I32 {\n    1\n}\n  comptime { comptime f(); }\nfunction b() ~> I32 {\n    2\n}\n";
    /// ... also with a leading comment, which belongs to it.
    erroneous_compile_time_block_with_leading_comment:
        "// About the block.\ncomptime  {  f()  g()  }\n\nfunction b()~>I32{2}\n"
        => "// About the block.\ncomptime  {  f()  g()  }\n\nfunction b() ~> I32 {\n    2\n}\n";
    /// An unclosed literal makes its declaration erroneous.
    unclosed_literal_is_kept:
        "function a()~>I32{1}\ncomptime { inject(`{ function f() ~> I32 { 1 } ); }\n"
        => "function a() ~> I32 {\n    1\n}\ncomptime { inject(`{ function f() ~> I32 { 1 } ); }\n";
    /// The example of compile-time blocks and token sequences of the decision.
    compile_time_blocks_and_token_sequences_example:
        "// Emits the answer.\nfunction emit()~>Unit{ inject(`{\n    // generated\n    function answer() ~> I32 { 42 } }`) ; }\ncomptime/* runs emit */{emit();\n     read_env(`{   PORT }`)   // a fragment\n}\ncomptime {}\n"
        => "// Emits the answer.\nfunction emit() ~> Unit {\n    inject(`{\n        // generated\n        function answer() ~> I32 {\n            42\n        }\n    }`);\n}\n\ncomptime /* runs emit */ {\n    emit();\n    read_env(`{   PORT }`) // a fragment\n}\n\ncomptime { }\n";
    /// Contents with a syntax error are kept as written, with their line breaks (decision
    /// example).
    literal_with_syntax_error_example:
        "comptime {\n    inject(`{ function answer() I32 {\n        42 } }`);\n}\n"
        => "comptime {\n    inject(`{ function answer() I32 {\n        42 } }`);\n}\n";
    /// A literal at the top level is erroneous text.
    literal_at_top_level_is_kept:
        "`{ function f() ~> I32 { 1 } }`\nfunction b()~>I32{2}\n"
        => "`{ function f() ~> I32 { 1 } }`\nfunction b() ~> I32 {\n    2\n}\n";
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

/// A call `inner(a…, b…)` with `a_count` and `b_count` characters in its two arguments, as the
/// argument of an outer call that is kept split by a trailing comma.
fn call_in_split_list(a_count: usize, b_count: usize) -> (String, String) {
    let inner = format!("inner({}, {})", "a".repeat(a_count), "b".repeat(b_count));
    let input = format!("function main() ~> I32 {{ outer({inner},) }}");
    let flat = format!("function main() ~> I32 {{\n    outer(\n        {inner},\n    )\n}}\n");
    (input, flat)
}

#[test]
fn following_comma_is_counted_in_the_width() {
    // `        inner(…, …)` is 99 columns wide; with the `,` it is 100 and fits.
    let (input, expected) = call_in_split_list(41, 41);
    assert_eq!("        inner(".len() + 41 + 2 + 41 + 2, 100);
    assert_formats(&input, &expected);
    assert_guarantees(&input);

    // One more character: the `,` ends in column 101, so the inner call is split.
    let (input, _) = call_in_split_list(41, 42);
    let a = "a".repeat(41);
    let b = "b".repeat(42);
    let expected = format!(
        "function main() ~> I32 {{\n    outer(\n        inner(\n            {a},\n            {b},\n        ),\n    )\n}}\n"
    );
    assert_formats(&input, &expected);
    assert_guarantees(&input);
}

#[test]
fn diagnostics_and_verbatim_regions_are_reported() {
    let input = "function answer()~>I32{42}\n\nfunction main() I32 {\n  answer( )\n}\n";
    let formatted = format(input);
    let messages: Vec<_> = formatted
        .diagnostics()
        .iter()
        .map(backseat_diagnostics::Diagnostic::message)
        .collect();
    assert_eq!(messages, ["expected `~>`, found `I32`"]);
    let regions: Vec<_> = formatted
        .verbatim_regions()
        .iter()
        .map(|region| {
            input
                .get(usize::from(region.start())..usize::from(region.end()))
                .unwrap()
        })
        .collect();
    assert_eq!(regions, ["\n\nfunction main() I32 {\n  answer( )\n}\n"]);
}

#[test]
fn functions_with_compile_time_syntax_are_formatted() {
    // Compile-time syntax without errors is formatted, with no verbatim regions.
    let input = "function answer()~>I32{42}\n\nfunction main() ~> I32 {\n  comptime let value = answer();\n  comptime  value\n}\nfunction f() ~> I32 { g(comptime  1) }\n";
    let formatted = format(input);
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
    assert_eq!(
        formatted.text(),
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n\nfunction f() ~> I32 {\n    g(comptime 1)\n}\n"
    );
    assert_guarantees(input);
}

/// A statement `comptime let v = call(a…);` whose line is `width` columns wide, including the
/// `;`, laid out flat.
fn statement_with_call(width: usize) -> String {
    let prefix = "    comptime let v = call(";
    let a = "a".repeat(width - prefix.len() - 2);
    format!("function main() ~> I32 {{\n{prefix}{a});\n    comptime v\n}}\n")
}

#[test]
fn following_semicolon_is_counted_in_the_width() {
    // 100 columns including the `;`: the call stays flat.
    let input = statement_with_call(100);
    assert_eq!(input.lines().nth(1).unwrap().len(), 100);
    assert_formats(&input, &input);
    assert_guarantees(&input);

    // 101 columns: only the `;` ends in column 101, and the call is split.
    let input = statement_with_call(101);
    let a = "a".repeat(101 - "    comptime let v = call(".len() - 2);
    let expected = format!(
        "function main() ~> I32 {{\n    comptime let v = call(\n        {a},\n    );\n    comptime v\n}}\n"
    );
    assert_formats(&input, &expected);
    assert_guarantees(&input);
}

/// A function whose body is the statement `{prefix}{a…}{suffix}` with as many `a` as make its
/// line `width` columns wide, and the `a…`.
fn body_line(prefix: &str, suffix: &str, width: usize) -> (String, String) {
    let a = "a".repeat(width - prefix.len() - suffix.len());
    let input = format!("function main() ~> I32 {{\n{prefix}{a}{suffix}\n    0\n}}\n");
    assert_eq!(input.lines().nth(1).unwrap().chars().count(), width);
    (input, a)
}

#[test]
fn space_after_comptime_in_an_argument_list_is_counted_in_the_width() {
    // Regression test for #270: the flat line is measured as it is printed, including the
    // space after `comptime`. 100 columns: the call stays flat.
    let (prefix, suffix) = ("    g(comptime ", ", 1);");
    let (input, _) = body_line(prefix, suffix, 100);
    assert_formats(&input, &input);
    assert_guarantees(&input);

    // 101 columns: the call is split.
    let (input, a) = body_line(prefix, suffix, 101);
    let expected = format!(
        "function main() ~> I32 {{\n    g(\n        comptime {a},\n        1,\n    );\n    0\n}}\n"
    );
    assert_formats(&input, &expected);
    assert_guarantees(&input);
}

#[test]
fn space_after_comptime_before_a_path_is_counted_in_the_width() {
    // Regression test for #270 with `comptime` before a call on the right of `::` (decision
    // 0020). 100 columns: the call stays flat.
    let (prefix, suffix) = ("    g(comptime Outer::", "(), 1);");
    let (input, _) = body_line(prefix, suffix, 100);
    assert_formats(&input, &input);
    assert_guarantees(&input);

    // 101 columns: the call is split.
    let (input, a) = body_line(prefix, suffix, 101);
    let expected = format!(
        "function main() ~> I32 {{\n    g(\n        comptime Outer::{a}(),\n        1,\n    );\n    0\n}}\n"
    );
    assert_formats(&input, &expected);
    assert_guarantees(&input);
}

/// A function whose body calls `f(a…, comptime unsafe {` … `});` with as many `a` as make the
/// line up to the `{` `width` columns wide, and the `a…`.
fn comptime_unsafe_argument(width: usize) -> (String, String) {
    let (prefix, suffix) = ("    f(", ", comptime unsafe {");
    let a = "a".repeat(width - prefix.len() - suffix.len());
    let input =
        format!("function main() ~> I32 {{\n{prefix}{a}{suffix}\n        1\n    }});\n    0\n}}\n");
    assert_eq!(input.lines().nth(1).unwrap().chars().count(), width);
    (input, a)
}

#[test]
fn space_after_comptime_before_an_unsafe_block_is_counted_in_the_width() {
    // Regression test for #270: only the text up to `{` is measured (decision 0017, §9), with
    // the space after `comptime`. 100 columns: the list stays flat.
    let (input, _) = comptime_unsafe_argument(100);
    assert_formats(&input, &input);
    assert_guarantees(&input);

    // 101 columns: the list is split.
    let (input, a) = comptime_unsafe_argument(101);
    let expected = format!(
        "function main() ~> I32 {{\n    f(\n        {a},\n        comptime unsafe {{\n            1\n        }},\n    );\n    0\n}}\n"
    );
    assert_formats(&input, &expected);
    assert_guarantees(&input);
}

#[test]
fn syntax_errors_in_the_new_syntax_are_reported() {
    for (input, message) in [
        (
            "comptime { comptime f(); }\n",
            "nested `comptime` is not allowed",
        ),
        (
            "comptime { inject(`{ function f() ~> I32 { 1 } ); }\n",
            "unclosed token sequence",
        ),
    ] {
        let formatted = format(input);
        let messages: Vec<_> = formatted
            .diagnostics()
            .iter()
            .map(backseat_diagnostics::Diagnostic::message)
            .collect();
        assert_eq!(messages, [message], "{input}");
        assert_eq!(formatted.text(), input);
        assert_eq!(formatted.verbatim_regions().len(), 1);
    }
}

#[test]
fn literal_contents_with_syntax_errors_have_no_diagnostics() {
    // The contents of a literal are not parsed by the file's parser, so their syntax errors are
    // not diagnostics of the file; the formatter keeps them as written.
    let input = "comptime {\n    inject(`{ function answer() I32 { 42 } }`);\n}\n";
    let formatted = format(input);
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
    assert_eq!(formatted.text(), input);
}

/// `depth` nested literals, each the tail expression of a function in the contents of the one
/// around it, with the innermost one holding `function f() ~> I32 { 1 }`, all on one line.
fn literal_nest(depth: usize) -> String {
    let mut text = "function f() ~> I32 { 1 }".to_owned();
    for _ in 0..depth {
        text = format!("function g() ~> TokenSequence {{ `{{ {text} }}` }}");
    }
    text
}

#[test]
fn literals_nested_too_deeply_are_kept() {
    // The contents of 16 nested literals are formatted; the 17th literal is kept as written.
    let output = assert_guarantees(&literal_nest(17));
    let innermost = format!("`{{ {} }}`", literal_nest(0));
    let lines: Vec<&str> = output.lines().collect();
    let kept = lines
        .iter()
        .find(|line| line.trim_start().starts_with("`{ function"))
        .unwrap();
    assert_eq!(kept.trim_start(), innermost);
    assert_eq!(kept.len() - kept.trim_start().len(), 4 * 16 * 2 + 4);
    // With 16 nested literals, every literal is formatted.
    let output = assert_guarantees(&literal_nest(16));
    assert!(output.lines().all(|line| !line.contains("`{ ")), "{output}");
    assert!(output.contains("function f() ~> I32 {\n"), "{output}");
}

#[test]
fn tabs_in_kept_literals_are_kept() {
    // Contents that are kept as written keep their tabs; the output form of decision 0008,
    // §9.5 exempts them.
    let input = "comptime {\n\tf(`{\tPORT\t}`);\n}\n";
    let expected = "comptime {\n    f(`{\tPORT\t}`);\n}\n";
    assert_formats(input, expected);
    assert_eq!(assert_guarantees(input), expected);
}

#[test]
fn valid_input_has_no_diagnostics_and_no_verbatim_regions() {
    let formatted = format("function main() ~> I32 { 42 }");
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
    assert_eq!(
        formatted.into_text(),
        "function main() ~> I32 {\n    42\n}\n"
    );
}
