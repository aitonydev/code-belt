//! Reach over a rust-analyzer project already supplied with its sysroot and configuration.

use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;

use code_contract::{
    AnswerBasis, ChangeSet, ClosureVerdict, EvidenceSource, Gap, Origin, Reach, ReachAnswer, ReachDepth, ReachOutcome, Reached,
    ReachedVia, Refusal, WorkspacePath,
};

use super::{Changes, Inventory, Start, leave_out, settle, tests};
use crate::Code;
use crate::answer::closure::{Discharge, Partition, Relation};
use crate::graph::rust::metadata::{Receipt, ResolvedTargets};
use crate::provider::Language;
use crate::provider::rust_project::{FILE, Project};
use crate::question::{Ending, answer_failed, verify_inputs};
use crate::workspace::{self, Digests, Sources};

pub(super) fn read(code: &Code, request: &Reach, stop: &dyn Fn() -> bool) -> Result<Option<ReachOutcome>, Ending> {
    let files = match &request.change {
        ChangeSet::Symbol { file, .. } => std::slice::from_ref(file),
        ChangeSet::Files { files } => files.as_slice(),
        _ => &[],
    };
    let Some(anchor) = files.first().filter(|_| {
        files
            .iter()
            .all(|file| Language::of(Path::new(file.as_str())) == Some(Language::Rust))
    }) else {
        return Ok(None);
    };
    let Some(project) = Project::read(code.workspace()).map_err(answer_failed)? else {
        return Ok(None);
    };
    let project = Arc::new(project);
    let before = workspace::capture(code.workspace(), stop);
    let inventory = inventory(code, &project, before.as_ref());
    code.rust_project.replace(Some(Arc::clone(&project)));
    let selected = Selection::read(code, request, stop);
    code.rust_project.take();
    let selected = selected?;
    if !Project::current(code.workspace(), Some(project.digest)) {
        let file = WorkspacePath::parse(FILE).map_err(|error| answer_failed(error.to_string()))?;
        return Err(Refusal::SnapshotChanged { file }.into());
    }
    let bound = before.as_ref().map_or_default(workspace::snapshot_name);
    let drift = verify_inputs(code.workspace(), anchor, before, stop)?;
    let snapshot = blake3::hash(format!("{bound}:{}", project.digest).as_bytes())
        .to_hex()
        .to_string();
    selected
        .answer(request, anchor, &project, inventory, snapshot, drift)
        .map(Some)
}

fn inventory(code: &Code, project: &Project, observed: Option<&Digests>) -> Result<ResolvedTargets, String> {
    let observed = observed.ok_or("the workspace input inventory could not be read")?;
    let receipt = project
        .cargo_inventory
        .as_ref()
        .ok_or("the configured project has no independent Cargo target inventory")?;
    let receipt = <Receipt as serde::Deserialize>::deserialize(receipt).map_err(|error| error.to_string())?;
    receipt.targets(code.workspace(), observed)
}

struct Selection {
    changes: Changes,
    sources: Sources,
    reached: Vec<Reached>,
    origin: Origin,
    gaps: Vec<Gap>,
}

impl Selection {
    fn read(code: &Code, request: &Reach, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let (mut sources, gaps) = workspace::sources(code.workspace(), None)?;
        let mut changes = Changes::read(code, request, &mut sources, stop)?;
        let (reached, origin) = match &mut changes.start {
            Start::Symbol { referring } => {
                let origin = changes
                    .declarations
                    .first()
                    .ok_or_else(|| answer_failed("the symbol reference answer named no declaration".to_owned()))?
                    .origin
                    .clone();
                (std::mem::take(referring), origin)
            }
            Start::Files => {
                let declarations = crate::graph::rust::module_declarations(&sources);
                let (reached, program) = code.ask_provider(Language::Rust, stop, |provider| {
                    provider.module_references(&changes.files, declarations, &sources, stop)
                })?;
                (
                    reached
                        .into_iter()
                        .map(|at| Reached { via: ReachedVia::Reference { at }, depth: NonZeroU32::MIN, before: false })
                        .collect(),
                    Origin { source: EvidenceSource::LanguageProvider, program },
                )
            }
        };
        Ok(Self { changes, sources, reached, origin, gaps })
    }

    fn answer(
        mut self,
        request: &Reach,
        anchor: &WorkspacePath,
        project: &Project,
        inventory: Result<ResolvedTargets, String>,
        snapshot: String,
        drift: Option<Gap>,
    ) -> Result<ReachOutcome, Ending> {
        self.gaps.extend(self.changes.gaps);
        self.gaps.extend(drift);
        let relation = match self.changes.start {
            Start::Files => Relation::ModuleDependencies,
            Start::Symbol { .. } => Relation::SymbolReferences,
        };
        if request.depth == ReachDepth::Transitive {
            self.gaps.push(missing(
                anchor,
                "transitive dependencies were not resolved for this configured Rust project",
            ));
        }
        let candidates = inventory.as_ref().map_or_else(
            |_| self.changes.files.iter().collect(),
            |inventory| inventory.candidate_files(&self.changes.files, self.sources.keys()),
        );
        self.gaps.extend(crate::graph::rust::generated_input_gaps(
            &self.sources,
            candidates.into_iter(),
        ));
        let (coverage, rust_tests) = requirements(
            inventory,
            project,
            anchor,
            relation,
            &self.origin,
            &mut self.gaps,
        );
        let (gaps, left_out) = leave_out(self.gaps, &self.changes.files, true);
        let answer = ReachAnswer {
            changed: self.changes.declarations,
            tests: tests(
                &self.changes.files,
                &self.reached,
                &self.sources,
                &rust_tests,
            ),
            reached: self.reached,
            framework_uses: Vec::new(),
            left_out,
            closure: None,
            basis: AnswerBasis { limits: self.changes.limits, snapshot },
        };
        let population = u32::try_from(self.sources.len()).map_err(|error| answer_failed(error.to_string()))?;
        settle(request, answer, Some(coverage), population, gaps)
    }
}

fn requirements(
    inventory: Result<ResolvedTargets, String>,
    project: &Project,
    anchor: &WorkspacePath,
    relation: Relation,
    origin: &Origin,
    gaps: &mut Vec<Gap>,
) -> (Inventory, BTreeSet<WorkspacePath>) {
    let mut coverage = Inventory {
        anchor: anchor.clone(),
        features: "unverified workspace".to_owned(),
        required: BTreeSet::new(),
        discharged: Vec::new(),
    };
    let mut tests = BTreeSet::new();
    let inventory = match inventory {
        Ok(inventory) => inventory,
        Err(reason) => {
            gaps.push(missing(anchor, &reason));
            return (coverage, tests);
        }
    };
    coverage.features = inventory.features;
    gaps.extend(inventory.gaps);
    let has_binary = inventory.targets.keys().any(|target| target.is("bin"));
    for (target, features) in inventory.targets {
        let test = target.is("test");
        tests.extend(test.then(|| target.root.clone()));
        coverage
            .required
            .extend((has_binary && test).then(|| Partition {
                target: target.clone(),
                before: false,
                relation: Relation::ProcessLaunch,
            }));
        let part = Partition { target, before: false, relation };
        coverage
            .discharged
            .extend(project.covers(&part.target, &features).then(|| {
                (
                    part.clone(),
                    Discharge { origin: origin.clone(), verdict: ClosureVerdict::Resolved },
                )
            }));
        coverage.required.insert(part);
    }
    (coverage, tests)
}

fn missing(file: &WorkspacePath, reason: &str) -> Gap {
    crate::answer::no_verdict(file.clone(), Vec::new(), reason.to_owned())
}
