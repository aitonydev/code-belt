//! The outline of a folder: each source file of the folder in its ranking, with its top-level
//! declarations, under the budget. The ranking puts product files first, then the more declarations
//! a file has, then the path.

use std::cmp::Reverse;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    FileRole, FolderEntry, Freshness, Gap, Outlined, Refusal, Selector, Show, ShowAnswer, ShowOutcome, WorkspacePath,
};

use std::collections::BTreeMap;

use super::continuation::{bind, unreadable, validate};
use super::meaning::{Budget, Meanings};
use super::store::{fault_gap, open_page};
use crate::index::{self, Reader};
use crate::workspace;

/// The outline of the source files of `folder`, in ranking order and under the budget of `request`.
pub(crate) fn folder(home: Option<&Path>, root: &Path, request: &Show, folder: &WorkspacePath) -> Result<ShowOutcome, Refusal> {
    let (sources, read_gaps) = workspace::outline_sources(root, folder).map_err(|refusal| unreadable(request, refusal))?;
    let population = u32::try_from(sources.len()).unwrap_or(u32::MAX);
    let texts: BTreeMap<WorkspacePath, String> = sources
        .into_iter()
        .map(|(file, (_, text))| (file, text))
        .collect();
    let (mut reader, mut gaps) = open_page(home, root, request, folder, &texts);
    let mut meanings = Meanings::new(root, reader.as_mut());
    if request.continuation.is_some() {
        let snapshot = read_gaps
            .is_empty()
            .then(|| meanings.snapshot(&texts))
            .flatten();
        validate(request, snapshot.as_ref())?;
    }
    let mut entries: Vec<FolderEntry> = texts
        .iter()
        .map(|(file, text)| entry(file, text, meanings.reader.as_deref_mut(), &mut gaps))
        .collect();
    entries.sort_by_key(|entry| {
        (
            entry.role,
            Reverse(entry.declarations.len()),
            entry.file.clone(),
        )
    });
    let (mut kept, mut next) = under_budget(entries, request, folder, &mut meanings, &mut gaps);
    if next.is_some() || kept.iter().any(|entry| entry.next.is_some()) {
        let snapshot = read_gaps
            .is_empty()
            .then(|| meanings.snapshot(&texts))
            .flatten();
        bind(&mut next, snapshot.as_ref(), folder, &mut gaps);
        for entry in &mut kept {
            bind(&mut entry.next, snapshot.as_ref(), &entry.file, &mut gaps);
        }
    }
    gaps.extend(meanings.unverified(folder));
    let answer = ShowAnswer::Folder { folder: folder.clone(), entries: kept, next };
    let all: Vec<Gap> = read_gaps.into_iter().chain(gaps).collect();
    Ok(Outcome::settle(answer, population, all))
}

/// One source file: its declarations from the index when its digest still matches, else from its
/// text now. A file that no parser reads has no declarations, and its freshness says pending.
fn entry(file: &WorkspacePath, text: &str, reader: Option<&mut Reader>, gaps: &mut Vec<Gap>) -> FolderEntry {
    let digest = index::digest(text);
    let indexed = reader.and_then(|reader| {
        reader.file(file).unwrap_or_else(|fault| {
            gaps.push(fault_gap(file, &fault));
            None
        })
    });
    let fresh = indexed
        .filter(|row| row.digest == digest)
        .and_then(|row| row.outline);
    let (freshness, declarations) = match fresh {
        Some(outline) => (Freshness::Fresh { snapshot: digest }, outline.declarations),
        None => match index::outline_of(file, text) {
            Ok(outline) => (Freshness::Live {}, outline.declarations),
            Err(gap) => {
                gaps.push(gap);
                (Freshness::Pending {}, Vec::new())
            }
        },
    };
    FolderEntry { file: file.clone(), role: FileRole::of(file), freshness, declarations, meaning: vec![], next: None }
}

/// The entries after the one named by `after_file`, kept while they fit the budget. The first
/// entry is always kept, so that a continued answer makes progress.
fn under_budget(
    entries: Vec<FolderEntry>,
    request: &Show,
    folder: &WorkspacePath,
    meanings: &mut Meanings<'_>,
    gaps: &mut Vec<Gap>,
) -> (Vec<FolderEntry>, Option<code_contract::Next>) {
    let budget = request.budget.map(std::num::NonZeroU32::get);
    let skip = request
        .after_file
        .as_ref()
        .and_then(|after| entries.iter().position(|entry| &entry.file == after))
        .map_or(0, |position| position + 1);
    let mut kept: Vec<FolderEntry> = Vec::new();
    let mut spent = 0u32;
    for mut entry in entries.into_iter().skip(skip) {
        let cost = budget.map_or(0, |_| u32::try_from(entry_cost(&entry)).unwrap_or(u32::MAX));
        if let Some(last) = kept.last()
            && budget.is_some_and(|limit| spent.saturating_add(cost) > limit)
        {
            let rest = Show {
                target: Selector::Folder { folder: folder.clone() },
                text: None,
                hierarchy: false,
                budget: request.budget,
                after_line: None,
                after_file: Some(last.file.clone()),
                continuation: None,
            };
            return (kept, Some(code_contract::Next::rest(rest)));
        }
        spent = spent.saturating_add(cost);
        let meaning = meanings.page(
            &entry.file,
            &entry.declarations,
            request,
            budget
                .filter(|_| super::directory::has_outline(&entry.file))
                .map_or(Budget::Unlimited, |limit| {
                    Budget::Folder(limit.saturating_sub(spent))
                }),
            gaps,
        );
        spent = spent.saturating_add(meaning.spent);
        entry.meaning = meaning.declarations;
        entry.next = meaning.next;
        kept.push(entry);
    }
    (kept, None)
}

/// The characters that one entry prints: each name and each signature, with its members.
fn entry_cost(entry: &FolderEntry) -> usize {
    entry.file.as_str().len() + entry.declarations.iter().map(outlined_cost).sum::<usize>()
}

fn outlined_cost(outlined: &Outlined) -> usize {
    let own = outlined.name.parts().iter().map(String::len).sum::<usize>() + outlined.declaration.signature.as_str().len();
    own + outlined.members.iter().map(outlined_cost).sum::<usize>()
}
