//! The outline of a snippet as `show` gives it: each declaration with its lines, and a gap for each
//! part of the text that the syntax layer does not read. A snippet has no file, so its lines are
//! counted in its own text.

use std::ops::Range;

use code_contract::{Gap, LanguageName, SnippetDeclaration, SnippetOutline, SymbolName};

use super::declaration::signature;
use super::text::{line_starts, lines_within};
use crate::syntax::embedded::Reading;
use crate::syntax::outline::{Item, Outline};

/// The outline of a snippet in `language`, with the gaps of its text. `Err` names what the contract
/// cannot hold, for a declaration head.
pub(crate) fn snippet_outline(
    language: LanguageName,
    text: &str,
    outline: &Outline,
) -> Result<(SnippetOutline, Vec<Gap>), String> {
    let mut reader = Reader { language, starts: line_starts(text), gaps: Vec::new() };
    let declarations = reader.declarations(&outline.items)?;
    outline
        .unread
        .iter()
        .for_each(|part| reader.gap(part.at.clone(), part.reason.clone()));
    for region in &outline.regions {
        match &region.reading {
            Reading::Unread { reason } => reader.gap(region.at.clone(), reason.clone()),
            Reading::Read { unread, .. } => unread.iter().for_each(|construct| {
                reader.gap(construct.at.clone(), construct.reason.clone());
            }),
        }
    }
    let answer = SnippetOutline { language, declarations };
    Ok((answer, reader.gaps))
}

struct Reader {
    language: LanguageName,
    starts: Vec<usize>,
    gaps: Vec<Gap>,
}

impl Reader {
    fn declarations(&mut self, items: &[Item]) -> Result<Vec<SnippetDeclaration>, String> {
        let mut found = Vec::new();
        for item in items {
            let lines = lines_within(&self.starts, item.node);
            let Ok(name) = SymbolName::new(vec![item.name.clone()]) else {
                self.gaps
                    .push(Gap::SnippetNotRead { lines, reason: "a declaration has a name that show cannot give".to_owned() });
                continue;
            };
            found.push(SnippetDeclaration {
                name,
                kind: item.kind,
                exported: self.exported(item),
                signature: signature(&item.head)?,
                lines,
                members: self.declarations(&item.members)?,
                sources: item.sources.clone(),
            });
        }
        Ok(found)
    }

    /// Whether the language has an export that the outline reads. Only the script and Rust readers do.
    const fn exported(&self, item: &Item) -> Option<bool> {
        match self.language {
            LanguageName::TypeScript | LanguageName::JavaScript | LanguageName::Rust => Some(item.exported),
            _ => None,
        }
    }

    fn gap(&mut self, bytes: Range<usize>, reason: String) {
        let lines = lines_within(&self.starts, (bytes.start, bytes.end));
        self.gaps.push(Gap::SnippetNotRead { lines, reason });
    }
}
