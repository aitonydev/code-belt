//! Deletes a declaration or file only after complete live can-delete evidence says it has no dependents.

use std::collections::BTreeMap;

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeDelete, ChangeDeleteOutcome, ChangeGap, ChangeIntent, ChangePlan, ChangeRefusal, FileAnswer, FileChange, Gap,
    PlannedFile, Refs, RefsAnswer, Refusal, Selector, SymbolName, WorkspacePath,
};

use crate::change;
use crate::{Code, syntax};

use super::snapshot::WriteInputs;
use super::{Ending, settled, unchanged};

impl Code {
    /// Plans or applies a deletion after a complete live can-delete yes.
    pub(crate) fn change_delete(&self, request: &ChangeDelete, stop: impl Fn() -> bool) -> ChangeDeleteOutcome {
        settled(self.delete(request, &stop))
    }

    fn delete(&self, request: &ChangeDelete, stop: &dyn Fn() -> bool) -> Result<ChangeDeleteOutcome, Ending> {
        let (plan, gaps) = self.delete_plan(request, stop)?;
        if !request.apply {
            let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
            let gaps = gaps.into_iter().map(|gap| ChangeGap::Search { gap });
            return Ok(Outcome::settle(
                Effected::Planned { plan },
                population,
                gaps.collect(),
            ));
        }
        let applied = self.change_apply(&code_contract::ChangeApply { plan }, stop);
        Ok(applied_as_delete(applied))
    }

    /// The plan of a deletion that the evidence allows, and the gaps that the request accepts.
    fn delete_plan(&self, request: &ChangeDelete, stop: &dyn Fn() -> bool) -> Result<(ChangePlan, Vec<Gap>), Ending> {
        let target = &request.target;
        let intent = ChangeIntent::Delete { target: target.clone(), accept_gaps: request.accept_gaps };
        if let Selector::File { file } = target {
            let inputs = WriteInputs::read(&self.workspace, file, stop)?;
            let gaps = self.require_file_unused(request, file, stop)?;
            let mut plan = self.delete_file_plan(file, intent)?;
            plan.snapshot = inputs.seal(&self.workspace, file, plan.snapshot, stop)?;
            return Ok((plan, gaps));
        }
        if !matches!(target, Selector::Symbol { .. }) {
            return Err(delete_refusal(
                "delete requires a symbol or file target".to_owned(),
            ));
        }
        let (file, ..) = target.symbol()?;
        let inputs = WriteInputs::read(&self.workspace, file, stop)?;
        if let Some(format) = change::replaced_format(file) {
            let gaps = self.require_file_unused(request, file, stop)?;
            let plan = self.format_delete_plan((target, intent), format, inputs, stop)?;
            return Ok((plan, gaps));
        }
        let gaps = self.require_unused(request, stop)?;
        let (file, name, text, declaration) = super::selection::declaration_for_change(&self.workspace, target)?;
        let deletion = change::deleting(&text, &file, &name, &declaration)
            .map_err(|refusal| self.naming_the_used(&file, &name, refusal, stop))?;
        let digest = blake3::hash(text.as_bytes());
        let edited = unchanged(&self.workspace, &BTreeMap::from([(file.clone(), digest)]))?;
        let snapshot = inputs.seal(&self.workspace, &file, edited, stop)?;
        let edits = BTreeMap::from([(
            file.clone(),
            vec![crate::provider::Replacement { span: deletion.edit.span, new_text: deletion.edit.new_text }],
        )]);
        let texts = BTreeMap::from([(file.clone(), (text, digest))]);
        let program = syntax::origin_for(&file).program;
        Ok((
            change::plan(&edits, &texts, snapshot, program, intent),
            gaps,
        ))
    }

    /// The plan that deletes a declaration of a stylesheet or a SQL file, as its format reader names it.
    fn format_delete_plan(
        &self,
        (target, intent): (&Selector, ChangeIntent),
        format: syntax::formats::Format,
        inputs: WriteInputs,
        stop: &dyn Fn() -> bool,
    ) -> Result<ChangePlan, Ending> {
        let (file, name, line) = target.symbol()?;
        let text = crate::workspace::target_text(&self.workspace, file)?;
        let sql = crate::workspace::sql_dialect(&self.workspace, file, format);
        let edit = change::format_deleting(
            format,
            &change::FormatTarget { file, text: &text, sql, name, line },
        )?;
        let digest = blake3::hash(text.as_bytes());
        let edited = unchanged(&self.workspace, &BTreeMap::from([(file.clone(), digest)]))?;
        let snapshot = inputs.seal(&self.workspace, file, edited, stop)?;
        let edits = BTreeMap::from([(
            file.clone(),
            vec![crate::provider::Replacement { span: edit.span, new_text: edit.new_text }],
        )]);
        let texts = BTreeMap::from([(file.clone(), (text, digest))]);
        Ok(change::plan(
            &edits,
            &texts,
            snapshot,
            format.origin().program,
            intent,
        ))
    }

