//! Whole lists share a page and a line cursor. A folder can defer a group to a file call.

use std::num::NonZeroU32;

use code_contract::{Freshness, Gap, InlinedDeclaration, InlinedMeaning, Next, Outlined, Selector, Show, WorkspacePath};

use super::Meanings;

pub(in crate::question::show) struct Page {
    pub(in crate::question::show) declarations: Vec<InlinedDeclaration>,
    pub(in crate::question::show) next: Option<Next>,
    pub(in crate::question::show) spent: u32,
}

#[derive(Clone, Copy)]
pub(in crate::question::show) enum Budget {
    Unlimited,
    /// A file continuation always returns at least one whole source line of meaning.
    File(u32),
    /// A folder already shows its outline and may defer all of its meaning to a file call.
    Folder(u32),
}

impl Budget {
    const fn fits(self, total: u32, first: bool) -> bool {
        match self {
            Self::Unlimited => true,
            Self::File(limit) => first || total <= limit,
            Self::Folder(limit) => total <= limit,
        }
    }
}

impl Meanings<'_> {
    pub(in crate::question::show) fn page(
        &mut self,
        file: &WorkspacePath,
        outline: &[Outlined],
        request: &Show,
        budget: Budget,
        gaps: &mut Vec<Gap>,
    ) -> Page {
        let mut page = Page { declarations: Vec::new(), next: None, spent: 0 };
        let lines = outline.chunk_by(|a, b| a.declaration.lines.first == b.declaration.lines.first);
        for line in lines.filter(|line| {
            request.after_line.is_none_or(|after| {
                line.first()
                    .is_some_and(|first| first.declaration.lines.first > after)
            })
        }) {
            let entries = self.line(file, line, gaps);
            let total = if matches!(budget, Budget::Unlimited) {
                0
            } else {
                entries
                    .iter()
                    .fold(page.spent, |spent, entry| spent.saturating_add(cost(entry)))
            };
            if !budget.fits(total, page.declarations.is_empty()) {
                let after = page
                    .declarations
                    .last()
                    .map(|entry| entry.declaration.lines.first);
                page.next = Some(rest(file, request.budget, after));
                break;
            }
            page.spent = total;
            page.declarations.extend(entries);
        }
        page
    }
}

/// The width that a place takes in the text: its line, its column and its role, as a fixed measure.
const PLACE_WORDS: usize = 16;

/// The characters that one declaration prints of its inlined meaning, by measure: its name, its
/// signature, and each place and implementation with the file that holds it.
fn cost(entry: &InlinedDeclaration) -> u32 {
    let text = entry.name.parts().last().map_or(0, String::len) + entry.declaration.signature.as_str().len();
    u32::try_from(text)
        .unwrap_or(u32::MAX)
        .saturating_add(list_cost(&entry.meaning))
}

fn list_cost(meaning: &InlinedMeaning) -> u32 {
    let references = meaning
        .references
        .iter()
        .map(|reference| reference.span.file().as_str().len() + PLACE_WORDS);
    let implementations = meaning
        .implementations
        .iter()
        .map(|span| span.file().as_str().len());
    let changed = match &meaning.freshness {
        Freshness::Stale { changed, .. } => changed.as_slice(),
        _ => &[],
    };
    let inputs = changed.iter().map(|path| path.as_str().len());
    u32::try_from(
        references
            .chain(implementations)
            .chain(inputs)
            .sum::<usize>(),
    )
    .unwrap_or(u32::MAX)
}

/// The request that resumes a file answer after the declaration that starts on `after`.
fn rest(file: &WorkspacePath, budget: Option<NonZeroU32>, after_line: Option<NonZeroU32>) -> Next {
    Next::rest(Show {
        target: Selector::File { file: file.clone() },
        text: None,
        hierarchy: false,
        budget,
        after_line,
        after_file: None,
        continuation: None,
    })
}
