//! Module paths and the module-path order (decision 0025, §3, §13).

use std::cmp::Ordering;
use std::fmt;

/// The path of a module of a project: its segments, from the top-level
/// module down (decision 0025, §3).
///
/// The module of the file `src/geometry/shapes.bs` has the path
/// `geometry::shapes`, with the segments `geometry` and `shapes`. A single
/// source file is a project with one module whose path is **empty**
/// ([`ModulePath::empty`]), which keeps every name unqualified (decision
/// 0025, §11).
///
/// The type does not check its segments: whether a segment is a valid
/// module name (decision 0025, §4, `E0064`) is decided by the walk of
/// `src/`. A segment should not be empty or contain `::`, so that the
/// [`Display`](fmt::Display) form names one path only.
///
/// # Order
///
/// [`Ord`] is the **module-path order** of decision 0025, §13, which
/// lowering into the AST, construction, diagnostics, dumps and the sorting
/// of imports share: paths are compared **segment by segment**, each
/// segment by its **Unicode scalar values**, and a path that is a prefix of
/// another comes **first**. A parent therefore comes before its children,
/// and its children before its next sibling. [`compare_paths`] applies the
/// same order to other sequences of segments, such as the path of an
/// import, which ends with a declaration's name.
///
/// ```
/// use backseat_base::ModulePath;
///
/// let mut paths = vec![
///     ModulePath::new(["b"]),
///     ModulePath::new(["a_c"]),
///     ModulePath::new(["a", "c"]),
///     ModulePath::new(["a"]),
///     ModulePath::new(["a", "b"]),
/// ];
/// paths.sort();
/// let shown: Vec<String> = paths.iter().map(ToString::to_string).collect();
/// assert_eq!(shown, ["a", "a::b", "a::c", "a_c", "b"]);
/// assert!(ModulePath::empty() < ModulePath::new(["a"]));
/// ```
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ModulePath {
    /// The segments, from the top-level module down.
    segments: Vec<String>,
}

impl ModulePath {
    /// The empty path, the path of the module of a single source file.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            segments: Vec::new(),
        }
    }

    /// The path with the segments, from the top-level module down.
    #[must_use]
    pub fn new<S: Into<String>>(segments: impl IntoIterator<Item = S>) -> Self {
        Self {
            segments: segments.into_iter().map(Into::into).collect(),
        }
    }

    /// The segments, from the top-level module down; none for the empty
    /// path.
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Whether the path is empty: the path of a single source file.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// The path of a child module: this path followed by `segment`.
    #[must_use]
    pub fn child(&self, segment: impl Into<String>) -> Self {
        let mut segments = self.segments.clone();
        segments.push(segment.into());
        Self { segments }
    }
}

/// Compares two paths by the module-path order (decision 0025, §13): segment
/// by segment, each segment by its Unicode scalar values, and a path that is
/// a prefix of the other first.
///
/// This is the order of [`ModulePath`], for any sequence of segments: the
/// formatter sorts imports by their paths, which end with a declaration's
/// name, with it (decision 0025, §18).
///
/// ```
/// use std::cmp::Ordering;
/// use backseat_base::compare_paths;
///
/// assert_eq!(compare_paths(["census", "count"], ["shapes", "Point"]), Ordering::Less);
/// assert_eq!(compare_paths(["shapes", "Point"], ["shapes", "geometry", "area"]), Ordering::Less);
/// assert_eq!(compare_paths(["a"], ["a", "b"]), Ordering::Less);
/// ```
#[must_use]
pub fn compare_paths<A, B>(
    a: impl IntoIterator<Item = A>,
    b: impl IntoIterator<Item = B>,
) -> Ordering
where
    A: AsRef<str>,
    B: AsRef<str>,
{
    let mut a = a.into_iter();
    let mut b = b.into_iter();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) => {
                // `str` compares by bytes, and the UTF-8 byte order is the
                // order of the Unicode scalar values.
                let order = a.as_ref().cmp(b.as_ref());
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

/// Orders paths by the module-path order (decision 0025, §13), as
/// [`compare_paths`] does.
impl Ord for ModulePath {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_paths(&self.segments, &other.segments)
    }
}

