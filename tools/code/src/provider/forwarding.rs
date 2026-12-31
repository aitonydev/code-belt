//! A function reference can end at a different binding. The spelling index
//! only opens candidate files. Membership here is by compiler position.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use code_contract::WorkspacePath;

use super::failure::{Failure, failed};
use super::listing::Listed;
use super::runtime::{Locations, Source, includes_target};
use super::{Provider, Question};
use crate::answer::{Examined, Said};
use crate::syntax::forwarding::{Call, Destination, Forward};
use crate::syntax::source_type;
use crate::workspace::{Candidate, Occurrence, occurrence_at};

type Sites = BTreeMap<WorkspacePath, Vec<Examined>>;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Anchor(WorkspacePath, (u32, u32));

#[derive(Default)]
struct Bindings {
    keys: BTreeSet<Anchor>,
    members: BTreeMap<(Anchor, String), Anchor>,
    uncertain: BTreeSet<Anchor>,
}

pub(super) fn at(source: &Candidate, token: &Range<usize>) -> Result<Occurrence, Failure> {
    occurrence_at(&source.text, token.start, token.end).map_err(failed)
}

impl Bindings {
    fn add(&mut self, file: &WorkspacePath, source: &Candidate, edge: &Forward) -> Result<Option<Occurrence>, Failure> {
        let token = at(source, &edge.key)?;
        let key = Anchor(file.clone(), token.place());
        if !self.keys.insert(key.clone()) {
            return Ok(None);
        }
        let Destination::Member { owner, obscured, .. } = &edge.destination else {
            return Ok(Some(token));
        };
        if let Some(owner) = owner {
            let receiver = Anchor(file.clone(), at(source, owner)?.place());
            self.members
                .insert((receiver, edge.name.clone()), key.clone());
        }
        if *obscured {
            self.uncertain.insert(key);
        }
        Ok(None)
    }

    fn verdict(&self, key: &Anchor) -> Said {
        if self.uncertain.contains(key) {
            Said::Failed("a write or computed key can replace this callable property".to_owned())
        } else {
            Said::ForwardedCall
        }
    }
}

struct Site<'a> {
    file: &'a WorkspacePath,
    source: &'a Candidate,
    name: &'a str,
    access: &'a Call,
}

impl Provider {
    pub(super) fn forwarded_calls(&mut self, question: &Question<'_>, examined: &mut Sites) -> Result<(), Failure> {
        let mut bindings = self.forwarded_bindings(question, examined)?;
        if bindings.keys.is_empty() {
            return Ok(());
        }
        for site in accesses(question, |group| &group.writes) {
            let token = at(site.source, &site.access.token)?;
            let defs = self.definitions(site.file, &token, question.stop)?;
            let written = self.binding_of(question, &bindings, &site, defs)?;
            bindings.uncertain.extend(written);
        }
        let mut uses = Listed::default();
        for site in accesses(question, |group| &group.calls) {
            if site.already_listed(examined) {
                continue;
            }
            let token = at(site.source, &site.access.token)?;
            let verdict = self.invocation(question, &bindings, &site, &token, &mut uses)?;
            record(examined, &site, token, question.name, verdict);
        }
        Ok(())
    }

    fn invocation(
        &mut self,
        question: &Question<'_>,
        bindings: &Bindings,
        site: &Site<'_>,
        token: &Occurrence,
        uses: &mut Listed,
    ) -> Result<Option<Said>, Failure> {
        let defs = self.definitions(site.file, token, question.stop)?;
        if defs.is_empty() || includes_target(question, &defs) {
            return Ok(self
                .binding_of(question, bindings, site, defs)?
                .map(|key| bindings.verdict(&key)));
        }
        let mut declarations = defs.iter().filter_map(|(path, _)| path.as_ref());
        if self.can_follow_declarations(question)
            && declarations.any(|path| source_type(path).is_typescript_definition())
            && let Source::Target(said) = self.runtime_use(question, site.file, token, uses)?
        {
            return Ok(Some(said));
        }
        Ok(None)
    }

