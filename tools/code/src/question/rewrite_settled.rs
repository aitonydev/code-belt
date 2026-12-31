//! `change rewrite` with several rules or `settle`: the rules run on the files in memory until they
//! settle, and the plan is the one edit of each file that they changed.

use std::collections::BTreeMap;

use code_contract::{ChangeGap, ChangeIntent, ChangeRefusal, ChangeRewrite, RewriteRule, WorkspacePath};

use super::Ending;
use super::rewrite::{Planned, search_ending, template_refusal};
use super::unchanged;
use crate::{Code, change, pattern};

impl Code {
    /// The plan of the settled run of the rules of a request. A rule that needs the language
    /// server cannot run on text in memory, so it is refused.
    pub(super) fn settled_plan(&self, request: &ChangeRewrite, stop: &dyn Fn() -> bool) -> Result<Planned, Ending> {
        let rules = rules_of(request)?;
        let (texts, read_gaps) =
            pattern::read_texts(self, request.pattern.language(), request.scope.as_ref()).map_err(search_ending)?;
        let originals = texts.clone();
        let passed = change::settle(&rules, texts, read_gaps, |pattern, subset, gaps| {
            pattern::admit_texts(self, pattern, subset, gaps, stop).map_err(search_ending)
        })?;
        self.plan_from_passes(super::rewrite::intent(request), &originals, passed)
    }

    pub(super) fn plan_from_passes(
        &self,
        intent: ChangeIntent,
        originals: &BTreeMap<WorkspacePath, String>,
        passed: change::Passed,
    ) -> Result<Planned, Ending> {
        let mut edits = Vec::new();
        let mut digests = BTreeMap::new();
        for (file, after) in &passed.changed {
            let before = originals
                .get(file)
                .ok_or_else(|| change::malformed("the rewritten source has no original text"))?;
            edits.extend(change::trimmed_edit(file, before, after));
            digests.insert(file.clone(), blake3::hash(before.as_bytes()));
        }
        let snapshot = unchanged(&self.workspace, &digests)?;
        let gaps = passed
            .gaps
            .into_iter()
            .map(|gap| ChangeGap::Search { gap })
            .collect();
        let population = u32::try_from(passed.population).unwrap_or(u32::MAX);
        let mut plan = Self::plan_of(intent, edits, &digests, snapshot);
        plan.rewrite_counts = passed.counts;
        Ok((plan, gaps, population))
    }
}

/// The rules of a request in order: its own rule, then the further ones. They share one language,
/// and none reads the language server.
fn rules_of(request: &ChangeRewrite) -> Result<Vec<RewriteRule>, Ending> {
    let first = RewriteRule::new(request.pattern.clone(), request.replacement.clone()).map_err(template_refusal)?;
    let rules: Vec<RewriteRule> = std::iter::once(first)
        .chain(request.rules.iter().cloned())
        .collect();
    if rules
        .iter()
        .any(|rule| rule.pattern().language() != request.pattern.language())
    {
        return Err(change::refused(ChangeRefusal::PatternNotAdmitted {
            reason: "the rules of one rewrite share one language".to_owned(),
        })
        .into());
    }
    if rules
        .iter()
        .any(|rule| pattern::uses_declaration_modules(rule.pattern()))
    {
        return Err(change::semantic_rewrite_refusal().into());
    }
    Ok(rules)
}
