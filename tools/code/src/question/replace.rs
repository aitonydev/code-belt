//! `change replace`: the plan of one declaration's replacement, or with `apply` the plan committed
//! through the change owner, which writes it and verifies it.

use std::collections::BTreeMap;

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeGap, ChangeIntent, ChangePlan, ChangeReplace, ChangeReplaceOutcome, PlannedFile, ReplaceDone, ReplacePlan,
    Replacement,
};

use code_contract::WorkspacePath;

use crate::syntax::formats::Format;
use crate::{Code, change, provider, syntax, workspace};

use super::{Ending, settled, unchanged};

/// A replacement that settled: its effect, its gaps, and how many files its plan covers.
type Replaced = (Effected<ReplacePlan, ReplaceDone>, Vec<ChangeGap>, u32);

impl Code {
    /// Replaces one declaration by the new text. The plan names the span it removes and the span the
    /// new text takes. With `apply`, the change owner writes the plan and verifies it.
    pub(crate) fn change_replace(&self, request: &ChangeReplace, stop: impl Fn() -> bool) -> ChangeReplaceOutcome {
        settled(
            self.replace(request, &stop)
                .map(|(effected, gaps, population)| Outcome::settle(effected, population, gaps)),
        )
    }

    fn replace(&self, request: &ChangeReplace, stop: &dyn Fn() -> bool) -> Result<Replaced, Ending> {
        let (file, text, replacing) = self.replacing(request)?;
        let digest = blake3::hash(text.as_bytes());
        let edit = provider::Replacement { span: replacing.edit.span.clone(), new_text: replacing.edit.new_text.clone() };
        let stands = change::edited_text(&file, &text, &[edit])? == text;
        let snapshot = unchanged(&self.workspace, &BTreeMap::from([(file.clone(), digest)]))?;
        let plan = ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: Vec::new(),
            mentions: None,
            edits: if stands {
                Vec::new()
            } else {
                vec![replacing.edit]
            },
            file_changes: Vec::new(),
            files: vec![PlannedFile { file: file.clone(), digest: digest.to_hex().to_string() }],
            snapshot,
            provider: change::replaced_format(&file)
                .map_or_else(|| syntax::origin_for(&file), Format::origin)
                .program,
            intent: Some(ChangeIntent::Replace { target: request.target.clone(), text: request.text.clone() }),
        };
        let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
        let replacement = Replacement { old: replacing.old, new: replacing.new };
        if !request.apply || stands {
            let planned = ReplacePlan { replacement, change: plan };
            return Ok((Effected::Planned { plan: planned }, Vec::new(), population));
        }
        let settled = self.commit(&plan, stop)?;
        Ok((
            Effected::Applied { done: ReplaceDone { replacement, change: settled.done } },
            settled.gaps,
            settled.population,
        ))
    }

    /// The target file, its text and the edit that replaces the declaration: a stylesheet's or a SQL
    /// file's declaration as its format reader names it, any other through its language.
    fn replacing(&self, request: &ChangeReplace) -> Result<(WorkspacePath, String, change::Replacing), Ending> {
        let (file, name, line) = request.target.symbol()?;
        let Some(format) = change::replaced_format(file) else {
            let (file, name, text, declaration) = super::selection::declaration_for_change(&self.workspace, &request.target)?;
            let replacing = change::replacing(&text, &file, &name, &declaration, &request.text)?;
            return Ok((file, text, replacing));
        };
        let text = workspace::target_text(&self.workspace, file)?;
        let sql = workspace::sql_dialect(&self.workspace, file, format);
        let target = change::FormatTarget { file, text: &text, sql, name, line };
        let replacing = change::format_replacing(format, &target, &request.text)?;
        Ok((file.clone(), text, replacing))
    }
}