    fn delete_file_plan(&self, file: &WorkspacePath, intent: ChangeIntent) -> Result<ChangePlan, Ending> {
        let (text, _) = change::read_file_state(&self.workspace, file)?;
        let digest = blake3::hash(text.as_bytes());
        let snapshot = unchanged(&self.workspace, &BTreeMap::from([(file.clone(), digest)]))?;
        let path = std::path::Path::new(file.as_str());
        let provider = if let Some(format) = syntax::formats::Format::of(path) {
            format.origin().program
        } else if let Some(language) = syntax::language::of(path) {
            syntax::syntax_only_origin(language)
                .unwrap_or_else(|| syntax::origin_for(file))
                .program
        } else {
            return Err(Refusal::NoProviderForFile { file: file.clone() }.into());
        };
        Ok(ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: Vec::new(),
            mentions: None,
            edits: Vec::new(),
            file_changes: vec![FileChange::Delete { file: file.clone() }],
            files: vec![PlannedFile { file: file.clone(), digest: digest.to_hex().to_string() }],
            snapshot,
            provider,
            intent: Some(intent),
        })
    }

    fn require_unused(&self, request: &ChangeDelete, stop: &dyn Fn() -> bool) -> Result<Vec<Gap>, Ending> {
        let refs = Refs { expect: None, target: request.target.clone(), usage: None, depth: None };
        judge(
            request.accept_gaps,
            self.can_delete_one(&refs, stop),
            RefsAnswer::nothing_depends_on_the_symbol,
            |value| {
                format!(
                    "references or related declarations remain: {} references, {} implementations, {} framework uses",
                    value.references.len(),
                    value.implementations.len(),
                    value.framework_uses.len(),
                )
            },
        )
    }

    /// The refusal of a shared declaration, with those of its other names that something depends on.
    fn naming_the_used(&self, file: &WorkspacePath, of: &SymbolName, refusal: Refusal, stop: &dyn Fn() -> bool) -> Refusal {
        let Refusal::ChangeRefused { why: ChangeRefusal::SharedDeclaration { name, others, .. } } = refusal else {
            return refusal;
        };
        let used = others
            .iter()
            .filter(|other| self.is_depended_on(file, of, other, stop))
            .cloned()
            .collect();
        change::refused(ChangeRefusal::SharedDeclaration { name, others, used })
    }

    /// Whether `can-delete` lists something that depends on `other`, a neighbour of `of`.
    fn is_depended_on(&self, file: &WorkspacePath, of: &SymbolName, other: &str, stop: &dyn Fn() -> bool) -> bool {
        let mut parts = of.parts().to_vec();
        parts.pop();
        parts.push(other.to_owned());
        let Ok(name) = SymbolName::new(parts) else {
            return false;
        };
        let target = Selector::Symbol { file: file.clone(), name, line: None };
        let refs = Refs { expect: None, target, usage: None, depth: None };
        matches!(
            self.can_delete_one(&refs, stop),
            Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }
                if !value.nothing_depends_on_the_symbol()
        )
    }

    pub(super) fn require_file_unused(
        &self,
        request: &ChangeDelete,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Gap>, Ending> {
        let refs = Refs { expect: None, target: request.target.clone(), usage: None, depth: None };
        let Some(outcome) = self.can_delete_file(&refs, stop) else {
            return Err(delete_refusal(format!("can-delete cannot judge {file}")));
        };
        judge(
            request.accept_gaps,
            outcome,
            FileAnswer::nothing_depends_on_the_target,
            |value| {
                format!(
                    "references remain: {} module edges, {} format references, {} framework uses",
                    value.module_edges.len(),
                    value.format_references.len(),
                    value.framework_uses.len(),
                )
            },
        )
    }
}

/// Judges one can-delete answer: the target is unused only when the answer says so, complete or with
/// its gaps accepted, which it gives.
fn judge<T: std::fmt::Debug>(
    accept_gaps: bool,
    outcome: Outcome<T, Gap, Refusal>,
    unused: impl FnOnce(&T) -> bool,
    remaining: impl FnOnce(&T) -> String,
) -> Result<Vec<Gap>, Ending> {
    let (value, gaps) = match outcome {
        Outcome::Answered { value, .. } => (value, Vec::new()),
        Outcome::Incomplete { value, coverage } if accept_gaps => (value, coverage.gaps().to_vec()),
        Outcome::Incomplete { coverage, .. } => return Err(incomplete_refusal(coverage.gaps())),
        outcome => {
            return Err(delete_refusal(format!(
                "can-delete did not answer yes: {outcome:?}"
            )));
        }
    };
    unused(&value)
        .then_some(gaps)
        .ok_or_else(|| delete_refusal(remaining(&value)))
}

fn applied_as_delete(outcome: code_contract::ChangeApplyOutcome) -> ChangeDeleteOutcome {
    match outcome {
        Outcome::Answered { value, coverage } => Outcome::Answered { value: Effected::Applied { done: value }, coverage },
        Outcome::Incomplete { value, coverage } => Outcome::Incomplete { value: Effected::Applied { done: value }, coverage },
        Outcome::Refused { refusal } => Outcome::Refused { refusal },
        Outcome::Unavailable { missing } => Outcome::Unavailable { missing },
        Outcome::Cancelled {} => Outcome::Cancelled {},
    }
}

fn delete_refusal(reason: String) -> Ending {
    change::refused(ChangeRefusal::DeleteNotAllowed { reason }).into()
}

/// The refusal of an answer that did not examine everything: each gap, in the words of its display.
fn incomplete_refusal(gaps: &[Gap]) -> Ending {
    let named: Vec<String> = gaps.iter().map(ToString::to_string).collect();
    delete_refusal(format!(
        "the answer is incomplete: {}. Read each place, then add --accept-gaps",
        named.join("; ")
    ))
}
