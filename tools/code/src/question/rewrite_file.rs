//! YAML rules use the native matcher and the same settling, planning and write owners as inline rules.

use ait_core::Outcome;
use code_contract::{ChangeIntent, ChangeRewriteFile, ChangeRewriteFileOutcome};

use super::rewrite::{Planned, Rewritten, search_ending};
use super::{Ending, settled};
use crate::{Code, change, pattern};

impl Code {
    pub(crate) fn change_rewrite_file(&self, request: &ChangeRewriteFile, stop: impl Fn() -> bool) -> ChangeRewriteFileOutcome {
        settled(
            self.rewrite_file(request, &stop)
                .map(|(effect, gaps, population)| Outcome::settle(effect, population, gaps)),
        )
    }

    fn rewrite_file(&self, request: &ChangeRewriteFile, stop: &dyn Fn() -> bool) -> Result<Rewritten, Ending> {
        let planned = self.rule_file_plan(request, stop)?;
        let covered = planned.1.is_empty();
        self.finish_rewrite(planned, request.apply && covered, stop)
    }

    fn rule_file_plan(&self, request: &ChangeRewriteFile, stop: &dyn Fn() -> bool) -> Result<Planned, Ending> {
        let (yaml, _) = change::read_file_state(&self.workspace, &request.file)?;
        let rules = change::NativeRules::read(&yaml)?;
        let (texts, read_gaps) = pattern::read_texts(self, rules.language, request.scope.as_ref()).map_err(search_ending)?;
        let originals = texts.clone();
        let passed = change::settle_rules(
            rules.language,
            &rules.labels,
            texts,
            read_gaps,
            request.settle || rules.labels.len() > 1,
            |index, texts, gaps| rules.scan(index, texts, gaps, stop),
        )?;
        self.plan_from_passes(
            ChangeIntent::RewriteFile { file: request.file.clone(), scope: request.scope.clone(), settle: request.settle },
            &originals,
            passed,
        )
    }
}
