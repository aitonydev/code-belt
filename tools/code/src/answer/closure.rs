use std::collections::{BTreeMap, BTreeSet};

use ait_core::{Outcome, Whole};
use code_contract::{
    ClosureCertificate, ClosureConfiguration, ClosurePartition, ClosureVerdict, Gap, Origin, Reach, ReachAnswer, ReachOutcome,
    WorkspacePath,
};
use serde::Serialize;

use crate::question::{Ending, answer_failed};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) struct Target {
    pub(crate) manifest: WorkspacePath,
    pub(crate) root: WorkspacePath,
    pub(crate) name: String,
    pub(crate) kinds: Vec<String>,
    pub(crate) edition: String,
    pub(crate) required_features: Vec<String>,
}

impl Target {
    pub(crate) fn is(&self, kind: &str) -> bool {
        self.kinds.iter().any(|known| known == kind)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) enum Relation {
    ModuleDependencies,
    SymbolReferences,
    ProcessLaunch,
}

impl Relation {
    const fn name(self) -> &'static str {
        match self {
            Self::ModuleDependencies => "module dependencies",
            Self::SymbolReferences => "symbol references",
            Self::ProcessLaunch => "process launch",
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) struct Partition {
    pub(crate) target: Target,
    pub(crate) before: bool,
    pub(crate) relation: Relation,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Scope {
    pub(crate) question: String,
    pub(crate) snapshot: String,
    pub(crate) configuration: ClosureConfiguration,
}

impl Scope {
    pub(crate) fn reach(request: &Reach, answer: &ReachAnswer, cargo_features: String) -> Result<Self, Ending> {
        let question = serde_json::to_vec(request).map_err(|error| answer_failed(error.to_string()))?;
        Ok(Self {
            question: blake3::hash(&question).to_hex().to_string(),
            snapshot: answer.basis.snapshot.clone(),
            configuration: ClosureConfiguration { cargo_features },
        })
    }
}

pub(crate) struct Builder {
    scope: Scope,
    required: BTreeSet<Partition>,
    discharged: BTreeMap<Partition, Discharge>,
}

pub(crate) struct Discharge {
    pub(crate) origin: Origin,
    pub(crate) verdict: ClosureVerdict,
}

impl Builder {
    pub(crate) const fn new(scope: Scope, required: BTreeSet<Partition>) -> Self {
        Self { scope, required, discharged: BTreeMap::new() }
    }

    pub(crate) fn discharge(&mut self, scope: &Scope, partition: Partition, evidence: Discharge) {
        if self.scope == *scope && self.required.contains(&partition) {
            self.discharged.insert(partition, evidence);
        }
    }

    pub(crate) fn reach(self, mut answer: ReachAnswer, population: u32, mut gaps: Vec<Gap>) -> Result<ReachOutcome, Ending> {
        gaps.extend(
            self.required
                .iter()
                .filter(|partition| !self.discharged.contains_key(*partition))
                .map(missing),
        );
        if !gaps.is_empty() {
            return Ok(Outcome::settle(answer, population, gaps));
        }
        answer.closure = Some(self.certificate()?);
        Ok(Outcome::Answered { value: answer, coverage: Whole { population } })
    }

    fn certificate(self) -> Result<ClosureCertificate, Ending> {
        let inventory = serde_json::to_vec(&self.required)
            .map(|bytes| blake3::hash(&bytes).to_hex().to_string())
            .map_err(|error| answer_failed(error.to_string()))?;
        Ok(ClosureCertificate {
            question: self.scope.question,
            snapshot: self.scope.snapshot,
            configuration: self.scope.configuration,
            inventory,
            partitions: self.discharged.into_iter().map(closure_partition).collect(),
        })
    }
}

pub(crate) fn reach_without_rust(answer: ReachAnswer, population: u32, gaps: Vec<Gap>) -> ReachOutcome {
    Outcome::settle(answer, population, gaps)
}

fn missing(partition: &Partition) -> Gap {
    let target = &partition.target;
    crate::answer::no_verdict(
        target.root.clone(),
        Vec::new(),
        format!(
            "{} evidence is missing for Cargo target {} in {} {} the change",
            partition.relation.name(),
            target.name,
            target.manifest,
            if partition.before { "before" } else { "after" },
        ),
    )
}

fn closure_partition((partition, discharge): (Partition, Discharge)) -> ClosurePartition {
    let target = partition.target;
    ClosurePartition {
        manifest: target.manifest,
        target: target.name,
        root: target.root,
        kinds: target.kinds,
        edition: target.edition,
        before: partition.before,
        relation: partition.relation.name().to_owned(),
        origin: discharge.origin,
        verdict: discharge.verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_current_witness_discharges_the_inventory() {
        let root = WorkspacePath::parse("tests/observes.rs").expect("a test path");
        let partition = Partition {
            target: Target {
                manifest: WorkspacePath::parse("Cargo.toml").expect("a manifest path"),
                root: root.clone(),
                name: "observes".to_owned(),
                kinds: vec!["test".to_owned()],
                edition: "2024".to_owned(),
                required_features: Vec::new(),
            },
            before: false,
            relation: Relation::ProcessLaunch,
        };
        let scope = Scope {
            question: "file-change".to_owned(),
            snapshot: "selected-bytes".to_owned(),
            configuration: ClosureConfiguration { cargo_features: "default".to_owned() },
        };
        let (answer, origin) = serde_json::from_value::<(ReachAnswer, Origin)>(json!([
            {"changed": [], "reached": [], "tests": [root], "limits": [], "snapshot": scope.snapshot},
            {"source": "module_graph", "program": {"name": "cargo", "version": "1.100.0"}},
        ]))
        .expect("a partial answer and a Cargo origin");
        for (features, kind, verdict, gap) in [
            ("pcre2", "incomplete", None, Some(&root)),
            ("default", "answered", Some("excluded"), None),
        ] {
            let supplied =
                Scope { configuration: ClosureConfiguration { cargo_features: features.to_owned() }, ..scope.clone() };
            let mut builder = Builder::new(scope.clone(), BTreeSet::from([partition.clone()]));
            builder.discharge(
                &supplied,
                partition.clone(),
                Discharge { origin: origin.clone(), verdict: ClosureVerdict::Excluded },
            );
            let Ok(outcome) = builder.reach(answer.clone(), 1, Vec::new()) else {
                panic!("the coverage outcome could not be built");
            };
            let wire = json!(outcome);
            assert_eq!(wire["kind"], kind);
            assert_eq!(wire["value"]["tests"], json!([root]));
            assert_eq!(
                wire["value"]["closure"]["partitions"][0]["verdict"],
                json!(verdict)
            );
            assert_eq!(wire["coverage"]["gaps"][0]["file"], json!(gap));
        }
    }
}
