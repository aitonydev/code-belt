//! Go constants that take their value from their place in a parenthesised declaration.

use super::super::tree::{ancestors, children, nodes};
use super::Grammar;

/// Whether a constant of the file, whose name starts at `at`, stands above another constant of its
/// declaration that counts with `iota` or repeats the expression above it. Without the first, the
/// second has another value, and the file still compiles. `None` when the file does not parse.
pub(crate) fn numbers_the_next(text: &str, at: usize) -> Option<bool> {
    let tree = Grammar::Go.tree(text)?;
    let name = tree.root_node().descendant_for_byte_range(at, at + 1)?;
    let Some(spec) = ancestors(name).find(|node| node.kind() == "const_spec") else {
        return Some(false);
    };
    let below = spec.parent().map_or_else(Vec::new, children);
    Some(
        below
            .into_iter()
            .filter(|next| next.kind() == "const_spec" && next.start_byte() > spec.start_byte())
            .any(|next| {
                next.child_by_field_name("value")
                    .is_none_or(|value| nodes(value).any(|node| node.kind() == "iota"))
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::numbers_the_next;

    #[test]
    fn a_go_constant_above_one_that_counts_or_repeats_gives_it_its_value() {
        let at = |text: &str, name: &str| numbers_the_next(text, text.find(name).expect("the name"));
        let counted = "package p\n\nconst (\n\tLow = iota\n\tMid\n\tHigh\n)\n";
        assert_eq!(at(counted, "Mid"), Some(true));
        assert_eq!(at(counted, "High"), Some(false));
        let explicit = "package p\n\nconst (\n\tLow = 1\n\tHigh = 2\n)\n\nconst Alone = 3\n";
        assert_eq!(at(explicit, "Low"), Some(false));
        assert_eq!(at(explicit, "Alone"), Some(false));
        assert_eq!(
            at(
                "package p\n\nconst (\n\tA = 1 << iota\n\tB = 1 << iota\n)\n",
                "A"
            ),
            Some(true)
        );
    }
}
