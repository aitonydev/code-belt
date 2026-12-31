//! A standalone root under a config limits verification if it reads a file of
//! the change. Ask the compiler for the reasons it included each file, then
//! follow those edges back to the roots, including through packages.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use code_contract::WorkspacePath;

use crate::Ending;
use crate::change::process::{check_not_run, run_listing};
use crate::provider::governed::Folders;

pub(super) fn reached(
    root: &Path,
    compiler: &[String],
    unowned: &[WorkspacePath],
    edited: &BTreeSet<&WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<WorkspacePath>, Ending> {
    let mut folders = Folders::default();
    let mut roots: Vec<_> = unowned
        .iter()
        .filter(|file| folders.project(root, file).is_some())
        .cloned()
        .collect();
    let mut listing = compiler.to_vec();
    listing.extend(["--noEmit", "--listFilesOnly", "--explainFiles"].map(str::to_owned));
    listing.extend(["--locale", "en", "--pretty", "false"].map(str::to_owned));
    let options = listing.len();
    listing.extend(
        roots
            .iter()
            .filter(|file| !edited.contains(file))
            .map(|file| format!("./{file}")),
    );
    if listing.len() == options {
        return Ok(roots);
    }
    let bytes = run_listing(root, &listing, &[], stop, &crate::clock::Monotonic)?.stdout;
    let text = std::str::from_utf8(&bytes).map_err(|error| check_not_run(&listing, &error.to_string()))?;
    // An unfamiliar explanation cannot prove that a root is independent.
    if let Some(readers) = readers(
        text,
        listing.split_at(options).1,
        edited.iter().map(|file| file.as_str()),
    ) {
        roots.retain(|file| readers.contains(file.as_str()));
    }
    Ok(roots)
}

/// What follows the reader of an import that the compiler adds by itself.
const IMPLIED: [&str; 2] = [
    " to import 'jsx' and 'jsxs' factory functions",
    " to import 'importHelpers' as specified in compilerOptions",
];

#[derive(Default)]
struct Explanation<'a> {
    roots: HashSet<&'a str>,
    parents: HashMap<&'a str, Vec<&'a str>>,
    shared: HashSet<&'a str>,
}

impl<'a> Explanation<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let mut result = Self::default();
        let mut file = None;
        for line in text.lines() {
            if line.starts_with(' ') {
                result.reason(file?, line.trim_start())?;
            } else {
                file = Some(line);
                result.parents.entry(line).or_default();
            }
        }
        // An ambiguous quoted path can leave a parent outside the listing.
        result
            .parents
            .values()
            .flatten()
            .all(|file| result.parents.contains_key(file))
            .then_some(result)
    }

    fn reason(&mut self, file: &'a str, reason: &'a str) -> Option<()> {
        if reason == "Root file specified for compilation" {
            self.roots.insert(file);
        } else if reason.starts_with("Default library for target ")
            || reason.starts_with("Entry point for implicit type library ")
        {
            self.shared.insert(file);
        } else if ![
            "File is CommonJS module because ",
            "File is ECMAScript module because ",
        ]
        .iter()
        .any(|prefix| reason.starts_with(prefix))
        {
            let (_, from) = reason.split_once(" from file '")?;
            let from = IMPLIED
                .iter()
                .find_map(|purpose| from.strip_suffix(purpose))
                .unwrap_or(from)
                .strip_suffix('\'')?;
            let path = from
                .split_once("' with packageId '")
                .map_or(from, |(path, _)| path);
            self.parents.entry(file).or_default().push(path);
        }
        Some(())
    }
}

/// An explicit root can itself be imported by another root. An implicit
/// library is available to every root without an edge naming the reader.
fn readers<'a>(text: &'a str, roots: &[String], edited: impl Iterator<Item = &'a str>) -> Option<HashSet<&'a str>> {
    let mut graph = Explanation::parse(text)?;
    if !roots
        .iter()
        .all(|file| graph.roots.contains(file.trim_start_matches("./")))
    {
        return None;
    }
    let mut pending: Vec<_> = edited.collect();
    let mut seen = HashSet::new();
    while let Some(file) = pending.pop() {
        if graph.shared.contains(file) {
            return None;
        }
        if seen.insert(file) {
            pending.extend(graph.parents.remove(file).unwrap_or_default());
        }
    }
    Some(seen)
}

#[cfg(test)]
mod tests {
    use super::readers;

    #[test]
    fn missing_roots_and_unknown_reasons_cannot_clear_a_consumer() {
        let roots = ["./client.ts".to_owned()];
        for explanation in [
            "",
            "client.ts\n  Root file specified for compilation\nsource.ts\n  Unknown reason",
            "client.ts\n  Root file specified for compilation\nsource.ts\n  Imported via 'source' from file 'missing.ts'",
            "client.ts\n  Root file specified for compilation\nsource.ts\n  Entry point for implicit type library 'global'",
        ] {
            assert!(readers(explanation, &roots, ["source.ts"].into_iter()).is_none());
        }
    }

    /// Every React project with a loose script gives the first of these, and lost its complete answer.
    #[test]
    fn an_import_that_the_compiler_adds_names_its_reader() {
        for purpose in super::IMPLIED {
            let text = format!(
                "tool.mjs\n   Root file specified for compilation\nhelp.d.ts\n   Imported via \"help\" from file 'tool.mjs' with packageId 'help/help.d.ts@1'{purpose}\n   Imported via \"help\" from file 'tool.mjs'{purpose}"
            );
            let roots = ["./tool.mjs".to_owned()];
            let of = |edited| readers(&text, &roots, [edited].into_iter()).expect("complete listing");
            assert!(!of("source.ts").contains("tool.mjs"));
            assert!(of("help.d.ts").contains("tool.mjs"));
        }
    }

    #[test]
    fn a_reference_through_a_package_reaches_its_roots_even_in_a_cycle() {
        let text = "client.ts\n  Root file specified for compilation\n  Imported via 'x' from file 'index.d.ts'\nindex.d.ts\n   Imported via 'pkg' from file 'client.ts' with packageId 'pkg/index.d.ts@1'\nvalue.ts\n   Referenced via './value.ts' from file 'index.d.ts'";
        let found = readers(text, &["./client.ts".to_owned()], ["value.ts"].into_iter()).expect("complete listing");
        assert_eq!(found, ["value.ts", "client.ts", "index.d.ts"].into());
    }
}
