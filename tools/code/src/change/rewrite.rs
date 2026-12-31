//! The edits of a rewrite: each match of a pattern becomes the template, with the text that the match
//! bound written in for each capture. Two matches may not overlap, and each rewritten file must keep
//! a valid syntax tree. A match that the template cannot be written for is a gap, and nothing is
//! written for it. Nothing here touches the disk; each file is read again, and must still hold the
//! bytes that the search read.

use std::collections::BTreeMap;

use code_contract::{ChangeRefusal, Edit, Gap, LanguageName, Refusal, RewriteRule, WorkspacePath};

use super::refused;
use super::splice::splice;
use crate::pattern::{self, AdmittedCapture, AdmittedMatch, AdmittedMatches};

/// The edits of one rewrite: the edits in document order, the digest of each file that an edit
/// rewrites as the search read it, and the gap of each match that was left unwritten.
pub(crate) struct Rewrite {
    pub(crate) edits: Vec<Edit>,
    pub(crate) digests: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(crate) gaps: Vec<Gap>,
}

/// Plans the rewrite of the matches of `admitted`, which a search of `language` found, by `template`.
/// `read` gives the text of a file as it is now. A refusal is returned before any edit is made, so no
/// file is written by it.
pub(crate) fn plan_rewrite(
    language: LanguageName,
    admitted: &AdmittedMatches,
    template: &RewriteRule,
    read: impl Fn(&WorkspacePath) -> Result<String, Refusal>,
) -> Result<Rewrite, Refusal> {
    refuse_overlaps(admitted.matches())?;
    let (by_file, gaps) = edits_by_file(admitted.matches(), template);
    let mut digests = BTreeMap::new();
    let rewritten = admitted
        .files()
        .filter_map(|(file, digest)| Some((file, digest, by_file.get(file)?)));
    for (file, digest, edits) in rewritten {
        let text = read(file)?;
        if blake3::hash(text.as_bytes()) != *digest {
            return Err(Refusal::SnapshotChanged { file: file.clone() });
        }
        let after = splice(&text, file, edits)?;
        if !pattern::parses_cleanly(language, file, &text, &after) {
            return Err(refused(ChangeRefusal::RewrittenNotParsed {
                file: file.clone(),
            }));
        }
        digests.insert(file.clone(), *digest);
    }
    let edits = by_file.into_values().flatten().collect();
    Ok(Rewrite { edits, digests, gaps })
}

/// Refuses two matches that share a byte. The matches come in document order, so each overlap is
/// between two matches that follow each other in a file.
fn refuse_overlaps(matches: &[AdmittedMatch]) -> Result<(), Refusal> {
    for pair in matches.windows(2) {
        let [first, second] = pair else {
            continue;
        };
        if first.span().file() == second.span().file() && second.bytes().start < first.bytes().end {
            return Err(refused(ChangeRefusal::RewriteOverlap {
                first: first.span().clone(),
                second: second.span().clone(),
            }));
        }
    }
    Ok(())
}

/// The edit of each match, grouped by its file, and the gap of each match that the template cannot be
/// written for: a capture the match did not bind.
pub(super) fn edits_by_file(
    matches: &[AdmittedMatch],
    template: &RewriteRule,
) -> (BTreeMap<WorkspacePath, Vec<Edit>>, Vec<Gap>) {
    let mut by_file: BTreeMap<WorkspacePath, Vec<Edit>> = BTreeMap::new();
    let mut gaps = Vec::new();
    for found in matches {
        match expand(found, template) {
            Ok(new_text) if new_text == found.text() => {}
            Ok(new_text) => by_file
                .entry(found.span().file().clone())
                .or_default()
                .push(Edit { span: found.span().clone().into(), new_text }),
            Err(reason) => gaps.push(crate::answer::no_verdict(
                found.span().file().clone(),
                vec![found.span().start()],
                reason,
            )),
        }
    }
    (by_file, gaps)
}

/// A structural match may extend beyond the part that a replacement describes.
fn expand(found: &AdmittedMatch, template: &RewriteRule) -> Result<String, String> {
    if found.unmatched_ruby_block() {
        return Err(
            "the pattern did not match this Ruby call's block; include the block in the pattern before rewriting the call"
                .to_owned(),
        );
    }
    let bound = |name: &str| {
        found
            .captures()
            .iter()
            .find(|capture| capture.name().as_str() == name)
            .map(AdmittedCapture::text)
    };
    template
        .expand(bound)
        .map_err(|name| format!("${name} is not bound by this match, so it is not rewritten"))
}
