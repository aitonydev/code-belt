//! Pure judgments of the outgoing identifier population.
use super::Target;
use crate::shown::PlaceFacts;
use crate::workspace::Occurrence;
use ait_core::Outcome;
use code_contract::{Gap, OutgoingReference, Provider, Usage, UsedSymbol, UsesAnswer, UsesSymbolOutcome};

pub(crate) enum Said {
    NotReference,
    Targets(Vec<UsedSymbol>),
    Failed(String),
}

pub(crate) struct Examined {
    pub occurrence: Occurrence,
    pub spelling: String,
    pub said: Said,
}

pub(crate) fn settle(
    target: Target<'_>,
    examined: Vec<Examined>,
    facts: &PlaceFacts,
    mut gaps: Vec<Gap>,
    snapshot: String,
    provider: Provider,
) -> Result<UsesSymbolOutcome, String> {
    let population = u32::try_from(examined.len()).unwrap_or(u32::MAX);
    let mut uses = Vec::new();
    let mut not_references = Vec::new();
    for item in examined {
        let Examined { occurrence, spelling, said } = item;
        match said {
            Said::NotReference => not_references.push(occurrence.span(target.file)?),
            Said::Targets(targets) => {
                let alias = is_alias(&targets, &spelling, facts.usage_at(occurrence.start_byte)).then(|| spelling.clone());
                uses.push(OutgoingReference {
                    spelling: ait_core::redact::redact(&spelling).text().to_owned(),
                    reference: super::reference(target.file, Some(facts), occurrence, alias)?,
                    targets,
                });
            }
            Said::Failed(reason) => gaps.push(crate::answer::no_verdict(
                target.file.clone(),
                vec![occurrence.position],
                reason,
            )),
        }
    }
    gaps.sort_by(|left, right| super::in_reading_order(left).cmp(&super::in_reading_order(right)));
    gaps.dedup();
    Ok(Outcome::settle(
        UsesAnswer {
            symbol: target.symbol()?,
            next: target.next(),
            shown: target.shown.to_vec(),
            uses,
            not_references,
            limits: super::LIMITS.to_vec(),
            snapshot,
            provider,
            chain: None,
        },
        population,
        gaps,
    ))
}

fn is_alias(targets: &[UsedSymbol], spelling: &str, usage: Usage) -> bool {
    targets.iter().any(|target| match target {
        UsedSymbol::External {} | UsedSymbol::WorkspaceTarget { .. } => false,
        UsedSymbol::Workspace { symbol } => {
            let parts = symbol.name().parts();
            parts.last().is_some_and(|name| name != spelling)
                && !(usage == Usage::Construct && parts.iter().any(|name| name == spelling))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Examined, Said, settle};
    use crate::answer::Target;
    use crate::shown::PlaceFacts;
    use crate::workspace::occurrence_at;
    use ait_core::Outcome;
    use code_contract::{Gap, SymbolName, Usage, UsedSymbol, WorkspacePath};

    #[test]
    fn a_binding_a_resolved_alias_and_a_failed_identifier_have_separate_verdicts() {
        let file = WorkspacePath::parse("src/main.ts").unwrap();
        let text = "export function run() { return alias() + missing; }";
        let at = |word: &str| {
            let start = text.find(word).unwrap();
            occurrence_at(text, start, start + word.len()).unwrap()
        };
        let declaration = at("run");
        let target = Target {
            file: &file,
            name: &SymbolName::new(vec!["run".to_owned()]).unwrap(),
            declarations: std::slice::from_ref(&declaration),
            shown: &[],
        };
        let resolved = UsedSymbol::Workspace { symbol: target.symbol().unwrap() };
        let population = [
            ("run", Said::NotReference),
            ("alias", Said::Targets(vec![resolved.clone()])),
            ("missing", Said::Failed("not resolved".to_owned())),
        ]
        .into_iter()
        .map(|(spelling, said)| Examined { occurrence: at(spelling), spelling: spelling.to_owned(), said })
        .collect();
        let outcome = settle(
            target,
            population,
            &PlaceFacts::read(&file, text).unwrap(),
            Vec::new(),
            "fixture".to_owned(),
            serde_json::from_str(r#"{"name":"fixture","version":"1"}"#).unwrap(),
        )
        .unwrap();
        let Outcome::Incomplete { value, coverage } = outcome else {
            panic!("one failed identifier makes coverage incomplete")
        };
        assert_eq!(coverage.population(), 3);
        assert_eq!(
            coverage.gaps(),
            &[Gap::NoVerdict {
                missing_target: None,
                file: file.clone(),
                at: vec![at("missing").position],
                reason: "not resolved".to_owned()
            }]
        );
        assert_eq!(value.not_references, [declaration.span(&file).unwrap()]);
        assert_eq!(value.uses.len(), 1);
        let outgoing = &value.uses[0];
        let holder = outgoing.reference.holder.as_ref().unwrap();
        assert_eq!(outgoing.reference.alias.as_deref(), Some("alias"));
        assert_eq!(outgoing.reference.usage, Usage::Call);
        assert_eq!(holder.name.parts(), &["run"]);
        assert_eq!(outgoing.targets, [resolved]);
    }
}
