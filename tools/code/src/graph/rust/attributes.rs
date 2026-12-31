//! Scoped coverage of compiler registrations that are absent from text references.

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::path::Path;

use code_contract::{CompilerRegistration, EvidenceSource, Gap, Origin, Provider, WorkspacePath};

use super::cargo::{self, Package};
use crate::provider::Language;
use crate::question::{Ending, answer_failed};
use crate::shown::Text;
use crate::syntax::rust::edition::{self, RegistrationAttribute};
use crate::workspace::Digests;

#[derive(Default)]
pub(crate) struct AttributeCoverage {
    pub(crate) read: Digests,
    entries: Vec<AssociatedGap>,
    gaps: Vec<Gap>,
}

struct AssociatedGap {
    declaration: Range<usize>,
    gap: Gap,
    registration: Option<CompilerRegistration>,
}

impl AttributeCoverage {
    pub(crate) fn gaps_for(&self, declarations: impl IntoIterator<Item = usize>) -> Vec<Gap> {
        let mut seen = HashSet::new();
        self.gaps
            .iter()
            .cloned()
            .chain(self.selected(declarations).map(|entry| entry.gap.clone()))
            .filter(|gap| seen.insert(gap.clone()))
            .collect()
    }

    pub(crate) fn registrations_for(&self, declarations: impl IntoIterator<Item = usize>) -> Vec<CompilerRegistration> {
        self.selected(declarations)
            .filter_map(|entry| entry.registration.clone())
            .collect()
    }

    pub(crate) fn registrations(&self) -> impl Iterator<Item = CompilerRegistration> + '_ {
        self.entries
            .iter()
            .filter_map(|entry| entry.registration.clone())
    }

    fn selected(&self, declarations: impl IntoIterator<Item = usize>) -> impl Iterator<Item = &AssociatedGap> {
        let declarations: HashSet<_> = declarations.into_iter().collect();
        self.entries
            .iter()
            .filter(move |entry| declarations.contains(&entry.declaration.start))
    }
}

pub(crate) fn read(
    root: &Path,
    file: &WorkspacePath,
    text: &str,
    stop: &dyn Fn() -> bool,
) -> Result<AttributeCoverage, Ending> {
    if Language::of(Path::new(file.as_str())) != Some(Language::Rust) {
        return Ok(AttributeCoverage::default());
    }
    if !["global_allocator", "test"]
        .iter()
        .any(|marker| text.contains(marker))
    {
        return Ok(AttributeCoverage::default());
    }
    if let Some(attributes) = edition::edition_free_registrations(text) {
        let entries = associated(file, text, attributes)?;
        return Ok(AttributeCoverage { entries, ..Default::default() });
    }
    in_its_editions(root, file, text, stop)
}

/// The registrations of a file that its edition changes, read in each edition that Cargo compiles
/// the file in.
fn in_its_editions(
    root: &Path,
    file: &WorkspacePath,
    text: &str,
    stop: &dyn Fn() -> bool,
) -> Result<AttributeCoverage, Ending> {
    let projects = cargo::projects(root, std::iter::once(file), stop)?;
    let editions = editions(root, file, &projects.packages);
    let mut coverage = AttributeCoverage { read: projects.read, gaps: projects.gaps, ..Default::default() };
    coverage.gaps.extend(editions.is_empty().then(|| {
        missing(
            file,
            "Cargo did not identify a target edition for Rust registration attributes",
        )
    }));
    for edition in editions {
        match edition::registration_attributes(text, edition) {
            Ok(attributes) => coverage.entries.extend(associated(file, text, attributes)?),
            Err(reason) => coverage.gaps.push(missing(file, &reason)),
        }
    }
    let mut seen = HashSet::new();
    coverage.entries.retain(|entry| {
        seen.insert((
            entry.declaration.clone(),
            entry.registration.clone(),
            entry.gap.clone(),
        ))
    });
    Ok(coverage)
}

/// Each registration attribute with the declaration that it stands on.
fn associated(file: &WorkspacePath, text: &str, attributes: Vec<RegistrationAttribute>) -> Result<Vec<AssociatedGap>, Ending> {
    attributes
        .into_iter()
        .map(|attribute| {
                    let source = Text::new(file, text);
                    let declaration = source.span(attribute.declaration.start, attribute.declaration.end).map_err(answer_failed)?;
                    let site = source.span(attribute.attribute.start, attribute.attribute.end).map_err(answer_failed)?;
                    Ok(AssociatedGap {
                        declaration: attribute.declaration,
                        gap: crate::answer::no_verdict(file.clone(), vec![site.start()], attribute.kind.map_or_else(
                                std::convert::identity,
                                |_| "ra_ap_syntax found global_allocator registration on this declaration; implicit allocator uses and cfg activation are not accounted for by the language provider",
                            ).to_owned()),
                        registration: attribute.kind.ok().map(|kind| CompilerRegistration {
                            kind,
                            declaration, attribute: site, conditional: attribute.conditional,
                            origin: Origin { source: EvidenceSource::Syntax, program: Provider { name: "ra_ap_syntax".to_owned(), version: "0.0.374".to_owned() } },
                        }),
                    })
        })
        .collect()
}

fn editions<'a>(root: &Path, file: &WorkspacePath, packages: &'a [Package]) -> BTreeSet<&'a str> {
    let full = root.join(file.as_str());
    packages
        .iter()
        .filter_map(|package| Some((package.manifest_path.parent()?, package)))
        .filter(|(directory, _)| full.starts_with(directory))
        .max_by_key(|(directory, _)| directory.components().count())
        .into_iter()
        .flat_map(|(_, package)| package.targets.iter().map(|target| target.edition.as_str()))
        .collect()
}

fn missing(file: &WorkspacePath, reason: &str) -> Gap {
    crate::answer::no_verdict(file.clone(), Vec::new(), reason.to_owned())
}
