//! Static test evidence. A module path alone cannot establish coverage of a declaration.

use std::collections::{BTreeSet, HashSet};

use ait_core::Outcome;
use code_contract::{EvidenceSource, FileRole, Limit, Origin, ProbeClass, ProbeGap, ProbeSite, SitePlace, WorkspacePath};

use super::Ending;
use super::probe::Judged;
use super::snapshot::combine;
use super::unused::DeclarationQuestion;
use crate::Code;
use crate::answer::Declared;
use crate::graph::TestPaths;

impl Code {
    pub(super) fn judge_test_reach(
        &self,
        view: &crate::workspace::View,
        scope: Option<&WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Judged, Ending> {
        let mut paths = TestPaths::read(view, stop)?;
        let (files, live) = self.judge_declarations(
            view,
            scope,
            DeclarationQuestion::TestReach,
            stop,
            view.sources(scope, stop)?,
        )?;
        let mut read = live.read;
        combine(&mut read, std::mem::take(&mut paths.read))?;
        let mut limits: BTreeSet<_> = TestPaths::limits().into_iter().collect();
        let mut gaps: Vec<_> = live
            .gaps
            .into_iter()
            .chain(paths.gaps.iter().cloned())
            .map(|gap| ProbeGap::Source { gap })
            .collect();
        let mut sites = Vec::new();
        for declaration in live.judged {
            classify(declaration, &paths, &mut sites, &mut gaps, &mut limits);
        }
        let mut seen = HashSet::new();
        gaps.retain(|gap| seen.insert(gap.clone()));
        Ok(Judged {
            examined: files
                .into_keys()
                .filter(|file| FileRole::of(file) == FileRole::Product)
                .collect(),
            sites,
            limits: limits.into_iter().collect(),
            read,
            gaps,
        })
    }
}

fn classify(
    declaration: Declared,
    paths: &TestPaths,
    sites: &mut Vec<ProbeSite>,
    gaps: &mut Vec<ProbeGap>,
    limits: &mut BTreeSet<Limit>,
) {
    let call = match &declaration.refs {
        Outcome::Answered { value, .. } => value,
        Outcome::Incomplete { coverage, .. } => {
            gaps.extend(
                coverage
                    .gaps()
                    .iter()
                    .cloned()
                    .map(|gap| ProbeGap::Source { gap }),
            );
            return;
        }
        _ => {
            gaps.push(unclassified(
                &declaration,
                "the provider gave no complete reference verdict",
            ));
            return;
        }
    };
    limits.extend(call.limits.iter().cloned());
    if call
        .consumers
        .iter()
        .any(|file| FileRole::of(file) == FileRole::Test)
        || !paths.gaps.is_empty()
    {
        return;
    }
    if may_be_reached(call, declaration.declaration.span.file(), paths) {
        gaps.push(unclassified(
            &declaration,
            "a test can reach a file for this declaration, but that path does not identify a tested symbol",
        ));
        return;
    }
    sites.push(ProbeSite {
        file: declaration.declaration.span.file().clone(),
        place: SitePlace::Declaration { span: declaration.declaration.span, line_text: declaration.declaration.line_text },
        class: ProbeClass::UnreachedByTests { name: declaration.name },
        origin: Origin { source: EvidenceSource::LanguageProvider, program: call.provider.clone() },
    });
}

fn may_be_reached(value: &crate::answer::Dependencies, declaration_file: &WorkspacePath, paths: &TestPaths) -> bool {
    paths.roots.contains(declaration_file)
        || value.framework
        || value
            .consumers
            .iter()
            .any(|file| paths.reached.contains(file))
}

fn unclassified(declaration: &Declared, reason: &str) -> ProbeGap {
    let span = &declaration.declaration.span;
    ProbeGap::Unclassified { file: span.file().clone(), at: vec![span.start()], reason: reason.to_owned() }
}
