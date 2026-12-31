//! What the syntax of the texts read most recently gave: their trees and the facts of their places.
//! One question reads a file for its names, its declarations, its outline and its usages, and the next
//! question reads it again. Each depends only on the text and on how it is read, so the digest of the
//! text finds it and an edit misses it.

use std::convert::Infallible;
use std::hash::Hash;

use quick_cache::{Weighter, sync::Cache};

/// A tree takes some ten to twenty times the bytes of its text, so this keeps the trees of one
/// parser near 80 MiB.
const KEPT_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

/// The estimate of entries that gives a cache one shard. A cache divides its budget among its shards,
/// one for each quarter of a core by default, and never keeps an entry over the part of one shard.
pub(crate) const ONE_SHARD: usize = 1;

/// Trees by the way they are parsed and the digest of their text.
pub(crate) struct Recent<How, Tree>(Cache<(How, blake3::Hash), Kept<Tree>, SourceBytes>);

#[derive(Clone)]
struct Kept<Tree> {
    tree: Tree,
    source_bytes: u64,
}

#[derive(Clone)]
struct SourceBytes;

impl<Key, Tree> Weighter<Key, Kept<Tree>> for SourceBytes {
    fn weight(&self, _: &Key, kept: &Kept<Tree>) -> u64 {
        kept.source_bytes.max(1)
    }
}

impl<How: Clone + Eq + Hash, Tree: Clone> Recent<How, Tree> {
    pub(crate) fn new() -> Self {
        Self::within(KEPT_SOURCE_BYTES)
    }

    pub(crate) fn within(source_bytes: u64) -> Self {
        Self(Cache::with_weighter(ONE_SHARD, source_bytes, SourceBytes))
    }

    /// The tree of `text`, parsed now when it is not kept.
    pub(crate) fn of(&self, text: &str, how: How, parse: impl FnOnce() -> Tree) -> Tree {
        let key = (how, blake3::hash(text.as_bytes()));
        let source_bytes = u64::try_from(text.len()).unwrap_or(u64::MAX);
        let Ok(kept) = self.0.get_or_insert_with(&key, || {
            Ok::<_, Infallible>(Kept { tree: parse(), source_bytes })
        });
        kept.tree
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::Recent;

    #[test]
    fn a_text_is_parsed_again_only_when_it_or_its_parser_differs() {
        let recent = Recent::<&str, String>::new();
        let parses = Cell::new(0);
        let read = |text: &str, how: &'static str| {
            recent.of(text, how, || {
                parses.set(parses.get() + 1);
                format!("{how}: {text}")
            })
        };
        assert_eq!(read("fn a() {}", "rust"), "rust: fn a() {}");
        assert_eq!(read("fn a() {}", "rust"), "rust: fn a() {}");
        assert_eq!(parses.get(), 1);
        assert_eq!(read("fn b() {}", "rust"), "rust: fn b() {}");
        assert_eq!(read("fn a() {}", "go"), "go: fn a() {}");
        assert_eq!(parses.get(), 3);
    }

    #[test]
    fn a_text_as_large_as_most_of_the_bound_is_kept() {
        let recent = Recent::<(), usize>::within(100);
        let text = "a".repeat(90);
        let parses = Cell::new(0);
        for _ in 0..2 {
            recent.of(&text, (), || parses.replace(parses.get() + 1));
        }
        assert_eq!(parses.get(), 1);
    }

    #[test]
    fn the_kept_texts_stay_within_the_bound() {
        let recent = Recent::<(), usize>::within(100);
        for text in (0..50).map(|number| format!("{number:010}")) {
            recent.of(&text, (), || 0);
        }
        assert!(
            recent.0.weight() <= 100,
            "{} bytes are kept",
            recent.0.weight()
        );
    }
}
