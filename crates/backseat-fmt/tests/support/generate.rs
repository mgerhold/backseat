//! Generated inputs shared by the test targets that check the guarantees of decision 0008, §9:
//! a deterministic pseudo-random number generator and the generator of declarations with
//! random trivia.

/// A deterministic pseudo-random number generator (a 64-bit linear congruential generator).
pub(crate) struct Random(pub(crate) u64);

impl Random {
    /// The next number below `bound`.
    pub(crate) fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % bound
    }
}

/// Up to three declarations chosen from `templates`, the non-trivia tokens of valid
/// declarations, separated by line breaks or spaces. After each token comes, at random, one of
/// `pieces` (erroneous or unusual input), one of `trivia` (whitespace and comments without
/// errors), a space or nothing.
pub(crate) fn declarations(
    random: &mut Random,
    templates: &[&[&str]],
    pieces: &[&str],
    trivia: &[&str],
) -> String {
    let mut input = String::new();
    for _ in 0..random.below(4) {
        for token in templates[random.below(templates.len())] {
            input.push_str(token);
            if random.below(40) == 0 {
                input.push_str(pieces[random.below(pieces.len())]);
            } else if random.below(3) == 0 {
                input.push_str(trivia[random.below(trivia.len())]);
            } else if random.below(2) == 0 {
                input.push(' ');
            }
        }
        input.push_str(["\n", "\n\n", " ", ""][random.below(4)]);
    }
    input
}
