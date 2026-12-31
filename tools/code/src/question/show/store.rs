//! Opens and refreshes the derived store used by file and folder answers.

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{EvidenceSource, Gap, Show, WorkspacePath};

use crate::index::{self, IndexFault, Reader, Writer};

/// Reads the same generation for validation and rendering. A resume never refreshes the store.
pub(super) fn open_page(
    home: Option<&Path>,
    root: &Path,
    request: &Show,
    scope: &WorkspacePath,
    texts: &BTreeMap<WorkspacePath, String>,
) -> (Option<Reader>, Vec<Gap>) {
    let mut gaps = if request.continuation.is_none() {
        record(home, root, scope, texts)
    } else {
        Vec::new()
    };
    let (reader, opened) = open(home, root, scope);
    gaps.extend(opened);
    (reader, gaps)
}

pub(super) fn open(home: Option<&Path>, root: &Path, file: &WorkspacePath) -> (Option<Reader>, Vec<Gap>) {
    let Some(home) = home else {
        return (
            None,
            vec![unavailable(
                file,
                "no cache folder outside this workspace is available",
            )],
        );
    };
    let database = index::database_for(home, root);
    let Some(root_text) = root.to_str() else {
        return (
            None,
            vec![unavailable(file, "the workspace path is not UTF-8")],
        );
    };
    match Reader::open(&database, root_text) {
        Ok(reader) => (reader, Vec::new()),
        Err(fault) => (None, vec![fault_gap(file, &fault)]),
    }
}

pub(super) fn unavailable(file: &WorkspacePath, reason: &str) -> Gap {
    Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::Index,
        program: format!("the index of {file}: {reason}"),
        install: "the index is written again by the next refresh of the workspace".to_owned(),
    }
}

pub(super) fn fault_gap(file: &WorkspacePath, fault: &IndexFault) -> Gap {
    unavailable(file, &fault.to_string())
}

/// Refreshes file facts. If another writer holds the index, the caller can read the files live.
pub(super) fn record(
    home: Option<&Path>,
    root: &Path,
    scope: &WorkspacePath,
    sources: &BTreeMap<WorkspacePath, String>,
) -> Vec<Gap> {
    let Some(home) = home.filter(|_| root.to_str().is_some()) else {
        return Vec::new();
    };
    let fault = match Writer::of_workspace(home, root) {
        Ok(mut writer) => writer.refresh_scope(Some(scope), sources).err(),
        Err(IndexFault::Busy) => None,
        Err(fault) => Some(fault),
    };
    fault.iter().map(|fault| fault_gap(scope, fault)).collect()
}
