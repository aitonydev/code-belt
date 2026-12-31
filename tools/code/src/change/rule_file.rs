//! Native ast-grep rule admission. The upstream owner interprets YAML, matchers, fixes and globs.

use std::collections::BTreeMap;
use std::path::Path;

use ast_grep_config::{GlobalRules, RuleCollection, RuleConfig, Severity};
use code_contract::{ChangeRefusal, Gap, LanguageName, WorkspacePath};

use super::passes::Searched;
use crate::Ending;
use crate::pattern::{self, Grammar, NativeEdits, Structure};

const MAX_RULES: usize = 512;
const MAX_YAML_BYTES: usize = 1024 * 1024;

/// Ordered rules; even a disabled rule keeps its position in the execution report.
pub(crate) struct Rules {
    pub(crate) language: LanguageName,
    pub(crate) labels: Vec<String>,
    collections: Vec<RuleCollection<Structure>>,
}

impl Rules {
    pub(crate) fn read(yaml: &str) -> Result<Self, Ending> {
        if yaml.len() > MAX_YAML_BYTES {
            return Err(invalid("the rule file exceeds 1 MiB"));
        }
        let rules = ast_grep_config::from_yaml_string::<Structure>(yaml, &GlobalRules::default())
            .map_err(|error| invalid(&error.to_string()))?;
        if rules.is_empty() || rules.len() > MAX_RULES {
            return Err(invalid("a rule file must contain between 1 and 512 rules"));
        }
        let language = rules
            .first()
            .and_then(|rule| rule.language.language())
            .ok_or_else(|| invalid("the rule language has no Code Belt profile"))?;
        let mut result = Self { language, labels: Vec::new(), collections: Vec::new() };
        for rule in rules {
            result.admit(rule)?;
        }
        Ok(result)
    }

    fn admit(&mut self, rule: RuleConfig<Structure>) -> Result<(), Ending> {
        if rule.language.language() != Some(self.language) {
            return Err(invalid(
                "the rules of one rewrite must share a language family",
            ));
        }
        if rule.severity != Severity::Off && rule.fixer.len() != 1 {
            return Err(invalid("each enabled rule must provide exactly one fix"));
        }
        self.labels.push(rule.id.clone());
        self.collections
            .push(RuleCollection::try_new(vec![rule]).map_err(|error| invalid(&error.to_string()))?);
        Ok(())
    }

    fn for_file(&self, index: usize, file: &Path, language: Structure) -> Result<Vec<&RuleConfig<Structure>>, Ending> {
        self.collections
            .get(index)
            .map(|rules| rules.get_rule_from_lang(file, language))
            .ok_or_else(|| invalid("the requested rule is not in this rule file"))
    }

    pub(crate) fn scan(
        &self,
        index: usize,
        texts: &BTreeMap<WorkspacePath, String>,
        gaps: Vec<Gap>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Searched, Ending> {
        let mut searched = Searched { edits: BTreeMap::new(), population: texts.len() + gaps.len(), gaps };
        for (file, text) in texts {
            Ending::check_stop(stop)?;
            let grammar = Grammar::for_path(self.language, Path::new(file.as_str()))
                .ok_or_else(|| invalid("the source has no grammar for the rule language"))?;
            let NativeEdits { edits, gaps } = self.file_edits(index, file, text, grammar, stop)?;
            searched.edits.insert(file.clone(), edits);
            searched.gaps.extend(gaps);
        }
        Ok(searched)
    }

    fn file_edits(
        &self,
        index: usize,
        file: &WorkspacePath,
        text: &str,
        grammar: Grammar,
        stop: &dyn Fn() -> bool,
    ) -> Result<NativeEdits, Ending> {
        let rules = self.for_file(index, Path::new(file.as_str()), Structure(grammar))?;
        let Some(rule) = rules.first() else {
            return Ok(NativeEdits::default());
        };
        pattern::native_rule_edits(rule, file, text, grammar, stop)
    }
}

pub(crate) fn invalid(reason: &str) -> Ending {
    super::refused(ChangeRefusal::PatternNotAdmitted { reason: reason.to_owned() }).into()
}

#[cfg(test)]
#[path = "rule_file_tests.rs"]
mod tests;
