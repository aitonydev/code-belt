//! TypeScript may resolve an import to a declaration shared by several
//! implementations. Confirm each reference at its own source position.

mod namespace;

use std::collections::{BTreeMap, HashMap, HashSet};

use code_contract::{Gap, WorkspacePath};
use lsp_types::{GotoDefinitionParams, GotoDefinitionResponse, Range, request::Request};

use super::definitions::{alias, definition_of};
use super::failure::{Failure, failed};
use super::listing::{Listed, listed_only};
use super::{Provider, Question};
use crate::answer::{Examined, Said};
use crate::syntax::source_type;
use crate::workspace::{Candidate, Occurrence};

enum SourceDefinition {}

impl Request for SourceDefinition {
    type Params = GotoDefinitionParams;
    type Result = Option<GotoDefinitionResponse>;
    const METHOD: &'static str = "custom/textDocument/sourceDefinition";
}

pub(super) type Locations = Vec<(Option<WorkspacePath>, Range)>;

pub(super) fn includes_target(question: &Question<'_>, definitions: &Locations) -> bool {
    definitions.iter().any(|(file, range)| {
        file.as_ref() == Some(question.target_file)
            && question
                .declarations
                .iter()
                .any(|d| d.place() == (range.start.line, range.start.character))
    })
}

pub(super) enum Source {
    Target(Said),
    Alternatives(Locations),
}

impl Provider {
    pub(super) fn can_follow_declarations(&self, question: &Question<'_>) -> bool {
        source_type(question.target_file).is_javascript() && self.capabilities.offers_source_definition()
    }

    pub(super) fn runtime_sources(
        &mut self,
        question: &Question<'_>,
        joined: &mut BTreeMap<WorkspacePath, Candidate>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>,
        gaps: &mut Vec<Gap>,
    ) -> Result<(), Failure> {
        if !self.can_follow_declarations(question) {
            return Ok(());
        }
        let mut uses = Listed::default();
        let declarations = examined
            .iter_mut()
            .filter(|(file, _)| !source_type(file).is_typescript_definition())
            .flat_map(|(file, sites)| sites.iter_mut().map(move |site| (file, site)))
            .filter(|(_, site)| site.type_declarations().next().is_some());
        for (file, site) in declarations {
            let result = self.runtime_use(question, file, &site.occurrence, &mut uses)?;
            let verdict = match result {
                Source::Target(said) => Some(said),
                Source::Alternatives(locations) => other_implementation(question, file, joined, locations),
            };
            if let Some(said) = verdict {
                site.said = said;
            }
        }
        self.namespace_sources(question, examined, &mut uses)?;
        self.runtime_aliases(question, uses, joined, examined, gaps)
    }

    pub(super) fn runtime_use(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        at: &Occurrence,
        uses: &mut Listed,
    ) -> Result<Source, Failure> {
        let sources = self.navigate::<SourceDefinition>(file, at, question.stop)?;
        if includes_target(question, &sources) {
            return self
                .confirm_use(question, file, at, uses)
                .map(Source::Target);
        }
        Ok(Source::Alternatives(sources))
    }

    fn confirm_use(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        at: &Occurrence,
        uses: &mut Listed,
    ) -> Result<Said, Failure> {
        if !uses.holds(file, at) {
            self.list(file, at, uses, question.stop)?;
        }
        Ok(if uses.holds(file, at) {
            Said::Listed
        } else {
            Said::Failed("the reference list omitted the source-confirmed JavaScript binding".to_owned())
        })
    }

    fn runtime_aliases(
        &mut self,
        question: &Question<'_>,
        mut uses: Listed,
        joined: &mut BTreeMap<WorkspacePath, Candidate>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>,
        gaps: &mut Vec<Gap>,
    ) -> Result<(), Failure> {
        uses.0.retain(|file, places| {
            if let Some(known) = examined.get_mut(file) {
                reconcile_locals(file, known, places);
            }
            !places.is_empty() && !source_type(file).is_typescript_definition()
        });
        self.join_listed(question, &uses, joined, gaps)?;
        for (file, places) in uses.0 {
            let Some(source) = question.candidates.get(&file).or_else(|| joined.get(&file)) else {
                continue;
            };
            let aliases = listed_only(&source.text, &places, &[]).map_err(failed)?;
            self.confirm_aliases(
                question,
                &file,
                source,
                aliases,
                examined.entry(file.clone()).or_default(),
            )?;
        }
        Ok(())
    }

    fn confirm_aliases(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        source: &Candidate,
        aliases: Vec<Occurrence>,
        sites: &mut Vec<Examined>,
    ) -> Result<(), Failure> {
        for occurrence in aliases {
            let definitions = self.navigate::<SourceDefinition>(file, &occurrence, question.stop)?;
            let said = if includes_target(question, &definitions) {
                Said::Listed
            } else {
                Said::Failed("the listed alias could not be tied to its JavaScript implementation".to_owned())
            };
            sites.push(Examined { alias: alias(file, source, &occurrence, question.name), occurrence, said });
        }
        Ok(())
    }
}

// A local alias, a missing position, or another declaration file cannot
// establish that all the alternatives are different implementations.
fn other_implementation(
    question: &Question<'_>,
    consumer: &WorkspacePath,
    joined: &BTreeMap<WorkspacePath, Candidate>,
    sources: Locations,
) -> Option<Said> {
    if sources.is_empty() {
        return None;
    }
    let mut lines = HashMap::new();
    let mut definitions = Vec::new();
    for (file, range) in sources {
        let file = file?;
        let candidate = question
            .candidates
            .get(&file)
            .or_else(|| joined.get(&file))?;
        let start = (range.start.line, range.start.character);
        if file == *consumer
            || !source_type(&file).is_javascript()
            || !candidate
                .occurrences
                .iter()
                .any(|at| at.declares && at.place() == start)
        {
            return None;
        }
        definitions.push(definition_of(
            Some(file),
            range,
            question.candidates,
            joined,
            &mut lines,
        ));
    }
    Some(Said::Defined(definitions))
}

// Destructuring can resolve a call to a local binding, with only the binding
// pointing into the declaration file. Require the reference list and the
// local definition to agree on that already verified source.
fn reconcile_locals(file: &WorkspacePath, known: &mut [Examined], places: &mut BTreeMap<(u32, u32), u32>) {
    let bindings: HashSet<_> = known
        .iter()
        .filter(|site| matches!(site.said, Said::Listed))
        .map(|site| site.occurrence.place())
        .collect();
    for site in known {
        if places.remove(&site.occurrence.place()).is_some()
            && let Said::Defined(definitions) = &site.said
            && definitions
                .iter()
                .any(|d| d.file.as_ref() == Some(file) && bindings.contains(&d.place))
        {
            site.said = Said::Listed;
        }
    }
}
