//! The plan of a rename: the edits that the language server gives, each file they rest on with the
//! digest that was read, and the snapshot that names them.

use std::collections::BTreeMap;

use code_contract::{ChangeIntent, ChangePlan, Edit, PlannedFile, Provider, WorkspacePath};

use crate::provider::Replacement;
use crate::workspace::{self, Candidate};

/// The files that a rename edits, as they were read, each with its digest.
pub(crate) type Texts = BTreeMap<WorkspacePath, (String, blake3::Hash)>;

pub(crate) fn texts(
    candidates: BTreeMap<WorkspacePath, Candidate>,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
) -> Texts {
    candidates
        .into_iter()
        .filter(|(file, _)| edits.contains_key(file))
        .map(|(file, candidate)| (file, (candidate.text.to_string(), candidate.digest)))
        .collect()
}

pub(crate) fn texts_for_edits(
    root: &std::path::Path,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
) -> Result<Texts, code_contract::Refusal> {
    edits
        .keys()
        .map(|file| {
            let text = workspace::text(root, file)
                .map_err(|reason| code_contract::Refusal::TargetFileNotRead { file: file.clone(), reason })?;
            let digest = blake3::hash(text.as_bytes());
            Ok((file.clone(), (text, digest)))
        })
        .collect()
}

/// The plan of a rename, from the edits of the server, in the order of file and position. Every
/// file the edits touch is listed with the digest it was read with.
pub(crate) fn plan(
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    texts: &Texts,
    snapshot: String,
    provider: Provider,
    intent: ChangeIntent,
) -> ChangePlan {
    let mut planned: Vec<Edit> = edits
        .values()
        .flatten()
        .map(|replacement| Edit { span: replacement.span.clone(), new_text: replacement.new_text.clone() })
        .collect();
    planned.sort_by(|left, right| {
        left.span
            .file()
            .cmp(right.span.file())
            .then(left.span.start().cmp(&right.span.start()))
    });
    let files = texts
        .iter()
        .map(|(file, (_, digest))| PlannedFile { file: file.clone(), digest: digest.to_hex().to_string() })
        .collect();
    ChangePlan {
        rewrite_counts: Vec::new(),
        not_followed: Vec::new(),
        mentions: None,
        edits: planned,
        file_changes: Vec::new(),
        files,
        snapshot,
        provider,
        intent: Some(intent),
    }
}
