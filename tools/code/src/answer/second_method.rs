//! The second method of `unused` and `can-delete`, as pure rules. `fallow dead-code` lists the files
//! and the exports that nothing uses, and `fallow list --entry-points` says why Fallow keeps a file.
//! `conventions::dead_code` runs Fallow and reads both; this module decides each gap and limit from
//! what was read.

mod keep;
mod owner;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{EvidenceSource, Gap, Limit, Origin, Position, Provider, WorkspacePath};

use crate::provider::Language;
use keep::Keep;
pub(crate) use owner::{Owner, owner};

/// The second method for one question.
#[derive(Default)]
pub(crate) enum Second {
    /// The question has no TypeScript declaration, so Fallow is not asked.
    #[default]
    NotAsked,
    /// Fallow's list of what is unused in the workspace, read once for the question.
    Report(DeadCode),
    /// Fallow gave no usable report, and these gaps say why.
    Unavailable(Vec<Gap>),
}

/// What the second method adds to one verdict: the gaps that make it incomplete, and the limits of
/// a verdict that stands.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Qualification {
    pub(crate) gaps: Vec<Gap>,
    pub(crate) limits: Vec<Limit>,
}

/// One declaration, with the complete verdict of the native method on it.
pub(crate) struct Verdict<'a> {
    pub file: &'a WorkspacePath,
    pub name: &'a str,
    /// The text of the line that declares the symbol.
    pub line: &'a str,
    /// Where the declaration starts, when the answer places it.
    pub at: Vec<Position>,
    pub native: &'a Provider,
    /// Whether the native answer says that nothing refers to the declaration. `None` when the
    /// native answer was refused, unavailable or cancelled, so there is no verdict to compare.
    pub unused: Option<bool>,
}

/// What Fallow lists as unused: its files, and its exports by the file and the name they are
/// exported under. It also holds each entry point that Fallow names, with the reason it keeps it.
pub(crate) struct DeadCode {
    pub(crate) files: BTreeSet<WorkspacePath>,
    pub(crate) exports: BTreeSet<(WorkspacePath, String)>,
    pub(crate) entries: BTreeMap<WorkspacePath, Entry>,
    /// The hidden folders that Fallow skipped.
    pub(crate) hidden: Vec<Hidden>,
    pub(crate) origin: Origin,
}

/// A folder that Fallow skipped, with the text of its files. A use there is one that Fallow did
/// not see, so a verdict whose name the folder spells keeps the folder's gap. `None` text: the
/// folder holds more than Code Belt reads, or a file that it could not read, and may spell any name.
pub(crate) struct Hidden {
    pub(crate) gap: Gap,
    pub(crate) text: Option<String>,
}

/// One entry point that Fallow names: the sources that claim it, and the package that owns it. `None`
/// owner: the nearest `package.json` could not be read.
pub(crate) struct Entry {
    pub(crate) sources: Vec<String>,
    pub(crate) owner: Option<Owner>,
}

impl Second {
    /// What the second method adds to the verdict on one file. Fallow reads only TypeScript.
    pub(crate) fn qualify_file(&self, file: &WorkspacePath, native: &Origin, owner: Option<&Owner>) -> Qualification {
        if Language::of(Path::new(file.as_str())) != Some(Language::TypeScript) {
            return Qualification::default();
        }
        match self {
            Self::Report(report) => {
                let stem = Path::new(file.as_str())
                    .file_stem()
                    .and_then(|stem| stem.to_str());
                let mut qualification = report.file_qualification(file, native, owner);
                qualification
                    .gaps
                    .extend(report.hidden_gaps(stem.unwrap_or_default()));
                qualification
            }
            Self::Unavailable(gaps) => Qualification { gaps: gaps.clone(), limits: Vec::new() },
            Self::NotAsked => Qualification::default(),
        }
    }

    /// What the second method adds to the verdict on one declaration. Fallow does not read a file of
    /// another language, so such a file has none. Only a declaration that nothing refers to can be
    /// deleted, so only that verdict needs Fallow's word.
    pub(crate) fn qualify(&self, verdict: &Verdict<'_>) -> Qualification {
        if Language::of(Path::new(verdict.file.as_str())) != Some(Language::TypeScript) {
            return Qualification::default();
        }
        match self {
            Self::Report(dead_code) => dead_code.qualify(verdict),
            Self::Unavailable(gaps) if verdict.unused == Some(true) => Qualification { gaps: gaps.clone(), limits: Vec::new() },
            Self::NotAsked | Self::Unavailable(_) => Qualification::default(),
        }
    }
}

