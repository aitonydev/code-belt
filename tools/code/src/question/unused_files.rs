//! File facts share the declaration question's scope, sources and final snapshot.

use std::collections::BTreeSet;

use code_contract::{EvidenceSource, Gap, Limit, Origin, Provider, UnusedFile, WorkspacePath};

use crate::provider::Language;
use crate::{Code, format_edges, graph, workspace};

use super::Ending;
use super::ending::Attempt;
use super::judge::Judging;
use super::snapshot::combine;
use super::unused::DeclarationQuestion;

#[cfg(test)]
#[path = "../../tests/process/internal/unused_saves.rs"]
mod process;

impl Code {
    pub(super) fn judge_unused(
        &self,
        scope: Option<&WorkspacePath>,
        attempt: Attempt,
        stop: &dyn Fn() -> bool,
    ) -> Result<(workspace::Sources, Judging), Ending> {
        let root = self.workspace();
        let view = workspace::View::new(root.to_owned());
        let captured = view.capture(stop)?.is_some();
        let (files, mut judging) = self.judge_declarations(
            &view,
            scope,
            DeclarationQuestion::Unused,
            stop,
            view.sources(scope, stop)?,
        )?;
        judging.qualify(self, stop)?;
        // Only the module graph places a file: TypeScript and Rust.
        let (placed, outside): (Vec<_>, Vec<_>) = files
            .iter()
            .partition(|(_, (language, _))| matches!(language, Language::TypeScript | Language::Rust));
        if !outside.is_empty() {
            judging.limits.push(Limit::FileOutsideTheModuleGraph);
        }
        if !placed.is_empty() {
            judging.file_facts(&view, &placed, stop)?;
        }
        if !captured && let Some(file) = files.keys().next() {
            judging.gaps.push(crate::answer::no_verdict(
                file.clone(),
                Vec::new(),
                "the complete workspace input inventory could not be verified".to_owned(),
            ));
        }
        judging.finish(view, scope, attempt, stop)?;
        Ok((files, judging))
    }
}

impl Judging {
    fn finish(
        &mut self,
        view: workspace::View,
        scope: Option<&WorkspacePath>,
        attempt: Attempt,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        view.observe(std::mem::take(&mut self.read).into())?;
        if let (Attempt::Last, Some(scope)) = (attempt, scope) {
            (self.snapshot, self.changed) = view.close_scope(scope, stop)?;
        } else {
            self.snapshot = view.close(stop)?.snapshot;
        }
        Ok(())
    }

    fn file_facts(
        &mut self,
        view: &workspace::View,
        files: &[(&WorkspacePath, &(Language, String))],
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let root = view.root();
        let native = NativeFiles::read(view, stop)?;
        combine(&mut self.read, native.read)?;
        let mut used = native.used;
        used.extend(
            self.frameworks
                .uses_where(|_| true)
                .into_iter()
                .map(|entry| entry.file),
        );
        let without_use: Vec<_> = files
            .iter()
            .filter(|(file, _)| !used.contains(*file))
            .collect();
        // A gap can hide a use, and a file that has one needs no other. A file without one is in
        // doubt only by the gaps that could name it.
        let gaps: Vec<Gap> = native
            .gaps
            .into_iter()
            .chain(self.convention_gaps.iter().cloned())
            .collect();
        let origin = Origin {
            source: EvidenceSource::ModuleGraph,
            program: Provider { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() },
        };
        for &(file, (language, _)) in without_use {
            Ending::check_stop(stop)?;
            let qualification = if *language == Language::TypeScript {
                let owner = crate::conventions::dead_code::owner_of(root, file);
                self.second
                    .get_or_init(|| crate::conventions::dead_code::read_second(root, stop, true))
                    .qualify_file(file, &origin, owner.as_ref())
            } else {
                crate::answer::Qualification::default()
            };
            let naming = graph::Naming::new(root, file, stop);
            let doubts: Vec<&Gap> = gaps.iter().filter(|gap| naming.may_name(gap)).collect();
            self.unused_files.extend(
                (doubts.is_empty() && qualification.gaps.is_empty())
                    .then(|| UnusedFile { file: file.clone(), origin: origin.clone() }),
            );
            self.gaps.extend(doubts.into_iter().cloned());
            self.gaps.extend(qualification.gaps);
            self.limits.extend(qualification.limits);
        }
        Ok(())
    }
}

struct NativeFiles {
    used: BTreeSet<WorkspacePath>,
    read: workspace::Digests,
    gaps: Vec<Gap>,
}

impl NativeFiles {
    fn read(view: &workspace::View, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let root = view.root();
        let (sources, gaps) = view.sources(None, stop)?;
        let graph = graph::module_edges(root, &sources, gaps, stop)?;
        let documents = format_edges::used_files(root, stop)?;
        let used = graph
            .edges
            .into_iter()
            .filter(|edge| edge.from.file() != &edge.to)
            .map(|edge| edge.to)
            .chain(graph.roots)
            .chain(graph.tests)
            .chain(documents.files)
            .collect();
        let mut read = graph.read;
        combine(&mut read, documents.read)?;
        let mut gaps = graph.gaps;
        gaps.extend(documents.gaps);
        Ok(Self { used, read, gaps })
    }
}
