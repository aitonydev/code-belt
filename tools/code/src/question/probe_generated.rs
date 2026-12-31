//! Reports the evidence for a generated projection in the selected package or Convex scope.

use std::collections::BTreeMap;

use code_contract::{
    EvidenceSource, GeneratedEvidenceReason, Limit, Origin, ProbeClass, ProbeGap, ProbeSite, Provider, Refusal, SitePlace,
    WorkspacePath,
};

use super::Ending;
use super::probe::Judged;
use super::snapshot::combine;
use crate::{Code, conventions::generated, workspace::Digests};

impl Code {
    pub(super) fn judge_generated(&self, scope: Option<&WorkspacePath>, stop: &dyn Fn() -> bool) -> Result<Judged, Ending> {
        if let Some(scope) = scope
            && !self
                .workspace
                .join(scope.as_str())
                .canonicalize()
                .is_ok_and(|path| path.starts_with(&self.workspace))
        {
            return Err(Refusal::TargetFileNotRead {
                file: scope.clone(),
                reason: "no file or folder with this path is inside the workspace".to_owned(),
            }
            .into());
        }
        let (maps, gaps) = generated::convex_module_maps(&self.workspace, scope, stop);
        let mut judged = Judged::begin(
            BTreeMap::new(),
            gaps.into_iter()
                .map(|gap| ProbeGap::Source { gap })
                .collect(),
        );
        judged.limits.push(Limit::OtherGeneratedProjections);
        for map in maps {
            Ending::check_stop(stop)?;
            self.judge_module_map(map, &mut judged, stop)?;
        }
        Ending::check_stop(stop)?;
        judged.examined.sort();
        judged
            .sites
            .sort_by(|left, right| left.file.cmp(&right.file));
        Ok(judged)
    }

    fn judge_module_map(&self, map: generated::ModuleMap, judged: &mut Judged, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let owner = map.owner;
        let (artifact, reason) = match map.artifact {
            Ok(output) => match self.read_module_map(&owner, &output, judged, stop) {
                Ok((site, read)) => {
                    combine(&mut judged.read, read)?;
                    judged.sites.push(site);
                    return Ok(());
                }
                Err(reason) => (Some(output), reason),
            },
            Err(reason) => (None, reason),
        };
        judged
            .gaps
            .push(ProbeGap::GeneratedEvidence { owner, artifact, reason });
        Ok(())
    }

    fn read_module_map(
        &self,
        owner: &WorkspacePath,
        output: &WorkspacePath,
        judged: &mut Judged,
        stop: &dyn Fn() -> bool,
    ) -> Result<(ProbeSite, Digests), GeneratedEvidenceReason> {
        let text = generated::output_text(&self.workspace, output)?;
        let digest = blake3::hash(text.as_bytes());
        judged.examined.push(output.clone());
        judged.read.insert(output.clone(), digest);
        let (subject, freshness, read) = generated::read(&self.workspace, owner, output, digest, stop)?;
        let origin = Origin {
            source: EvidenceSource::ConventionSource,
            program: Provider { name: "convex-api-module-map".to_owned(), version: subject.version.clone() },
        };
        let site = ProbeSite {
            file: output.clone(),
            place: SitePlace::Module {},
            class: ProbeClass::GeneratedFreshness { subject, freshness },
            origin,
        };
        Ok((site, read))
    }
}
