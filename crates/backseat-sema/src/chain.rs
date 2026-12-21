//! The chains of function names in the notes of diagnostics: the nesting
//! chain of `E0044` (decision record 0011-execution-policy, §1) and the
//! runtime call chain of `E0048` (decision record 0015-capability-gate,
//! §5).

/// The largest number of functions that a chain names in full; a longer
/// chain is shortened to its first [`SHORTENED_CHAIN_HEAD`] functions
/// ([`chain_note`]). The chain of nested evaluations then ends with an
/// ellipsis and its last function, and the chain of a cycle with more
/// evaluations than the nesting limit ends with the ellipsis that it ends
/// with anyway.
const MAX_CHAIN_NAMES: usize = 8;
/// The number of functions at the start of a shortened chain (see
/// [`MAX_CHAIN_NAMES`]).
const SHORTENED_CHAIN_HEAD: usize = 3;

/// The chain of function names `names` in the note of `E0044` (and of the
/// runtime call chain of `E0048`), joined with arrows.
///
/// An `open` chain, the walk along a cycle, continues with an ellipsis. A
/// chain of more than [`MAX_CHAIN_NAMES`] names is shortened to its first
/// [`SHORTENED_CHAIN_HEAD`] names and an ellipsis, followed by its last
/// name unless it is open: `f6 → f7 → f8 → … → f70`, and `a → b → c → …`
/// for a cycle.
pub(crate) fn chain_note(names: &[String], open: bool) -> String {
    let shortened = names.len() > MAX_CHAIN_NAMES;
    let shown = if shortened {
        names.get(..SHORTENED_CHAIN_HEAD).unwrap_or(names)
    } else {
        names
    };
    let mut chain = shown.join(" → ");
    if shortened || open {
        chain.push_str(" → …");
    }
    if let Some(last) = names.last().filter(|_| shortened && !open) {
        chain = format!("{chain} → {last}");
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_notes_shorten_long_chains() {
        let names = |count: usize| -> Vec<String> { (0..count).map(|n| format!("f{n}")).collect() };
        assert_eq!(chain_note(&names(1), false), "f0");
        assert_eq!(
            chain_note(&names(8), false),
            "f0 → f1 → f2 → f3 → f4 → f5 → f6 → f7"
        );
        assert_eq!(chain_note(&names(9), false), "f0 → f1 → f2 → … → f8");
        // The walk along a cycle continues with an ellipsis.
        assert_eq!(chain_note(&names(3), true), "f0 → f1 → f2 → …");
        assert_eq!(
            chain_note(&names(8), true),
            "f0 → f1 → f2 → f3 → f4 → f5 → f6 → f7 → …"
        );
        assert_eq!(chain_note(&names(9), true), "f0 → f1 → f2 → …");
    }
}
