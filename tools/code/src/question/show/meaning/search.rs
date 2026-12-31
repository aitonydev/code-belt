//! Optional indexed meaning on an unambiguous result of name search.

use std::path::Path;

use code_contract::{Found, Gap};

use super::super::store::open;
use super::Meanings;
use crate::question::Ending;

pub(in crate::question) fn include_in_find(
    home: Option<&Path>,
    root: &Path,
    found: &mut [Found],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Gap>, Ending> {
    let Some((home, first)) = home.zip(found.first()) else {
        return Ok(Vec::new());
    };
    let scope = first.declaration.span.file().clone();
    let (mut reader, mut gaps) = open(Some(home), root, &scope);
    let mut meanings = Meanings::new(root, reader.as_mut());
    for group in found.chunk_by_mut(|a, b| a.declaration.span.file() == b.declaration.span.file()) {
        Ending::check_stop(stop)?;
        let mut top_level = group
            .iter_mut()
            .filter(|entry| entry.name.parts().len() == 1);
        if let (Some(entry), None) = (top_level.next(), top_level.next()) {
            attach(entry, &mut meanings, &mut gaps);
        }
    }
    gaps.extend(meanings.unverified(&scope));
    Ok(gaps)
}

fn attach(entry: &mut Found, meanings: &mut Meanings<'_>, gaps: &mut Vec<Gap>) {
    let [name] = entry.name.parts() else { return };
    let file = entry.declaration.span.file();
    let meaning = meanings.lookup(file, name, gaps);
    if meaning.origin.is_some() {
        entry.meaning = Some(Box::new(meaning));
    }
}
