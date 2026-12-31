//! The text of one `probe` for a person: the population it examined, its sites by class, what it
//! could not classify, and the limits and snapshot of the answer.

use std::collections::BTreeMap;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{Probe, ProbeAnswer, ProbeClass, ProbeGap, ProbeOutcome};

mod site;

use self::site::site_line;
use super::closing::limit_words;
use super::{line, section};

/// The text of one `probe`, or the reason it has no answer.
pub(crate) fn probe(workspace: &Path, request: &Probe, outcome: &ProbeOutcome) -> String {
    let (first, value, gaps) = match outcome {
        Outcome::Answered { value, .. } => (
            format!(
                "answered: {} over {} files, all examined",
                value.name.as_str(),
                value.examined.len()
            ),
            value,
            &[][..],
        ),
        Outcome::Incomplete { value, coverage } => (
            format!(
                "incomplete: {} over {} files, {} gaps",
                value.name.as_str(),
                value.examined.len(),
                coverage.gaps().len()
            ),
            value,
            coverage.gaps(),
        ),
        Outcome::Refused { refusal } => return format!("refused: {refusal}"),
        Outcome::Unavailable { missing } => return missing.to_string(),
        Outcome::Cancelled {} => {
            return "cancelled: the question was stopped before it ended".to_owned();
        }
    };
    let mut out = format!("{first}\n");
    line(
        &mut out,
        &format!(
            "scope: workspace {} · {}",
            workspace.display(),
            request
                .scope
                .as_ref()
                .map_or("entire workspace", code_contract::WorkspacePath::as_str)
        ),
    );
    section(
        &mut out,
        "examined files:",
        value.examined.iter().map(|file| format!("  {file}")),
    );
    sites(&mut out, value);
    section(&mut out, "could not classify:", gaps.iter().map(gap_line));
    section(
        &mut out,
        "limits:",
        value
            .basis
            .limits
            .iter()
            .map(|limit| format!("  {}", limit_words(limit))),
    );
    line(&mut out, &format!("snapshot: {}", value.basis.snapshot));
    out.truncate(out.trim_end_matches('\n').len());
    out
}

/// The sites, under one heading for each class, in the order of the answer.
fn sites(out: &mut String, value: &ProbeAnswer) {
    let mut headed: Vec<&str> = Vec::new();
    let mut cycles = BTreeMap::new();
    for site in &value.sites {
        let heading = class_heading(&site.class);
        if !headed.contains(&heading) {
            headed.push(heading);
            line(out, heading);
        }
        line(out, &site_line(site, &mut cycles));
    }
}

const fn class_heading(class: &ProbeClass) -> &'static str {
    match class {
        ProbeClass::Validated { .. } => "crossings that a validator takes:",
        ProbeClass::Asserted { .. } => "crossings that a cast takes, which nothing checks at run time:",
        ProbeClass::Unchecked { .. } => "crossings with no check at the site:",
        ProbeClass::PublicExport { .. } => "names that the file exports:",
        ProbeClass::Coupling { .. } => "module coupling:",
        ProbeClass::UnusedDeclaration { .. } => "unused declarations:",
        ProbeClass::UnusedFile {} => "unused files:",
        ProbeClass::FrameworkUse { .. } => "framework uses:",
        ProbeClass::UnreachedByTests { .. } => "declarations unreached by tests:",
        ProbeClass::InjectionToken { .. } => "string injection tokens:",
        ProbeClass::GeneratedFreshness { .. } => "generated freshness:",
    }
}

fn gap_line(gap: &ProbeGap) -> String {
    let words = match gap {
        ProbeGap::Source { gap } => gap.to_string(),
        ProbeGap::Unclassified { file, reason, .. } => {
            format!("{file}: {reason}")
        }
        ProbeGap::ConsumersNotRead { reason } => reason.clone(),
        ProbeGap::GeneratedEvidence { owner, artifact, reason } => {
            let path = artifact.as_ref().unwrap_or(owner);
            format!("{path}: {reason}")
        }
    };
    format!("  {words}")
}