    /// Follow immutable copies to a fixed point. A reference to a constant
    /// can supply another value, but it is never itself a rename of the target.
    fn forwarded_bindings(&mut self, question: &Question<'_>, examined: &Sites) -> Result<Bindings, Failure> {
        let mut bindings = Bindings::default();
        let mut transfers = Transfers::collect(question, examined)?;
        while let Some(next) = transfers.known.pop() {
            let key = bindings.add(next.file, next.source, next.edge)?;
            let Some(key) = key.filter(|_| !transfers.waiting.is_empty()) else {
                continue;
            };
            let mut uses = Listed::default();
            self.list(next.file, &key, &mut uses, question.stop)?;
            for (file, positions) in uses.0 {
                transfers.resolve(&file, positions.into_keys());
            }
        }
        Ok(bindings)
    }

    fn binding_of(
        &mut self,
        question: &Question<'_>,
        bindings: &Bindings,
        site: &Site<'_>,
        defs: Locations,
    ) -> Result<Option<Anchor>, Failure> {
        if defs.is_empty() {
            return self.member_of(question, bindings, site);
        }
        Ok(defs
            .into_iter()
            .filter_map(anchor)
            .find(|key| bindings.keys.contains(key)))
    }

    // A spread can erase the inferred member type. Only the exact receiver
    // and its last explicit property can then supply the missing evidence.
    fn member_of(&mut self, question: &Question<'_>, bindings: &Bindings, site: &Site<'_>) -> Result<Option<Anchor>, Failure> {
        let Some(receiver) = &site.access.receiver else {
            return Ok(None);
        };
        let objects = self.definitions(site.file, &at(site.source, receiver)?, question.stop)?;
        let [object] = objects.as_slice() else {
            return Ok(None);
        };
        Ok(anchor(object.clone()).and_then(|id| bindings.members.get(&(id, site.name.to_owned())).cloned()))
    }
}

impl Site<'_> {
    fn already_listed(&self, examined: &Sites) -> bool {
        examined
            .get(self.file)
            .into_iter()
            .flatten()
            .any(|prior| prior.occurrence.start_byte == self.access.token.start && !matches!(prior.said, Said::Defined(_)))
    }
}

fn anchor((file, range): (Option<WorkspacePath>, lsp_types::Range)) -> Option<Anchor> {
    Some(Anchor(file?, (range.start.line, range.start.character)))
}

fn accesses<'a>(
    question: &Question<'a>,
    select: fn(&crate::syntax::forwarding::Sites) -> &[Call],
) -> impl Iterator<Item = Site<'a>> {
    question.candidates.iter().flat_map(move |(file, source)| {
        source.calls.iter().flat_map(move |(name, group)| {
            select(group)
                .iter()
                .map(move |access| Site { file, source, name, access })
        })
    })
}

struct Transfer<'a> {
    file: &'a WorkspacePath,
    source: &'a Candidate,
    edge: &'a Forward,
}

#[derive(Default)]
struct Transfers<'a> {
    known: Vec<Transfer<'a>>,
    waiting: BTreeMap<Anchor, Transfer<'a>>,
}

impl<'a> Transfers<'a> {
    fn collect(question: &Question<'a>, examined: &Sites) -> Result<Self, Failure> {
        let mut transfers = Self::default();
        for (file, source) in question.candidates {
            for edge in source.calls.values().flat_map(|s| &s.forwards) {
                let value = at(source, &edge.value)?;
                transfers.waiting.insert(
                    Anchor(file.clone(), value.place()),
                    Transfer { file, source, edge },
                );
            }
        }
        for (file, sites) in examined {
            let listed = sites
                .iter()
                .filter(|site| matches!(site.said, Said::Listed))
                .map(|site| site.occurrence.place());
            transfers.resolve(file, listed);
        }
        Ok(transfers)
    }

    // A transfer is consumed at most once, even in a cyclic re-export.
    fn resolve(&mut self, file: &WorkspacePath, uses: impl Iterator<Item = (u32, u32)>) {
        self.known
            .extend(uses.filter_map(|position| self.waiting.remove(&Anchor(file.clone(), position))));
    }
}

fn record(examined: &mut Sites, site: &Site<'_>, occurrence: Occurrence, name: &str, verdict: Option<Said>) {
    let Some(said) = verdict else { return };
    let sites = examined.entry(site.file.clone()).or_default();
    if let Some(found) = sites
        .iter_mut()
        .find(|prior| prior.occurrence.place() == occurrence.place())
    {
        if matches!(found.said, Said::Defined(_)) {
            found.said = said;
        }
        return;
    }
    let alias = super::definitions::alias(site.file, site.source, &occurrence, name);
    sites.push(Examined { occurrence, alias, said });
}
