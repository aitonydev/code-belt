//! Explicit offline debugger evidence. The only effect is reading an admitted capture file.

mod capture;
mod observation;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use code_contract::{
    ProbeRuntime, RuntimeAnswer, RuntimeComparison, RuntimeEnd, RuntimeGap, RuntimeGapReason, RuntimeInput, RuntimeLimit,
    RuntimeLocalComparison, RuntimeLocation, RuntimeObservation, RuntimeOutcome, RuntimeRefusal, RuntimeSide,
};

use self::capture::Replies;
use self::observation::{Display, Run, Site};

const MAX_CAPTURE: u64 = 1024 * 1024;

pub(crate) fn probe(request: &ProbeRuntime, workspace: &Path, stopped: impl Fn() -> bool) -> RuntimeOutcome {
    match answer(request, workspace, stopped) {
        Ok(outcome) => outcome,
        Err(refusal) => RuntimeOutcome::Refused { refusal },
    }
}

fn answer(request: &ProbeRuntime, workspace: &Path, stopped: impl Fn() -> bool) -> Result<RuntimeOutcome, RuntimeRefusal> {
    check_watch(&request.watch)?;
    if stopped() {
        return Ok(RuntimeOutcome::Cancelled {});
    }
    let workspace = workspace
        .canonicalize()
        .map_err(|_| RuntimeRefusal::Workspace {})?;
    if !workspace.is_dir() {
        return Err(RuntimeRefusal::Workspace {});
    }
    check_selection(&request.current, RuntimeSide::Current)?;
    let current_bytes = read_capture(&workspace, &request.current, RuntimeSide::Current)?;
    let current = capture::decode(&current_bytes, &request.current.run, RuntimeSide::Current)?;
    let baseline = request
        .baseline
        .as_ref()
        .map(|input| read_baseline(&workspace, &request.current, &current_bytes, input))
        .transpose()?;
    if stopped() {
        return Ok(RuntimeOutcome::Cancelled {});
    }
    project(request, &current, baseline.as_ref())
}

fn read_baseline(
    workspace: &Path,
    current: &RuntimeInput,
    current_bytes: &[u8],
    baseline: &RuntimeInput,
) -> Result<Replies, RuntimeRefusal> {
    let side = RuntimeSide::Baseline;
    check_selection(baseline, side)?;
    if baseline.capture == current.capture {
        return capture::decode(current_bytes, &baseline.run, side);
    }
    let bytes = read_capture(workspace, baseline, side)?;
    capture::decode(&bytes, &baseline.run, side)
}

fn read_capture(workspace: &Path, input: &RuntimeInput, side: RuntimeSide) -> Result<Vec<u8>, RuntimeRefusal> {
    use crate::workspace::FileState;

    let not_read = RuntimeRefusal::CaptureNotRead { run: side };
    let (mut file, declared_length) = crate::workspace::open_input(workspace, &input.capture).map_err(|_| not_read)?;
    if declared_length > MAX_CAPTURE {
        return Err(RuntimeRefusal::CaptureTooLarge { run: side });
    }
    let before = FileState::of(&file.metadata().map_err(|_| not_read)?);
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_CAPTURE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| not_read)?;
    if !u64::try_from(bytes.len()).is_ok_and(|actual_length| actual_length <= MAX_CAPTURE) {
        return Err(RuntimeRefusal::CaptureTooLarge { run: side });
    }
    if FileState::of(&file.metadata().map_err(|_| not_read)?) != before {
        return Err(RuntimeRefusal::CaptureChanged { run: side });
    }
    Ok(bytes)
}

fn check_selection(input: &RuntimeInput, side: RuntimeSide) -> Result<(), RuntimeRefusal> {
    let invalid_root = input.source_root.as_deref().is_some_and(|root| {
        !root.starts_with('/')
            || root.trim_end_matches('/').is_empty()
            || root.len() > 512
            || root.split('/').any(|part| matches!(part, "." | ".."))
            || root.chars().any(char::is_control)
    });
    if input.run.is_empty() || input.run.len() > 128 || input.run.chars().any(char::is_control) || invalid_root {
        return Err(RuntimeRefusal::InvalidSelection { run: side });
    }
    Ok(())
}

fn check_watch(watch: &[String]) -> Result<(), RuntimeRefusal> {
    if watch.len() > 16
        || !watch.iter().all(|name| identifier(name))
        || watch.iter().collect::<BTreeSet<_>>().len() != watch.len()
    {
        return Err(RuntimeRefusal::InvalidWatch {});
    }
    Ok(())
}

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$'))
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
}

