//! The inlined meaning of the top-level declarations of a file, read from the index under a budget.
//! A declaration the index does not hold is pending, and its meaning is labelled so. Nothing here
//! gives a yes: `can-delete` asks the provider.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{
    FileOutline, Freshness, Gap, InlinedDeclaration, InlinedMeaning, Next, Outlined, Refusal, Show, WorkspacePath,
};

use super::continuation::{Snapshot, bind, validate};
use super::store::{fault_gap, open_page, unavailable};
use crate::index::{self, Digests, Reader};

mod page;
mod search;
pub(super) use page::Budget;
pub(in crate::question) use search::include_in_find;

/// The declarations of a file that fit the budget, the place where the rest resumes, and the gaps
/// that the index named.
pub(crate) struct Inlined {
    pub(crate) declarations: Vec<InlinedDeclaration>,
    pub(crate) next: Option<Next>,
    pub(crate) gaps: Vec<Gap>,
}

/// The meaning of each top-level declaration of `outline`, from the index of the workspace at
/// `root`, in source order. A page ends between lines because its continuation uses a line.
pub(crate) fn inline(
    home: Option<&Path>,
    root: &Path,
    request: &Show,
    file: &WorkspacePath,
    outline: &FileOutline,
    texts: &BTreeMap<WorkspacePath, String>,
) -> Result<Inlined, Refusal> {
    let (mut reader, mut gaps) = open_page(home, root, request, file, texts);
    let mut meanings = Meanings::new(root, reader.as_mut());
    if request.continuation.is_some() {
        validate(request, meanings.snapshot(texts).as_ref())?;
    }
    let mut page = meanings.page(
        file,
        &outline.declarations,
        request,
        request
            .budget
            .map_or(Budget::Unlimited, |limit| Budget::File(limit.get())),
        &mut gaps,
    );
    if page.next.is_some() {
        let snapshot = meanings.snapshot(texts);
        bind(&mut page.next, snapshot.as_ref(), file, &mut gaps);
    }
    gaps.extend(meanings.unverified(file));
    Ok(Inlined { declarations: page.declarations, next: page.next, gaps })
}

pub(super) struct Meanings<'a> {
    root: &'a Path,
    pub(super) reader: Option<&'a mut Reader>,
    current: OnceCell<Option<Digests>>,
}

impl<'a> Meanings<'a> {
    pub(super) const fn new(root: &'a Path, reader: Option<&'a mut Reader>) -> Self {
        Self { root, reader, current: OnceCell::new() }
    }

    pub(super) fn snapshot(&self, texts: &BTreeMap<WorkspacePath, String>) -> Option<Snapshot> {
        let reader = self.reader.as_deref()?;
        let current = self
            .current
            .get_or_init(|| index::capture(self.root, &|| false))
            .as_ref()?;
        Snapshot::new(reader, current, texts)
    }

    fn line(&mut self, file: &WorkspacePath, line: &[Outlined], gaps: &mut Vec<Gap>) -> Vec<InlinedDeclaration> {
        line.iter()
            .filter_map(|outlined| {
                let name = outlined.name.parts().last()?;
                let meaning = self.lookup(file, name, gaps);
                Some(InlinedDeclaration { name: outlined.name.clone(), declaration: outlined.declaration.clone(), meaning })
            })
            .collect()
    }

    fn lookup(&mut self, file: &WorkspacePath, name: &str, gaps: &mut Vec<Gap>) -> InlinedMeaning {
        meaning_of(
            self.reader.as_deref_mut(),
            self.root,
            file,
            name,
            &self.current,
            gaps,
        )
    }

    pub(super) fn unverified(&self, scope: &WorkspacePath) -> Option<Gap> {
        self.current.get().is_some_and(Option::is_none).then(|| {
            unavailable(
                scope,
                "the reference inputs could not be read within the index limits",
            )
        })
    }
}

/// The inlined meaning of declarations that the index does not hold yet: every one is pending.
pub(crate) fn pending(outline: &FileOutline) -> Vec<InlinedDeclaration> {
    outline
        .declarations
        .iter()
        .map(|outlined| InlinedDeclaration {
            name: outlined.name.clone(),
            declaration: outlined.declaration.clone(),
            meaning: pending_meaning(),
        })
        .collect()
}

fn meaning_of(
    reader: Option<&mut Reader>,
    root: &Path,
    file: &WorkspacePath,
    name: &str,
    current: &OnceCell<Option<Digests>>,
    gaps: &mut Vec<Gap>,
) -> InlinedMeaning {
    let Some(reader) = reader else {
        return pending_meaning();
    };
    match reader.meaning(file, name) {
        Ok(Some(row)) => {
            let Some(inputs) = current.get_or_init(|| index::capture(root, &|| false)) else {
                return pending_meaning();
            };
            InlinedMeaning {
                freshness: index::freshness(&row, inputs),
                references: row.meaning.references,
                implementations: row.meaning.implementations,
                origin: Some(row.origin),
            }
        }
        Ok(None) => pending_meaning(),
        Err(fault) => {
            gaps.push(fault_gap(file, &fault));
            pending_meaning()
        }
    }
}

const fn pending_meaning() -> InlinedMeaning {
    InlinedMeaning { freshness: Freshness::Pending {}, references: Vec::new(), implementations: Vec::new(), origin: None }
}
