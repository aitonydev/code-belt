//! The errors that a check printed before a change. A project that already has errors fails every
//! check, so a change is judged by the errors it adds: the same error, in the same file, with the
//! same words, counts as one that was there before even when the change moved it to another line.

use std::collections::BTreeMap;

use code_contract::WorkspacePath;

use super::diagnostics;

/// How many times each error was printed before the change.
#[derive(Debug, Default)]
pub(crate) struct Baseline {
    counts: BTreeMap<String, usize>,
    /// The name that a rename gives a symbol, and the name it had.
    renamed: Option<(String, String)>,
}

impl Baseline {
    pub(super) fn of(printed: &str) -> Self {
        let mut counts = BTreeMap::new();
        for key in printed.lines().filter_map(diagnostics::key) {
            *counts.entry(key).or_default() += 1;
        }
        Self { counts, renamed: None }
    }

    /// The baseline of a rename, whose check words an error it already had with the new name.
    pub(super) fn renaming(self, renamed: Option<(String, String)>) -> Self {
        Self { renamed, ..self }
    }

    /// The baseline with each renamed file named by its new path, as the check after the change
    /// prints it: at the head of an error, and in its words, as an import cycle names its files
    /// and an error of a Python import names its module.
    /// `renames` maps each new path to the old one.
    pub(super) fn moved(self, renames: &BTreeMap<WorkspacePath, WorkspacePath>) -> Self {
        let counts = self
            .counts
            .into_iter()
            .map(|(key, count)| {
                let named = renames.iter().fold(key, |key, (to, from)| {
                    let key = named_anew(&key, from.as_str(), to.as_str());
                    match python_module(from).zip(python_module(to)) {
                        Some((from, to)) => named_anew(&key, &from, &to),
                        None => key,
                    }
                });
                (named, count)
            })
            .collect();
        Self { counts, ..self }
    }

    /// The error lines of `printed` that the baseline does not account for, each as it was printed.
    pub(super) fn added(&self, printed: &str) -> Vec<String> {
        let mut left = self.counts.clone();
        let mut added = Vec::new();
        for line in printed.lines() {
            let Some(key) = diagnostics::key(line) else {
                continue;
            };
            let old = self
                .renamed
                .as_ref()
                .map(|(new, old)| named_anew(&key, new, old));
            let mut known = std::iter::once(key).chain(old);
            match known.find(|key| left.get(key).is_some_and(|count| *count > 0)) {
                Some(key) => *left.entry(key).or_default() -= 1,
                None => added.push(line.to_owned()),
            }
        }
        added
    }
}

/// The name that imports a Python file, from the root of the project or from its `src` folder.
fn python_module(file: &WorkspacePath) -> Option<String> {
    let path = file.as_str();
    let module = path
        .strip_suffix(".py")
        .or_else(|| path.strip_suffix(".pyi"))?;
    let module = module.strip_prefix("src/").unwrap_or(module);
    let module = module.strip_suffix("/__init__").unwrap_or(module);
    Some(module.replace('/', "."))
}

/// The text with each whole path `from` written as `to`, whatever folder precedes it.
fn named_anew(text: &str, from: &str, to: &str) -> String {
    let part_of_a_name = |next: char| next.is_alphanumeric() || ['_', '-', '.', '/'].contains(&next);
    let whole = |at: usize| {
        let (before, after) = (text.get(..at), text.get(at + from.len()..));
        !before.is_some_and(|text| text.ends_with(|next| next != '/' && part_of_a_name(next)))
            && !after.is_some_and(|text| text.starts_with(part_of_a_name))
    };
    let mut places = text
        .match_indices(from)
        .map(|(at, _)| at)
        .filter(|at| whole(*at))
        .collect::<Vec<_>>();
    let mut named = text.to_owned();
    while let Some(at) = places.pop() {
        named.replace_range(at..at + from.len(), to);
    }
    named
}

#[cfg(test)]
#[path = "baseline_tests.rs"]
mod tests;
