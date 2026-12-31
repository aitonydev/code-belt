//! The steps of a settled rewrite. The rules run on the text of every file in memory in priority
//! order: after a rule changes the text the run starts again from the first rule, so a rule runs
//! only when every rule before it is settled, and a match inside a match is written on a later
//! step. Nothing here touches the disk: the caller plans the end of the run as one change.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::{ChangeRefusal, Edit, Gap, LanguageName, Pattern, RewriteCount, RewriteRule, Span, WorkspacePath};

use super::refused;
use super::rewrite::edits_by_file;
use super::splice::splice;
use crate::Ending;
use crate::pattern::{self, AdmittedMatches};

/// The most steps that a settled rewrite may take, each step being one rule that changed the text.
/// Rules that still change the text after them do not reach a fixpoint, and the rewrite is refused.
const MAX_STEPS: usize = 512;

type Texts = BTreeMap<WorkspacePath, String>;
type ByFile = BTreeMap<WorkspacePath, Vec<Edit>>;

/// The end of a settled run: the new text of each file that a rule changed, the gaps that the
/// searches left, and how many members the first search covered.
pub(crate) struct Passed {
    pub(crate) changed: Texts,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) population: usize,
    pub(crate) counts: Vec<RewriteCount>,
}

/// A run in progress: the text of every file as the rules have left it, and for each rule the
/// files that it still has to search (all of them at first, then only those that a rule changed).
struct Run<'r, S> {
    labels: &'r [String],
    language: LanguageName,
    settling: bool,
    texts: Texts,
    stale: Vec<BTreeSet<WorkspacePath>>,
    opening: Option<Vec<Gap>>,
    found: Vec<BTreeMap<WorkspacePath, Vec<Gap>>>,
    loose: Vec<Gap>,
    passed: Passed,
    last: String,
    search: S,
}

/// Runs `rules` on `texts` until they settle. `search` finds the matches of a pattern in the texts
/// it is given, and takes the members that could not be read as its third argument.
pub(crate) fn settle<S>(rules: &[RewriteRule], texts: Texts, read_gaps: Vec<Gap>, search: S) -> Result<Passed, Ending>
where
    S: Fn(&Pattern, &Texts, Vec<Gap>) -> Result<AdmittedMatches, Ending>,
{
    let first = rules
        .first()
        .ok_or_else(|| super::malformed("the rewrite has no rule"))?;
    let labels: Vec<_> = rules
        .iter()
        .map(|rule| rule.pattern().text().to_owned())
        .collect();
    settle_rules(
        first.pattern().language(),
        &labels,
        texts,
        read_gaps,
        true,
        |index, texts, gaps| inline_edits(rules, index, texts, gaps, &search),
    )
}

/// Effective edits and coverage from one rule; the scheduler owns ordering and overlap selection.
pub(crate) struct Searched {
    pub(crate) edits: ByFile,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) population: usize,
}

/// The shared in-memory scheduler for inline patterns and native YAML rules.
pub(crate) fn settle_rules<S>(
    language: LanguageName,
    labels: &[String],
    texts: Texts,
    read_gaps: Vec<Gap>,
    settling: bool,
    search: S,
) -> Result<Passed, Ending>
where
    S: Fn(usize, &Texts, Vec<Gap>) -> Result<Searched, Ending>,
{
    let mut run = Run {
        labels,
        language,
        settling,
        stale: vec![texts.keys().cloned().collect(); labels.len()],
        texts,
        opening: Some(read_gaps),
        found: vec![BTreeMap::new(); labels.len()],
        loose: Vec::new(),
        passed: Passed {
            changed: BTreeMap::new(),
            gaps: Vec::new(),
            population: 0,
            counts: labels
                .iter()
                .enumerate()
                .map(|(index, _)| RewriteCount {
                    rule: u32::try_from(index).unwrap_or(u32::MAX),
                    replacements: 0,
                    files: Vec::new(),
                })
                .collect(),
        },
        last: String::new(),
        search,
    };
    if !settling {
        for index in 0..labels.len() {
            run.apply(index)?;
        }
        return Ok(run.finish());
    }
    for _ in 0..MAX_STEPS {
        if !run.step()? {
            return Ok(run.finish());
        }
    }
    Err(refused(ChangeRefusal::RewriteNotSettled { pattern: run.last }).into())
}

