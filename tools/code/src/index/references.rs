//! Stores one complete, unfiltered live reference answer as derived meaning.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{EvidenceSource, InlinedReference, Origin, Refs, RefsAnswer, RefsSymbolOutcome, WorkspacePath};

use super::Writer;
use super::rows::{Basis, Meaning, MeaningRow};
use crate::workspace;

pub(crate) struct ReferenceSnapshot<'a> {
    home: &'a Path,
    root: &'a Path,
    file: &'a WorkspacePath,
    name: &'a str,
}

impl<'a> ReferenceSnapshot<'a> {
    pub(crate) fn read(home: Option<&'a Path>, root: &'a Path, request: &'a Refs) -> Option<Self> {
        let home = home?;
        if request.depth.is_some() || request.usage.is_some() {
            return None;
        }
        let (file, name, line) = request.target.symbol().ok()?;
        let [name] = name.parts() else { return None };
        if line.is_some() {
            return None;
        }
        Some(Self { home, root, file, name })
    }

    pub(crate) fn keep(self, outcome: &RefsSymbolOutcome, seen: workspace::view::Seen) {
        let (Outcome::Answered { value, .. }, Some(read)) = (outcome, seen.basis) else {
            return;
        };
        if !read.contains_key(self.file) {
            return;
        }
        let paths = value
            .references
            .iter()
            .map(|reference| reference.span.file())
            .chain(
                value
                    .implementations
                    .iter()
                    .map(|declaration| declaration.span.file()),
            );
        if paths.into_iter().any(|path| !read.contains_key(path)) {
            return;
        }
        let snapshot = workspace::snapshot_name(&read);
        let Ok(mut writer) = Writer::of_workspace(self.home, self.root) else {
            return;
        };
        let row = MeaningRow {
            file: self.file.clone(),
            name: self.name.to_owned(),
            snapshot,
            basis: read
                .into_iter()
                .map(|(file, digest)| Basis { file, digest: digest.to_hex().to_string() })
                .collect(),
            origin: Origin { source: EvidenceSource::LanguageProvider, program: value.provider.clone() },
            meaning: meaning_of(value),
        };
        // A cache failure cannot change an already verified live answer.
        let _ = writer.record_meaning(&row);
    }
}

fn meaning_of(value: &RefsAnswer) -> Meaning {
    Meaning {
        references: value
            .references
            .iter()
            .map(|reference| InlinedReference {
                span: reference.span.clone(),
                role: reference.role,
                holder: reference.holder.as_ref().map(|holder| holder.name.clone()),
            })
            .collect(),
        implementations: value
            .implementations
            .iter()
            .map(|declaration| declaration.span.clone())
            .collect(),
    }
}
