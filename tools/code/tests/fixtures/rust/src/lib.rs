//! A crate whose uses are known by construction. Each comment says what uses the item.
mod shapes;

pub use shapes::area;

/// The entry of the crate: nothing in the workspace calls it.
pub fn total(side: u32) -> u32 {
    helper(side) + shapes::Square::new(side).side
}

/// Used by `total`.
fn helper(side: u32) -> u32 {
    side + 1
}

/// Used only by a test.
fn only_in_tests() -> u32 {
    2
}

/// Used by nothing: the word never_used in this comment is no use.
fn never_used() -> &'static str {
    "never_used"
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts() {
        assert_eq!(super::only_in_tests(), 2);
    }
}