impl<S> Run<'_, S>
where
    S: Fn(usize, &Texts, Vec<Gap>) -> Result<Searched, Ending>,
{
    /// The first rule, in priority order, that changes a file. It is false when none does.
    fn step(&mut self) -> Result<bool, Ending> {
        for index in 0..self.labels.len() {
            if self.apply(index)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// One rule on the files it has not yet searched in their present text.
    fn apply(&mut self, index: usize) -> Result<bool, Ending> {
        let Some(by_file) = self.edits_of(index)? else {
            return Ok(false);
        };
        let mut moved = false;
        for (file, edits) in by_file {
            moved |= self.write(index, file, &edits)?;
        }
        Ok(moved)
    }

    /// The edits that one rule makes in the files it has not yet searched, by file, or none when
    /// there was nothing left to search.
    fn edits_of(&mut self, index: usize) -> Result<Option<ByFile>, Ending> {
        let Some(files) = self.stale.get_mut(index).map(std::mem::take) else {
            return Err(super::malformed("the rewrite rule has no search state").into());
        };
        let subset: Texts = files
            .into_iter()
            .filter_map(|file| self.texts.get(&file).map(|text| (file, text.clone())))
            .collect();
        if subset.is_empty() && self.opening.is_none() {
            return Ok(None);
        }
        let counting = self.opening.is_some();
        let opening = self.opening.take().unwrap_or_default();
        let admitted = (self.search)(index, &subset, opening)?;
        if counting {
            self.passed.population = admitted.population;
        }
        self.note(index, &subset, &admitted.gaps);
        let by_file = admitted
            .edits
            .into_iter()
            .filter_map(|(file, edits)| {
                let edits = if self.settling {
                    outermost(edits)
                } else {
                    edits
                };
                (!edits.is_empty()).then_some((file, edits))
            })
            .collect();
        Ok(Some(by_file))
    }

    /// What a rule's search left unresolved in the files it searched. A later search of a file
    /// replaces the earlier one, because the earlier gaps describe text that has since changed.
    fn note(&mut self, index: usize, searched: &Texts, found: &[Gap]) {
        let Some(by_file) = self.found.get_mut(index) else {
            return;
        };
        for file in searched.keys() {
            by_file.remove(file);
        }
        for gap in found {
            match gap.location() {
                Some(file) if searched.contains_key(file) => {
                    by_file.entry(file.clone()).or_default().push(gap.clone());
                }
                _ => note_gaps(&mut self.loose, std::slice::from_ref(gap)),
            }
        }
    }

    /// The end of the run, with the gaps that the final text of each file still leaves.
    fn finish(mut self) -> Passed {
        for count in &mut self.passed.counts {
            count.files.sort();
            count.files.dedup();
        }
        let mut gaps = std::mem::take(&mut self.loose);
        for gap in self
            .found
            .iter()
            .flat_map(|by_file| by_file.values().flatten())
        {
            note_gaps(&mut gaps, std::slice::from_ref(gap));
        }
        self.passed.gaps = gaps;
        self.passed
    }

    /// The edits of one rule in one file, written into its text in memory.
    fn write(&mut self, index: usize, file: WorkspacePath, edits: &[Edit]) -> Result<bool, Ending> {
        let Some(before) = self.texts.get(&file) else {
            return Ok(false);
        };
        if !self.settling {
            refuse_overlaps(edits)?;
        }
        let after = splice(before, &file, edits)?;
        if !u64::try_from(after.len()).is_ok_and(|size| size <= super::target::MAX_BYTES) {
            return Err(refused(ChangeRefusal::UnsupportedWriter {
                reason: format!("rewriting {file} exceeds the source-file byte budget"),
            })
            .into());
        }
        if !pattern::parses_cleanly(self.language, &file, before, &after) {
            return Err(refused(ChangeRefusal::RewrittenNotParsed { file }).into());
        }
        self.stale.iter_mut().for_each(|files| {
            files.insert(file.clone());
        });
        self.labels
            .get(index)
            .ok_or_else(|| super::malformed("the rewrite rule has no label"))?
            .clone_into(&mut self.last);
        self.passed.changed.insert(file.clone(), after.clone());
        let count = self
            .passed
            .counts
            .get_mut(index)
            .ok_or_else(|| super::malformed("the rewrite rule has no count"))?;
        count.replacements = count
            .replacements
            .saturating_add(u32::try_from(edits.len()).unwrap_or(u32::MAX));
        count.files.push(file.clone());
        self.texts.insert(file, after);
        Ok(true)
    }
}

/// The effective edits that no earlier edit of their file contains. Unchanged matches have
/// already been removed, so they cannot hide a nested replacement.
fn outermost(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.sort_by(|left, right| {
        left.span
            .start()
            .cmp(&right.span.start())
            .then_with(|| right.span.end().cmp(&left.span.end()))
    });
    let mut kept: Vec<Edit> = Vec::new();
    for edit in edits {
        if kept
            .last()
            .is_none_or(|last| edit.span.start() >= last.span.end())
        {
            kept.push(edit);
        }
    }
    kept
}

fn note_gaps(into: &mut Vec<Gap>, found: &[Gap]) {
    for gap in found {
        if !into.contains(gap) {
            into.push(gap.clone());
        }
    }
}

/// A single-pass rewrite refuses overlapping matches with the same specific outcome as the
/// inline rewrite. Settled runs choose the outermost edit instead.
fn refuse_overlaps(edits: &[Edit]) -> Result<(), Ending> {
    let mut ordered: Vec<_> = edits.iter().collect();
    ordered.sort_by_key(|edit| edit.span.start());
    for pair in ordered.windows(2) {
        let [first, second] = pair else {
            continue;
        };
        if second.span.start() < first.span.end() {
            let span = |edit: &Edit| {
                Span::new(edit.span.file().clone(), edit.span.start(), edit.span.end())
                    .map_err(|reason| super::malformed(&reason))
            };
            return Err(refused(ChangeRefusal::RewriteOverlap { first: span(first)?, second: span(second)? }).into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "passes_tests.rs"]
mod tests;

fn inline_edits<S>(rules: &[RewriteRule], index: usize, texts: &Texts, gaps: Vec<Gap>, search: &S) -> Result<Searched, Ending>
where
    S: Fn(&Pattern, &Texts, Vec<Gap>) -> Result<AdmittedMatches, Ending>,
{
    let rule = rules
        .get(index)
        .ok_or_else(|| super::malformed("the inline rewrite rule is missing"))?;
    let admitted = search(rule.pattern(), texts, gaps)?;
    let (by_file, unbound) = edits_by_file(admitted.matches(), rule);
    let mut edits = BTreeMap::new();
    for (file, found) in by_file {
        if !held_back(rule, &file, texts, search)? {
            edits.insert(file, found);
        }
    }
    Ok(Searched { edits, gaps: [admitted.gaps(), &unbound].concat(), population: admitted.population() })
}

fn held_back<S>(rule: &RewriteRule, file: &WorkspacePath, texts: &Texts, search: &S) -> Result<bool, Ending>
where
    S: Fn(&Pattern, &Texts, Vec<Gap>) -> Result<AdmittedMatches, Ending>,
{
    let text = texts
        .get(file)
        .ok_or_else(|| super::malformed("the rewrite source is missing"))?;
    let only = BTreeMap::from([(file.clone(), text.clone())]);
    for pattern in rule.held_back_by() {
        if !search(pattern, &only, Vec::new())?.matches().is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}
