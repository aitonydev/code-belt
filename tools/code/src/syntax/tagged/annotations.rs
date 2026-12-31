//! A Java framework finds what an annotation marks, as Spring calls a `@Bean` method and a test engine an
//! `@Override` of its callback, and no reference names that call. The outline keeps, for each
//! declaration, the annotations that may mark it for one: its own, and those of each type that
//! holds it. A declaration's node starts at its modifiers, so its annotations stand between the
//! start of the node and its name.

use std::collections::BTreeMap;

use code_contract::SymbolKind;

use crate::syntax::outline::{Item, Mark, Site};

/// What the annotations of a file mark: the first byte of each annotation that may register each
/// declaration, by the first byte of its name, and how each annotation is written.
pub(super) struct Marked {
    pub registering: BTreeMap<usize, Vec<usize>>,
    pub marks: BTreeMap<usize, Mark>,
    pub heritage: BTreeMap<usize, Vec<Option<String>>>,
}

/// The annotations that mark a declaration without registering it.
const MARKING: [&str; 9] = [
    "Deprecated",
    "FunctionalInterface",
    "SuppressWarnings",
    "SafeVarargs",
    "Nullable",
    "NonNull",
    "Nonnull",
    "NotNull",
    "CheckForNull",
];

/// The annotations of each declaration, with how each is written.
pub(super) fn registering(text: &str, imports: &BTreeMap<String, String>, items: &[Item]) -> Marked {
    let mut found = Marked { registering: BTreeMap::new(), marks: BTreeMap::new(), heritage: BTreeMap::new() };
    held(text, imports, items, &[], &mut found);
    found
}

fn held(text: &str, imports: &BTreeMap<String, String>, items: &[Item], holders: &[usize], found: &mut Marked) {
    for item in items {
        let mut marks = holders.to_vec();
        for (at, mark) in own(text, imports, item) {
            marks.push(at);
            found.marks.insert(at, mark);
        }
        if !marks.is_empty() {
            found.registering.insert(item.start, marks.clone());
        }
        held(text, imports, &item.members, &marks, found);
    }
}

/// The registering annotations written before the name of `item`, each at its first byte.
fn own(text: &str, imports: &BTreeMap<String, String>, item: &Item) -> Vec<(usize, Mark)> {
    let start = item.node.0;
    let modifiers = text.get(start..item.start).unwrap_or_default();
    let site = if matches!(
        item.kind,
        SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum
    ) {
        Site::Type
    } else {
        Site::Member
    };
    modifiers
        .match_indices('@')
        .filter_map(|(at, _)| {
            let after = &modifiers[at + 1..];
            let written: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            let (module, simple) = written
                .rsplit_once('.')
                .map_or((None, written.as_str()), |(module, simple)| {
                    (Some(module.to_owned()), simple)
                });
            let module = module.or_else(|| imports.get(simple).cloned());
            let literal = after[written.len()..]
                .trim_start()
                .strip_prefix('(')
                .is_some_and(|arguments| arguments.trim_start().starts_with('"'));
            (!simple.is_empty() && simple != "interface" && !MARKING.contains(&simple)).then(|| {
                (
                    start + at,
                    Mark { site, name: Some(simple.to_owned()), module, literal },
                )
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "annotations_tests.rs"]
mod tests;
