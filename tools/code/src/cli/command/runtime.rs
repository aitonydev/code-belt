//! Options and human-readable output for the explicit offline runtime probe.

use std::fmt::Write as _;
use std::path::Path;

use ait_cli::{Call, Settled};
use clap::Args;
use code_contract::{
    ProbeRuntime, RuntimeAnswer, RuntimeComparison, RuntimeEnd, RuntimeGap, RuntimeInput, RuntimeLocal, RuntimeLocalComparison,
    RuntimeLocation, RuntimeObservation, RuntimeOutcome, RuntimeRun, RuntimeSide, RuntimeSite, WorkspacePath,
};

use super::Folder;

#[derive(Args)]
pub(crate) struct RuntimeCommand {
    /// Workspace-relative JSON file of retained MCP debugger runs.
    #[arg(value_parser = WorkspacePath::parse)]
    capture: WorkspacePath,
    /// Key of the selected run in the capture.
    run: String,
    /// Recorded absolute path prefix to remove for provisional source mapping.
    #[arg(long)]
    source_root: Option<String>,
    /// Key of the earlier run to compare.
    #[arg(long)]
    against_run: Option<String>,
    /// JSON file of the earlier run. Defaults to the selected capture.
    #[arg(long, requires = "against_run", value_parser = WorkspacePath::parse)]
    against_capture: Option<WorkspacePath>,
    /// Recorded source prefix for the earlier run. Defaults to the selected source prefix.
    #[arg(long, requires = "against_run")]
    against_source_root: Option<String>,
    /// Local identifiers to compare, up to 16, separated by commas.
    #[arg(long, value_delimiter = ',')]
    watch: Vec<String>,
    #[command(flatten)]
    folder: Folder,
}

impl RuntimeCommand {
    pub(super) fn call(self, call: &Call) -> Settled {
        let baseline = self.against_run.map(|run| RuntimeInput {
            capture: self.against_capture.unwrap_or_else(|| self.capture.clone()),
            run,
            source_root: self.against_source_root,
        });
        let current = RuntimeInput { capture: self.capture, run: self.run, source_root: self.source_root };
        let request = ProbeRuntime { current, baseline, watch: self.watch };
        settle(call, &request, self.folder.workspace.as_deref())
    }
}

pub(super) fn settle(call: &Call, request: &ProbeRuntime, workspace: Option<&Path>) -> Settled {
    let workspace = workspace.unwrap_or_else(|| Path::new("."));
    let outcome = crate::runtime::probe(request, workspace, || call.cancelled().is_cancelled());
    call.settle(&outcome, |outcome| text(outcome, &request.watch))
}

fn text(outcome: &RuntimeOutcome, watch: &[String]) -> String {
    let (heading, value, gaps) = match outcome {
        RuntimeOutcome::Answered { value, .. } => ("", value, &[][..]),
        RuntimeOutcome::Incomplete { value, coverage } => ("Incomplete runtime evidence\n", value, coverage.gaps()),
        RuntimeOutcome::Refused { refusal } => return format!("refused: {refusal}"),
        RuntimeOutcome::Cancelled {} => return "cancelled".to_owned(),
        RuntimeOutcome::Unavailable { missing } => return missing.to_string(),
    };
    let mut out = String::from(heading);
    answer_text(&mut out, value, watch);
    write_gaps(&mut out, gaps);
    out.truncate(out.trim_end_matches('\n').len());
    out
}

fn write_gaps(out: &mut String, gaps: &[RuntimeGap]) {
    if gaps.is_empty() {
        return;
    }
    out.push_str("Gaps\n");
    for gap in gaps {
        let at = gap
            .at
            .as_ref()
            .map_or_else(String::new, |place| format!(" at {}", location(place)));
        let _ = writeln!(out, "  {}{at}: {}", side(gap.run), gap.reason);
    }
}

fn answer_text(out: &mut String, answer: &RuntimeAnswer, watch: &[String]) {
    if let Some(baseline) = &answer.baseline {
        run(out, "Baseline", baseline, watch);
    }
    run(out, "Current", &answer.current, watch);
    for pair in &answer.comparisons {
        paired(out, pair, watch);
    }
    out.push_str("Retained replies only. Source paths are provisional. Build identity and binding windows are unverified.\n");
}

fn paired(out: &mut String, pair: &RuntimeComparison, watch: &[String]) {
    let change = if pair.same_observation_kind {
        "same observation kind"
    } else {
        "different observation kind"
    };
    let _ = writeln!(out, "Pair {}: {change}", location(&pair.at));
    for (name, state) in watch.iter().zip(&pair.locals) {
        let words = match state {
            RuntimeLocalComparison::SameDisplay => "same display",
            RuntimeLocalComparison::DifferentDisplay => "different display",
            RuntimeLocalComparison::Unknown => "comparison unknown",
        };
        let _ = writeln!(out, "  {name}: {words}");
    }
}

fn run(out: &mut String, label: &str, run: &RuntimeRun, watch: &[String]) {
    let end = match run.end {
        RuntimeEnd::NormalExit => "normal exit",
        RuntimeEnd::FailedExit => "failed exit",
        RuntimeEnd::Unknown => "exit unknown",
    };
    let _ = writeln!(out, "{label} run ({end})");
    for site in &run.sites {
        write_site(out, site, watch);
    }
}

fn write_site(out: &mut String, site: &RuntimeSite, watch: &[String]) {
    let _ = write!(out, "  {}: ", location(&site.requested));
    match &site.observation {
        RuntimeObservation::Hit { actual, caller, locals } => hit(out, actual, caller.as_ref(), watch, locals),
        RuntimeObservation::VerifiedZero {} => out.push_str("verified zero in the recorded breakpoint scope\n"),
        RuntimeObservation::Unbound {} => out.push_str("unbound\n"),
        RuntimeObservation::Unresolved {} => out.push_str("unresolved\n"),
    }
    if let Some(bound) = site
        .bound
        .as_ref()
        .filter(|bound| *bound != &site.requested)
    {
        let _ = writeln!(
            out,
            "    adapter placed the breakpoint at {}",
            location(bound)
        );
    }
}

fn hit(
    out: &mut String,
    actual: &RuntimeLocation,
    caller: Option<&RuntimeLocation>,
    watch: &[String],
    locals: &[RuntimeLocal],
) {
    let _ = writeln!(out, "hit at {}", location(actual));
    if let Some(caller) = caller {
        let _ = writeln!(out, "    caller at {}", location(caller));
    }
    for (name, state) in watch.iter().zip(locals) {
        let _ = writeln!(out, "    {name}: {}", local(*state));
    }
}

fn location(at: &RuntimeLocation) -> String {
    at.file.as_ref().map_or_else(
        || format!("unmapped line {}", at.line),
        |file| format!("{}:{}", file.as_str(), at.line),
    )
}

const fn local(local: RuntimeLocal) -> &'static str {
    match local {
        RuntimeLocal::Recorded => "display recorded",
        RuntimeLocal::Missing => "missing",
        RuntimeLocal::Ambiguous => "ambiguous",
    }
}

const fn side(side: RuntimeSide) -> &'static str {
    match side {
        RuntimeSide::Current => "current run",
        RuntimeSide::Baseline => "baseline run",
    }
}
