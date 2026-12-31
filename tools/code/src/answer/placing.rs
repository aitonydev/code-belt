//! Placing each occurrence: the references and the other occurrences of one question, with their gaps.

use std::collections::BTreeMap;

use code_contract::{FileRole, Gap, OtherOccurrence, Position, Reference, Usage, WorkspacePath};

use super::verdict::{Definition, End, Examined, Unjudged};
use crate::shown::PlaceFacts;
use crate::workspace::Occurrence;

/// No verdict for the places in this file. Gaps that identify a missing
/// target carry that target separately for the closing inventory check.
pub(crate) const fn no_verdict(file: WorkspacePath, at: Vec<Position>, reason: String) -> Gap {
    Gap::NoVerdict { file, at, reason, missing_target: None }
}

#[derive(Default)]
pub(crate) struct Judged {
    pub(super) references: Vec<Reference>,
    pub(super) others: Vec<OtherOccurrence>,
    pub(super) gaps: Vec<Gap>,
    pub(super) population: u32,
}

impl Judged {
    /// Groups the verdicts of one file and their evidence gaps.
    pub(super) fn file(
        &mut self,
        file: &WorkspacePath,
        occurrences: Vec<Examined>,
        facts: Option<&PlaceFacts>,
        declares: impl Fn(&Occurrence) -> bool,
        is_the_target: impl Fn(&Definition) -> bool + Copy,
    ) -> Result<(), String> {
        let mut unsettled = Unsettled::default();
        for Examined { occurrence, alias, said } in occurrences {
            self.population += 1;
            let declares = declares(&occurrence);
            let end = End::of(said, &occurrence, declares, is_the_target);
            self.place(file, facts, (occurrence, alias), end, &mut unsettled)?;
        }
        unsettled.into_gaps(file, &mut self.gaps);
        Ok(())
    }

    /// Puts one occurrence of `file`, with its local name, where its end says.
    pub(super) fn place(
        &mut self,
        file: &WorkspacePath,
        facts: Option<&PlaceFacts>,
        (occurrence, alias): (Occurrence, Option<String>),
        end: End,
        unsettled: &mut Unsettled,
    ) -> Result<(), String> {
        match end {
            End::Reference => self
                .references
                .push(reference(file, facts, occurrence, alias)?),
            End::Other(verdict) => {
                self.others
                    .push(OtherOccurrence { span: occurrence.span(file)?, verdict, line_text: occurrence.line_text });
            }
            End::Disagree => unsettled.disagree.push(occurrence.position),
            End::Unjudged(why, reason) => unsettled
                .unjudged
                .entry((why, reason))
                .or_default()
                .push(occurrence.position),
        }
        Ok(())
    }
}

/// One reference of `file`, with what the facts of the file say about its place.
pub(super) fn reference(
    file: &WorkspacePath,
    facts: Option<&PlaceFacts>,
    occurrence: Occurrence,
    alias: Option<String>,
) -> Result<Reference, String> {
    let usage = facts.map_or(Usage::Other, |facts| facts.usage_at(occurrence.start_byte));
    let holder = facts.and_then(|facts| facts.holder_at(occurrence.start_byte));
    Ok(Reference {
        span: occurrence.span(file)?,
        alias,
        line_text: occurrence.line_text,
        role: FileRole::of(file),
        usage,
        holder,
    })
}

/// The places of one file that end in a gap, before they become its gaps.
#[derive(Default)]
pub(super) struct Unsettled {
    disagree: Vec<Position>,
    unjudged: BTreeMap<(Unjudged, String), Vec<Position>>,
}

impl Unsettled {
    /// The gaps of `file`: the disagreement first, then each reason without a verdict.
    fn into_gaps(self, file: &WorkspacePath, gaps: &mut Vec<Gap>) {
        let Self { mut disagree, unjudged } = self;
        if !disagree.is_empty() {
            disagree.sort_unstable();
            gaps.push(Gap::MethodsDisagree { file: file.clone(), at: disagree });
        }
        for ((why, reason), mut at) in unjudged {
            at.sort_unstable();
            let file = file.clone();
            gaps.push(match why {
                Unjudged::NoVerdict => no_verdict(file, at, reason),
                Unjudged::NotReady => Gap::ProviderNotReady { file, at, reason },
                Unjudged::UnresolvedImport => {
                    Gap::UnresolvedImport { file, at, specifier: ait_core::redact::redact(&reason).text().to_owned() }
                }
            });
        }
    }
}