impl DeadCode {
    fn file_qualification(&self, file: &WorkspacePath, native: &Origin, owner: Option<&Owner>) -> Qualification {
        if self
            .entries
            .get(file)
            .is_some_and(|entry| !keep::is_package_entry(&entry.sources))
        {
            return self.retained(file, Vec::new(), native.clone(), self.keep_of(file));
        }
        match owner {
            Some(Owner::Package { name, private, reach: Some(export) }) => {
                let keep = if *private {
                    Keep::Private(Limit::RetainedByPackageExports { package: name.clone(), export: export.clone() })
                } else {
                    Keep::Publishable { package: name.clone(), export: export.clone() }
                };
                self.retained(file, Vec::new(), native.clone(), Some(keep))
            }
            None => Qualification {
                gaps: vec![crate::answer::no_verdict(
                    file.clone(),
                    Vec::new(),
                    "the owning package manifest could not be read".to_owned(),
                )],
                limits: Vec::new(),
            },
            _ if self.files.contains(file) => Qualification::default(),
            _ => self.retained(file, Vec::new(), native.clone(), self.keep_of(file)),
        }
    }

    /// The second method's word on one verdict. A declaration that the native method finds unused and
    /// Fallow does not list is kept by an entry point. When the entry is a package's own (its export
    /// map, its main, or the default index) and the package is private or unowned, the native verdict
    /// stands, with the limit that names the reason. A package that may be published makes the answer
    /// incomplete. Any other reason is a disagreement.
    /// A hidden folder that Fallow skipped stands as a gap of an unused verdict whose name it spells.
    fn qualify(&self, verdict: &Verdict<'_>) -> Qualification {
        let mut qualification = if self.unlisted(verdict) {
            self.retained(
                verdict.file,
                verdict.at.clone(),
                Origin { source: EvidenceSource::LanguageProvider, program: verdict.native.clone() },
                self.keep_of(verdict.file),
            )
        } else {
            Qualification::default()
        };
        if verdict.unused == Some(true) {
            qualification.gaps.extend(self.hidden_gaps(verdict.name));
        }
        qualification
    }

    /// The gaps of the hidden folders that spell `name`. An empty name is spelled everywhere.
    fn hidden_gaps(&self, name: &str) -> Vec<Gap> {
        self.hidden
            .iter()
            .filter(|hidden| {
                hidden
                    .text
                    .as_deref()
                    .is_none_or(|text| text.contains(name))
            })
            .map(|hidden| hidden.gap.clone())
            .collect()
    }

    fn retained(&self, file: &WorkspacePath, at: Vec<Position>, first: Origin, keep: Option<Keep>) -> Qualification {
        match keep {
            Some(Keep::Private(limit)) => Qualification { gaps: Vec::new(), limits: vec![limit] },
            Some(Keep::Publishable { package, export }) => Qualification {
                gaps: vec![Gap::PublicPackageExport { file: file.clone(), at, package, export }],
                limits: Vec::new(),
            },
            None => Qualification {
                gaps: vec![Gap::SourcesDisagree {
                    file: file.clone(),
                    at,
                    first: Box::new(first),
                    second: Box::new(self.origin.clone()),
                }],
                limits: Vec::new(),
            },
        }
    }

    /// Whether something that runs the file keeps it, and no export of its package does.
    fn runs(&self, file: &WorkspacePath) -> bool {
        self.entries
            .get(file)
            .is_some_and(|entry| keep::is_only_run(&entry.sources))
    }

    /// Whether a declaration that the native method finds unused is missing from Fallow's list.
    /// Fallow lists the exports that nothing imports and the files that nothing imports. It is
    /// silent on a local declaration, and a declaration that the native method finds used is not
    /// deletable already, so only an export that the native method finds unused can disagree.
    /// It is silent on every export of a file that a framework runs, and a type is gone by then, so
    /// that silence says nothing about a type.
    fn unlisted(&self, verdict: &Verdict<'_>) -> bool {
        verdict.unused == Some(true)
            && is_exported(verdict.line)
            && !(is_type(verdict) && self.runs(verdict.file))
            && !(self.files.contains(verdict.file)
                || self
                    .exports
                    .contains(&(verdict.file.clone(), export_name(verdict))))
    }
}

/// Whether the line declares a type. A declaration file is all types, so it is never one that runs.
fn is_type(verdict: &Verdict<'_>) -> bool {
    let declared = verdict.line.trim_start();
    !verdict.file.as_str().contains(".d.")
        && ["export type ", "export interface "]
            .iter()
            .any(|head| declared.starts_with(head))
}

/// The name that Fallow lists a declaration under: `default` for a default export.
fn export_name(verdict: &Verdict<'_>) -> String {
    if verdict.line.trim_start().starts_with("export default") {
        "default".to_owned()
    } else {
        verdict.name.to_owned()
    }
}

fn is_exported(line: &str) -> bool {
    line.trim_start().starts_with("export ")
}
