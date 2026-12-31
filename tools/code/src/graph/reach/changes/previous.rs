//! The regular-file overlay that turns the verified live tree into Git's before tree.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use code_contract::{Gap, WorkspacePath};

use super::git::{Git, Touched};
use crate::graph::typescript::{BeforeFiles, Resolver};
use crate::graph::{Graph, packages, rust};
use crate::provider::Language;
use crate::question::Ending;
use crate::workspace::Sources;

const MAX_FILES: usize = 256;
const MAX_BYTES: usize = 64 * 1024 * 1024;

pub(in crate::graph::reach) struct Previous {
    pub(in crate::graph::reach) files: Arc<BeforeFiles>,
    pub(in crate::graph::reach) roots: BTreeSet<WorkspacePath>,
    languages: BTreeSet<Language>,
}

impl Previous {
    pub(in crate::graph::reach) fn graph(
        &self,
        root: &Path,
        sources: &Sources,
        stop: &dyn Fn() -> bool,
    ) -> Result<Graph, Ending> {
        let mut graph = Graph::default();
        let resolver = Resolver::before(root, Arc::clone(&self.files));
        let live = sources.iter().filter_map(|(file, (language, text))| {
            (self.languages.contains(language) && !self.files.contains_key(file)).then_some((file, *language, text.as_str()))
        });
        let old = self.sources(&mut graph.gaps);
        let input = old.into_iter().chain(live);
        for (file, language, text) in input.clone() {
            Ending::check_stop(stop)?;
            graph
                .read
                .insert(file.clone(), blake3::hash(text.as_bytes()));
            if language == Language::TypeScript {
                resolver.edges(file, text, &mut graph)?;
            }
        }
        resolver.finish(&mut graph);
        rust::edges(
            root,
            input
                .clone()
                .filter_map(|(file, language, text)| (language == Language::Rust).then_some((file, text))),
            stop,
            &mut graph,
            rust::Evidence::Modules,
        )?;
        let earlier: Sources = input
            .map(|(file, language, text)| (file.clone(), (language, text.to_owned())))
            .collect();
        packages::add(root, &earlier, &self.languages, &mut graph, stop)?;
        Ok(graph)
    }

    fn sources<'a>(&'a self, gaps: &mut Vec<Gap>) -> Vec<(&'a WorkspacePath, Language, &'a str)> {
        self.files
            .iter()
            .filter_map(|(file, contents)| {
                let language = Language::of(Path::new(file.as_str()))?;
                if !self.languages.contains(&language) {
                    return None;
                }
                let text = std::str::from_utf8(contents.as_deref()?)
                    .map_err(|_| {
                        gaps.push(gap(file, "the earlier source file is not UTF-8"));
                    })
                    .ok()?;
                Some((file, language, text))
            })
            .collect()
    }
}

pub(super) fn read(git: &Git<'_>, touched: &[Touched], gaps: &mut Vec<Gap>) -> Result<Option<Previous>, Ending> {
    let rust_allowed = !touched.iter().any(changed_cargo_layout);
    let chosen: Vec<_> = touched
        .iter()
        .filter_map(|entry| entry.before.as_ref())
        .filter_map(|side| {
            let language = Language::of(Path::new(side.file.as_str()))?;
            if language == Language::Rust && !rust_allowed {
                gaps.push(gap(
                    &side.file,
                    "the earlier Rust graph needs a different Cargo target inventory",
                ));
                return None;
            }
            Some((side.file.clone(), language))
        })
        .collect();
    let (roots, languages): (BTreeSet<_>, BTreeSet<_>) = chosen.into_iter().unzip();
    let Some(first) = roots.first() else {
        return Ok(None);
    };
    if let Some(side) = touched
        .iter()
        .flat_map(|entry| entry.before.iter().chain(&entry.after))
        .find(|side| !side.regular)
    {
        gaps.push(gap(
            &side.file,
            "the earlier module graph needs a changed Git link or submodule",
        ));
        return Ok(None);
    }
    if touched.len() > MAX_FILES {
        gaps.push(gap(
            first,
            "the earlier module graph exceeds the 256-change reading limit",
        ));
        return Ok(None);
    }
    let Some(files) = contents(git, touched)? else {
        gaps.push(gap(
            first,
            "the earlier module graph exceeds the 64 MiB reading limit",
        ));
        return Ok(None);
    };
    Ok(Some(Previous { files: Arc::new(files), roots, languages }))
}

fn contents(git: &Git<'_>, touched: &[Touched]) -> Result<Option<BeforeFiles>, Ending> {
    let mut files: BeforeFiles = touched
        .iter()
        .filter_map(|entry| entry.after.as_ref())
        .map(|side| (side.file.clone(), None))
        .collect();
    let mut left = MAX_BYTES;
    for side in touched.iter().filter_map(|entry| entry.before.as_ref()) {
        let contents = git.blob(side)?;
        let Some(remaining) = left.checked_sub(contents.len()) else {
            return Ok(None);
        };
        left = remaining;
        files.insert(side.file.clone(), Some(contents));
    }
    Ok(Some(files))
}

fn changed_cargo_layout(entry: &Touched) -> bool {
    let before = entry.before.as_ref().map(|side| &side.file);
    let after = entry.after.as_ref().map(|side| &side.file);
    before.into_iter().chain(after).any(|file| {
        let path = Path::new(file.as_str());
        let manifest = matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some("Cargo.toml" | "Cargo.lock")
        ) || path.components().any(|part| part.as_os_str() == ".cargo");
        manifest || (before != after && automatic_target(path))
    })
}

fn automatic_target(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "rs")
        && (path.ends_with("src/lib.rs")
            || path.ends_with("src/main.rs")
            || path.ends_with("build.rs")
            || path.ancestors().any(|folder| {
                folder.ends_with("src/bin")
                    || matches!(
                        folder.file_name().and_then(|part| part.to_str()),
                        Some("tests" | "examples" | "benches")
                    )
            }))
}

fn gap(file: &WorkspacePath, reason: &str) -> Gap {
    crate::answer::no_verdict(file.clone(), Vec::new(), reason.to_owned())
}