impl PartialOrd for ModulePath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Formats the path as its segments joined by `::`, e.g. `geometry::shapes`;
/// the empty path as the empty text.
impl fmt::Display for ModulePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.segments.iter().enumerate() {
            if index > 0 {
                f.write_str("::")?;
            }
            f.write_str(segment)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_of_decision_0025_are_in_module_path_order() {
        let ordered = [
            ModulePath::empty(),
            ModulePath::new(["a"]),
            ModulePath::new(["a", "b"]),
            ModulePath::new(["a", "b", "c"]),
            ModulePath::new(["a", "c"]),
            ModulePath::new(["a_c"]),
            ModulePath::new(["b"]),
        ];
        for (i, left) in ordered.iter().enumerate() {
            for (j, right) in ordered.iter().enumerate() {
                assert_eq!(left.cmp(right), i.cmp(&j), "{left} against {right}");
                assert_eq!(left.partial_cmp(right), Some(i.cmp(&j)));
            }
        }
    }

    #[test]
    fn segments_compare_by_unicode_scalar_values() {
        // `Z` (U+005A) < `_` (U+005F) < `a` (U+0061) < `é` (U+00E9) <
        // `ω` (U+03C9) < `中` (U+4E2D) < `😀` (U+1F600): neither by case nor
        // by locale, and supplementary characters after the BMP (unlike
        // UTF-16 code units, where a surrogate U+D83D would sort before
        // U+E000..).
        let ordered = ["Z", "_", "a", "é", "ω", "中", "\u{E000}", "😀"];
        for (left, right) in ordered.iter().zip(ordered.iter().skip(1)) {
            assert_eq!(
                ModulePath::new([*left]).cmp(&ModulePath::new([*right])),
                Ordering::Less,
                "{left} < {right}"
            );
        }
        // A longer segment with a smaller first character comes first.
        assert!(ModulePath::new(["ab"]) < ModulePath::new(["é"]));
        // The segment boundary matters more than the characters: `a::z`
        // has the prefix `a`, `a_b` does not.
        assert!(ModulePath::new(["a", "z"]) < ModulePath::new(["a_b"]));
        assert!(ModulePath::new(["é", "z"]) < ModulePath::new(["éa"]));
    }

    #[test]
    fn compare_paths_orders_import_paths_like_module_paths() {
        assert_eq!(
            compare_paths(["census", "count"], ["shapes", "Point"]),
            Ordering::Less
        );
        assert_eq!(
            compare_paths(["shapes", "Point"], ["shapes", "geometry", "area"]),
            Ordering::Less
        );
        assert_eq!(
            compare_paths(["shapes", "Point"], ["shapes", "Point"]),
            Ordering::Equal
        );
        assert_eq!(
            compare_paths(["shapes", "geometry"], ["shapes"]),
            Ordering::Greater
        );
        assert_eq!(
            compare_paths(Vec::<String>::new(), Vec::<&str>::new()),
            Ordering::Equal
        );
    }

    #[test]
    fn paths_display_their_segments_joined_by_double_colons() {
        assert_eq!(ModulePath::empty().to_string(), "");
        assert_eq!(ModulePath::new(["shapes"]).to_string(), "shapes");
        assert_eq!(
            ModulePath::new(["geometry", "shapes"]).to_string(),
            "geometry::shapes"
        );
    }

    #[test]
    fn paths_expose_their_segments_and_build_children() {
        let geometry = ModulePath::new(["geometry"]);
        let shapes = geometry.child("shapes");
        assert_eq!(shapes.segments(), ["geometry", "shapes"]);
        assert!(!shapes.is_empty());
        assert!(ModulePath::empty().is_empty());
        assert_eq!(ModulePath::default(), ModulePath::empty());
        assert!(geometry < shapes);
    }
}
