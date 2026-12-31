//! The gaps that the SQL templates of a file give to its outline. `show` reads a template in part,
//! and each part it does not read is a gap of the answer.

use code_contract::{Gap, WorkspacePath};

use crate::{shown, syntax};

/// One gap for each template of the file that is not read, and for each construct of a read
/// template that is not. An answer with a gap is incomplete, so it never looks empty.
pub(super) fn embedded_gaps(file: &WorkspacePath, text: &str, regions: &[syntax::embedded::Region]) -> Vec<Gap> {
    let lines = shown::Text::new(file, text);
    let gap = |at: usize, reason: String| {
        crate::answer::no_verdict(
            file.clone(),
            lines.position(at).ok().into_iter().collect(),
            reason,
        )
    };
    regions
        .iter()
        .flat_map(|region| match &region.reading {
            syntax::embedded::Reading::Unread { reason } => {
                vec![gap(region.at.start, reason.clone())]
            }
            syntax::embedded::Reading::Read { unread, .. } => unread
                .iter()
                .map(|construct| gap(construct.at.start, construct.reason.clone()))
                .collect(),
        })
        .collect()
}