fn project(request: &ProbeRuntime, current: &Replies, baseline: Option<&Replies>) -> Result<RuntimeOutcome, RuntimeRefusal> {
    let source_root = request.current.source_root.as_deref();
    let current = observation::observe(current, source_root, RuntimeSide::Current, &request.watch)?;
    let baseline = baseline
        .zip(request.baseline.as_ref())
        .map(|(replies, input)| {
            let baseline_root = input.source_root.as_deref().or(source_root);
            observation::observe(
                replies,
                baseline_root,
                RuntimeSide::Baseline,
                &request.watch,
            )
        })
        .transpose()?;
    let mut gaps = gaps(&current, RuntimeSide::Current);
    let comparisons = baseline.as_ref().map_or_else(Vec::new, |baseline| {
        gaps.extend(self::gaps(baseline, RuntimeSide::Baseline));
        compare(&current, baseline, &mut gaps)
    });
    let population = current.sites.len() + baseline.as_ref().map_or(0, |run| run.sites.len());
    let value = RuntimeAnswer {
        current: current.report(),
        baseline: baseline.as_ref().map(Run::report),
        comparisons,
        limits: vec![
            RuntimeLimit::RetainedRepliesOnly,
            RuntimeLimit::SourceAndArtifactIdentityUnverified,
            RuntimeLimit::BreakpointScopeOnly,
            RuntimeLimit::BindingWindowUnverified,
            RuntimeLimit::LocalDisplaysOnly,
        ],
    };
    let population = u32::try_from(population).map_err(|_| RuntimeRefusal::TooManySites { run: RuntimeSide::Current })?;
    Ok(RuntimeOutcome::settle(value, population, gaps))
}

fn gaps(run: &Run<'_>, side: RuntimeSide) -> Vec<RuntimeGap> {
    let exit = match run.end {
        RuntimeEnd::Unknown => Some(RuntimeGapReason::ExitUnknown),
        RuntimeEnd::FailedExit => Some(RuntimeGapReason::ExitFailed),
        RuntimeEnd::NormalExit => None,
    };
    let no_sites = run
        .sites
        .is_empty()
        .then_some(RuntimeGapReason::NoBreakpointEvidence);
    let mut gaps: Vec<_> = [exit, no_sites]
        .into_iter()
        .flatten()
        .map(|reason| RuntimeGap { run: side, at: None, reason })
        .collect();
    for site in &run.sites {
        gaps.extend(
            site.gaps()
                .map(|reason| RuntimeGap { run: side, at: Some(site.report.requested.clone()), reason }),
        );
    }
    gaps
}

fn gap(gaps: &mut Vec<RuntimeGap>, run: RuntimeSide, at: Option<&RuntimeLocation>, reason: RuntimeGapReason) {
    gaps.push(RuntimeGap { run, at: at.cloned(), reason });
}

fn compare(current: &Run<'_>, baseline: &Run<'_>, gaps: &mut Vec<RuntimeGap>) -> Vec<RuntimeComparison> {
    let current = mapped_sites(current);
    let baseline = mapped_sites(baseline);
    let mut comparisons = Vec::new();
    for (at, site) in &current {
        match baseline.get(at) {
            Some(before) => comparisons.push(compare_site(at, before, site)),
            None => gap(
                gaps,
                RuntimeSide::Current,
                Some(at),
                RuntimeGapReason::NoPairedSite,
            ),
        }
    }
    for at in baseline
        .keys()
        .copied()
        .filter(|at| !current.contains_key(at))
    {
        gap(
            gaps,
            RuntimeSide::Baseline,
            Some(at),
            RuntimeGapReason::NoPairedSite,
        );
    }
    comparisons
}

fn mapped_sites<'run, 'reply>(run: &'run Run<'reply>) -> BTreeMap<&'run RuntimeLocation, &'run Site<'reply>> {
    run.sites
        .iter()
        .filter_map(|site| {
            let at = &site.report.requested;
            at.file.is_some().then_some((at, site))
        })
        .collect()
}

fn compare_site(at: &RuntimeLocation, before: &Site<'_>, after: &Site<'_>) -> RuntimeComparison {
    let left = &before.report.observation;
    let right = &after.report.observation;
    let comparable = match (left, right) {
        (RuntimeObservation::Hit { actual: lhs, .. }, RuntimeObservation::Hit { actual: rhs, .. }) => {
            lhs.file.is_some() && lhs == rhs
        }
        _ => false,
    };
    let locals = if comparable {
        before
            .displays
            .iter()
            .zip(&after.displays)
            .map(|(lhs, rhs)| compare_display(lhs, rhs))
            .collect()
    } else {
        Vec::new()
    };
    RuntimeComparison {
        at: at.clone(),
        same_observation_kind: std::mem::discriminant(left) == std::mem::discriminant(right),
        locals,
    }
}

fn compare_display(before: &Display<'_>, after: &Display<'_>) -> RuntimeLocalComparison {
    match (before, after) {
        (Display::Recorded(before), Display::Recorded(after)) if before == after => RuntimeLocalComparison::SameDisplay,
        (Display::Recorded(_), Display::Recorded(_)) => RuntimeLocalComparison::DifferentDisplay,
        _ => RuntimeLocalComparison::Unknown,
    }
}
