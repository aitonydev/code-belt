//! A cursor identifies one committed generation and the source inputs of the page.

use std::collections::BTreeMap;

use code_contract::{Gap, Next, Refusal, Show, WorkspacePath};

use super::store::unavailable;
use crate::index::{Digests, Reader};
use crate::workspace;

pub(super) struct Snapshot {
    generation: blake3::Hash,
    source: String,
}

impl Snapshot {
    pub(super) fn new(reader: &Reader, current: &Digests, texts: &BTreeMap<WorkspacePath, String>) -> Option<Self> {
        // The outline may have been parsed from text read before the inventory was captured.
        texts
            .iter()
            .all(|(file, text)| current.get(file) == Some(&blake3::hash(text.as_bytes())))
            .then(|| Self { generation: *reader.generation(), source: workspace::snapshot_name(current) })
    }

    fn token(&self, request: &Show) -> Option<String> {
        let encoded = serde_json::to_vec(&(
            "code-show-continuation/v1",
            self.generation.as_bytes(),
            &self.source,
            &request.target,
            request.after_line,
            &request.after_file,
        ))
        .ok()?;
        Some(blake3::hash(&encoded).to_hex().to_string())
    }
}

/// A generated cursor must identify its page. Bare cursors are caller-supplied live seeks.
pub(super) fn bind(next: &mut Option<Next>, snapshot: Option<&Snapshot>, scope: &WorkspacePath, gaps: &mut Vec<Gap>) {
    let Some(mut page) = next.take() else { return };
    if let Some(token) = snapshot.and_then(|snapshot| snapshot.token(&page.request)) {
        page.request.continuation = Some(token);
        *next = Some(page);
    } else {
        gaps.push(unavailable(
            scope,
            "the rest of the page has no verifiable continuation",
        ));
    }
}

/// A saved cursor cannot resume when the target it identified is no longer readable.
pub(super) fn unreadable(request: &Show, refusal: Refusal) -> Refusal {
    if request.continuation.is_some() {
        Refusal::StaleContinuation {}
    } else {
        refusal
    }
}

/// Tokens only bind a known snapshot. Callers can always request a new live outline.
pub(super) fn validate(request: &Show, snapshot: Option<&Snapshot>) -> Result<(), Refusal> {
    let Some(token) = request.continuation.as_deref() else {
        return Ok(());
    };
    if snapshot
        .and_then(|snapshot| snapshot.token(request))
        .as_deref()
        == Some(token)
    {
        Ok(())
    } else {
        Err(Refusal::StaleContinuation {})
    }
}
