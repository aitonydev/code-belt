//! The places of a Rust question in a Cargo workspace below the root's, such as `fuzz` or an example
//! with a lock of its own. The server of the root loads no such folder and resolves nothing there, so
//! each one that a question reaches gets a server. One server for all would hold a package twice, once
//! for each workspace that builds it, and its list of references would then leave some out.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use code_contract::{Refusal, WorkspacePath};

use super::ending::Ending;
use crate::answer::Said;
use crate::graph::own_cargo_workspace;
use crate::provider::{Evidence, Language, Question, Record};
use crate::{Code, Phases};

/// How many nested workspaces one question loads, each a server of its own. The one that holds the
/// target comes first. A repository that tests a tool on many small packages has hundreds.
const LOADED: usize = 4;

/// The files of a question in each nested workspace, by the folder of the workspace.
type Nested = BTreeMap<PathBuf, BTreeSet<WorkspacePath>>;

impl Code {
    /// Asks a server of the nested workspaces about the places there that `record` leaves open.
    pub(super) fn settle_nested(
        &self,
        question: Question<'_>,
        record: &mut Record,
        load_bound: Duration,
    ) -> Result<(), Ending> {
        let nested = self.nested_of(question, record);
        for (folder, files) in nested.iter().skip(LOADED) {
            let limit = format!(
                "one question loads at most {LOADED}; ask with --workspace {}",
                folder.display()
            );
            leave_open(record, folder, files, &limit);
        }
        for (folder, files) in nested.iter().take(LOADED) {
            match self.ask_nested(question, folder, files, load_bound) {
                Ok(answer) => record.take(answer, |file| {
                    files.contains(file) || !question.candidates.contains_key(file)
                }),
                Err(Ending::Cancelled) => return Err(Ending::Cancelled),
                Err(ending) => leave_open(record, folder, files, &why(&ending)),
            }
        }
        Ok(())
    }

    /// The nested workspaces with an open place, the one that holds the target first.
    fn nested_of(&self, question: Question<'_>, record: &Record) -> Vec<(PathBuf, BTreeSet<WorkspacePath>)> {
        // A `rust-project.json` names every crate itself.
        if self.rust_project.borrow().is_some() {
            return Vec::new();
        }
        let mut nested = Nested::new();
        for file in open_files(record) {
            if let Some(folder) = own_cargo_workspace(&self.workspace, &file, question.stop) {
                nested.entry(folder).or_default().insert(file);
            }
        }
        let mut nested: Vec<_> = nested.into_iter().collect();
        nested.sort_by_key(|(_, files)| !files.contains(question.target_file));
        nested
    }

    fn ask_nested(
        &self,
        question: Question<'_>,
        folder: &Path,
        files: &BTreeSet<WorkspacePath>,
        load_bound: Duration,
    ) -> Result<Record, Ending> {
        let candidates = question
            .candidates
            .iter()
            .filter(|(file, _)| files.contains(*file) || *file == question.target_file)
            .map(|(file, candidate)| (file.clone(), candidate.clone()))
            .collect();
        let question = Question { candidates: &candidates, ..question };
        self.ask_provider_of_nested(folder, load_bound, question.stop, |provider| {
            Ok(provider.ask(question, &mut Phases::host(), &mut Evidence::default())?)
        })
    }
}

/// The Rust files with a place in code that the server of the root defines nothing for.
fn open_files(record: &Record) -> Vec<WorkspacePath> {
    record
        .examined
        .iter()
        .filter(|(file, _)| Language::of(Path::new(file.as_str())) == Some(Language::Rust))
        .filter(|(_, sites)| sites.iter().any(is_open))
        .map(|(file, _)| file.clone())
        .collect()
}

const fn is_open(site: &crate::answer::Examined) -> bool {
    site.occurrence.is_code && matches!(&site.said, Said::Defined(definitions) if definitions.is_empty())
}

fn leave_open(record: &mut Record, folder: &Path, files: &BTreeSet<WorkspacePath>, why: &str) {
    for file in files {
        let sites = record.examined.get_mut(file).into_iter().flatten();
        for site in sites.filter(|site| is_open(site)) {
            site.said = Said::Failed(format!(
                "the Cargo workspace in {} is apart from that of the root and was not read: {why}",
                folder.display()
            ));
        }
    }
}

fn why(ending: &Ending) -> String {
    match ending {
        Ending::Refused(Refusal::ProviderFailed { detail, .. }) => detail.clone(),
        Ending::Unavailable(missing) => format!("{} is missing", missing.what),
        _ => "rust-analyzer did not answer".to_owned(),
    }
}
