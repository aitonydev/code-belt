//! The class and source of one probe site in the command-line answer.

use std::collections::BTreeMap;

use code_contract::{CrossingSource, ProbeClass, ProbeSite, SitePlace, WorkspacePath};

/// The first *displayed* module in each component. Its first member may be outside the scope.
type Printed<'a> = BTreeMap<&'a [WorkspacePath], &'a WorkspacePath>;

pub(super) fn site_line<'a>(site: &'a ProbeSite, cycles: &mut Printed<'a>) -> String {
    let (SitePlace::Declaration { span, line_text } | SitePlace::Expression { span, line_text }) = &site.place else {
        return module_site_line(site, cycles);
    };
    let line = format!("  {}:{}  {}", site.file, span.start(), line_text.as_str());
    let detail = match &site.class {
        ProbeClass::Validated { source } | ProbeClass::Asserted { source } | ProbeClass::Unchecked { source } => {
            source_words(*source).to_owned()
        }
        ProbeClass::InjectionToken { token } => format!("token {token:?}"),
        ProbeClass::PublicExport { consumers: Some(consumers) } => {
            let files: Vec<_> = consumers.iter().map(WorkspacePath::as_str).collect();
            format!("{} consumer(s) [{}]", files.len(), files.join(", "))
        }
        ProbeClass::PublicExport { consumers: None }
        | ProbeClass::Coupling { .. }
        | ProbeClass::UnusedDeclaration { .. }
        | ProbeClass::UnusedFile {}
        | ProbeClass::UnreachedByTests { .. }
        | ProbeClass::FrameworkUse { .. }
        | ProbeClass::GeneratedFreshness { .. } => return line,
    };
    format!("{line}  — {detail}")
}

fn module_site_line<'a>(site: &'a ProbeSite, cycles: &mut Printed<'a>) -> String {
    match &site.class {
        ProbeClass::Coupling { incoming, outgoing, cycle_members } => {
            coupling_line(&site.file, incoming, outgoing, cycle_members, cycles)
        }
        ProbeClass::FrameworkUse { framework } => format!("  {} reached by {framework}", site.file),
        ProbeClass::GeneratedFreshness { subject, freshness } => {
            format!(
                "  {}  {freshness} (owner {}, generator version {})",
                site.file, subject.owner, subject.version
            )
        }
        _ => format!("  {}", site.file),
    }
}

fn coupling_line<'a>(
    file: &'a WorkspacePath,
    incoming: &[WorkspacePath],
    outgoing: &[WorkspacePath],
    cycle_members: &'a [WorkspacePath],
    cycles: &mut Printed<'a>,
) -> String {
    let (fan_in, fan_out) = (incoming.len(), outgoing.len());
    let total = fan_in + fan_out;
    let instability = if total == 0 {
        "undefined".to_owned()
    } else {
        format!("{fan_out}/{total}")
    };
    let first = cycles.entry(cycle_members).or_insert(file);
    let cycle = if cycle_members.is_empty() || *first == file {
        let members = cycle_members
            .iter()
            .map(WorkspacePath::as_str)
            .collect::<Vec<_>>();
        format!("cycle members [{}]", members.join(", "))
    } else {
        format!("same cycle as {first}")
    };
    format!("  {file}  fan-in {fan_in}, fan-out {fan_out}, instability {instability}, {cycle}")
}

const fn source_words(source: CrossingSource) -> &'static str {
    match source {
        CrossingSource::JsonParse => "JSON.parse",
        CrossingSource::ResponseJson => "a json() method",
        CrossingSource::EnvironmentVariable => "process.env",
    }
}
