//! The exported declarations of TypeScript and JavaScript, with their live module consumers.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ait_core::Outcome;
use code_contract::{EvidenceSource, Limit, Origin, Position, ProbeClass, ProbeGap, ProbeSite, SitePlace, WorkspacePath};

use crate::{Code, syntax};

use super::Ending;
use super::probe::Judged;
use super::snapshot::combine;
use super::unused::DeclarationQuestion;

impl Code {
    pub(crate) fn judge_encapsulation(
        &self,
        view: &crate::workspace::View,
        scope: Option<&WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Judged, Ending> {
        let (files, gaps) = view.sources(scope, stop)?;
        let mut judged = Judged::typescript(&files, gaps.clone(), list_exports);
        if judged.sites.is_empty() {
            return Ok(judged);
        }
        let exports = judged.sites.iter().fold(
            BTreeMap::<WorkspacePath, BTreeSet<Position>>::new(),
            |mut exports, site| {
                if let SitePlace::Declaration { span, .. } = &site.place {
                    exports
                        .entry(site.file.clone())
                        .or_default()
                        .insert(span.start());
                }
                exports
            },
        );
        match self.judge_declarations(
            view,
            scope,
            DeclarationQuestion::ExportConsumers(&exports),
            stop,
            (files, gaps),
        ) {
            Ok((_, live)) => consumers(&mut judged, live)?,
            Err(Ending::Cancelled) => return Err(Ending::Cancelled),
            Err(Ending::Refused(refusal)) => missing(&mut judged, refusal.to_string()),
            Err(Ending::Unavailable(missing_source)) => {
                missing(&mut judged, missing_source.to_string());
            }
        }
        Ok(judged)
    }
}

fn missing(judged: &mut Judged, reason: String) {
    judged.gaps.push(ProbeGap::ConsumersNotRead { reason });
}

fn consumers(judged: &mut Judged, live: super::judge::Judging) -> Result<(), Ending> {
    combine(&mut judged.read, live.read)?;
    judged.limits.push(Limit::ConsumerOutsideTheWorkspace);
    judged.limits.extend_from_slice(live.frameworks.limits());
    judged
        .gaps
        .extend(live.gaps.into_iter().map(|gap| ProbeGap::Source { gap }));
    let by_declaration: BTreeMap<_, _> = live
        .judged
        .into_iter()
        .map(|declaration| {
            let span = declaration.declaration.span;
            ((span.file().clone(), span.start()), declaration.refs)
        })
        .collect();
    for site in &mut judged.sites {
        classify(site, &by_declaration, &mut judged.gaps);
    }
    let mut seen = HashSet::new();
    judged.gaps.retain(|gap| seen.insert(gap.clone()));
    Ok(())
}

fn classify(
    site: &mut ProbeSite,
    by_declaration: &BTreeMap<(WorkspacePath, Position), crate::answer::EvidenceOutcome>,
    gaps: &mut Vec<ProbeGap>,
) {
    let SitePlace::Declaration { span, .. } = &site.place else {
        return;
    };
    let at = span.start();
    match by_declaration.get(&(site.file.clone(), at)) {
        Some(Outcome::Answered { value, .. }) => {
            site.class = ProbeClass::PublicExport {
                consumers: Some(
                    value
                        .consumers
                        .iter()
                        .filter(|file| **file != site.file)
                        .cloned()
                        .collect(),
                ),
            };
            site.origin = Origin { source: EvidenceSource::LanguageProvider, program: value.provider.clone() };
        }
        Some(Outcome::Incomplete { coverage, .. }) => {
            gaps.extend(
                coverage
                    .gaps()
                    .iter()
                    .cloned()
                    .map(|gap| ProbeGap::Source { gap }),
            );
        }
        _ => gaps.push(ProbeGap::Unclassified {
            file: site.file.clone(),
            at: vec![at],
            reason: "the provider gave no complete reference verdict for this export".to_owned(),
        }),
    }
}

fn list_exports(judged: &mut Judged, file: &WorkspacePath, text: &str) {
    let Some(exports) = syntax::export_sites(text, file) else {
        judged.unparsed(file);
        return;
    };
    judged.examined.push(file.clone());
    for range in exports.uncertain {
        judged.unclassified(
            file,
            text,
            range,
            "the CommonJS assignment does not identify a static set of exported names",
        );
    }
    for range in exports.declarations {
        judged.site(
            file,
            text,
            range,
            |span, line_text| SitePlace::Declaration { span, line_text },
            ProbeClass::PublicExport { consumers: None },
        );
    }
}
