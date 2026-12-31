//! The files of a corpus, read on every processor.

use std::path::Path;

use code_contract::{Gap, Refusal};
use ignore::DirEntry;
use rayon::prelude::*;

use super::{Source, View};
use crate::provider::Language;

use super::super::gap::not_walked;
use super::super::link::Link;
use super::super::text::may_export_all;
use super::super::walk::Entry;
use super::super::walk::named;
use super::{Held, Kind};

mod ignored;

/// What one entry of the walk is to the corpus.
enum Seen {
    Nothing,
    Held(Held),
    Gap(Gap),
}

/// The files of the language and the gaps of the walk. It refuses when the workspace itself
/// cannot be walked.
pub(super) fn files(view: &View, language: Language, entries: &[Entry]) -> Result<(Vec<Held>, Vec<Gap>), Refusal> {
    let seen: Vec<_> = entries
        .par_iter()
        .map(|entry| see(view, language, entry))
        .collect();
    let (mut held, mut gaps) = (Vec::new(), Vec::new());
    for seen in seen {
        match seen? {
            Seen::Held(file) => held.push(file),
            Seen::Gap(gap) => gaps.push(gap),
            Seen::Nothing => {}
        }
    }
    Ok((ignored::with_ignored(view, language, held), gaps))
}

fn see(view: &View, language: Language, entry: &Result<DirEntry, ignore::Error>) -> Result<Seen, Refusal> {
    let root = view.root();
    let entry = match entry {
        Ok(entry) => entry,
        Err(error) => return not_walked(root, language, error).map(Seen::Gap),
    };
    Link::for_entry(root, language, entry).and_then(|link| match link {
        Link::Source => see_source(view, entry.path()),
        Link::Gap(gap) => Ok(Seen::Gap(gap)),
        Link::Unread => see_unread(root, entry.path()),
        Link::Nothing => Ok(Seen::Nothing),
    })
}

fn see_source(view: &View, path: &Path) -> Result<Seen, Refusal> {
    let file = named(view.root(), path)?;
    Ok(match view.read(&file) {
        Ok(source) => Seen::Held(Held {
            at: path.to_path_buf(),
            kind: Kind::Source { exports_all: may_export_all(&source.text) },
            source,
        }),
        Err(reason) => Seen::Gap(Gap::UnreadableFile { file, reason }),
    })
}

/// A file with a NUL byte is not text, so it holds no reference.
fn see_unread(root: &Path, path: &Path) -> Result<Seen, Refusal> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Ok(Seen::Gap(Gap::UnreadableFile {
                file: named(root, path)?,
                reason: error.to_string(),
            }));
        }
    };
    if bytes.contains(&0) {
        return Ok(Seen::Nothing);
    }
    Ok(Seen::Held(Held {
        at: path.to_path_buf(),
        source: std::sync::Arc::new(Source::new(String::from_utf8_lossy(&bytes).into_owned())),
        kind: Kind::Unread { digest: blake3::hash(&bytes) },
    }))
}
