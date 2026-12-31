//! The rows of the index, as the program holds them. A row is read back with the digest and the
//! snapshot it was written with, so that a reader can label it fresh, stale or pending.

#[cfg(test)]
use code_contract::{EvidenceSource, Provider};
use code_contract::{FileOutline, InlinedReference, Origin, Span, WorkspacePath};
use serde::{Deserialize, Serialize};

#[cfg(test)]
use super::facts::snapshot_of;

/// One file: its digest, and its outline when the file parsed. `None`: the file is indexed and
/// holds no outline, as a file that no parser reads.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct FileRow {
    pub(crate) path: WorkspacePath,
    pub(crate) digest: String,
    pub(crate) outline: Option<FileOutline>,
}

/// One file that a semantic fact rests on, with the digest it had when the fact was written.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Basis {
    pub(crate) file: WorkspacePath,
    pub(crate) digest: String,
}

/// What a provider says about one declaration: the places that refer to it and the places of the
/// declarations that implement it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Meaning {
    pub(crate) references: Vec<InlinedReference>,
    pub(crate) implementations: Vec<Span>,
}

/// One semantic fact, keyed by its declaration: the snapshot it was written at, the files it rests
/// on, the program that said it, and what it says.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct MeaningRow {
    pub(crate) file: WorkspacePath,
    pub(crate) name: String,
    pub(crate) snapshot: String,
    pub(crate) basis: Vec<Basis>,
    pub(crate) origin: Origin,
    pub(crate) meaning: Meaning,
}

/// The row of a semantic fact of `file` under `name`, which rests on `basis`, with no references and
/// no implementations, as a language provider would write it in a test.
#[cfg(test)]
pub(crate) fn meaning_row(file: &str, name: &str, basis: Vec<Basis>) -> MeaningRow {
    MeaningRow {
        file: WorkspacePath::parse(file).expect("a path inside the workspace"),
        name: name.to_owned(),
        snapshot: snapshot_of(&basis),
        basis,
        origin: Origin {
            source: EvidenceSource::LanguageProvider,
            program: Provider { name: "tsrs".to_owned(), version: "0.22.0".to_owned() },
        },
        meaning: Meaning { references: Vec::new(), implementations: Vec::new() },
    }
}
