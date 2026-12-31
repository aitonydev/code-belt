//! Settle breakpoint evidence for one recorded launch.

use std::collections::BTreeMap;

use code_contract::{
    RuntimeEnd, RuntimeGapReason, RuntimeLocal, RuntimeLocation, RuntimeObservation, RuntimeRefusal, RuntimeRun, RuntimeSide,
    RuntimeSite, WorkspacePath,
};

use super::capture::{Breakpoint, Frame, Local, LocalList, Location, Replies, Snapshot, Start, State, StopReason, Unhit};

const MAX_SITES: usize = 128;

type Breakpoints<'a> = BTreeMap<Location, BreakpointEvidence<'a>>;

#[derive(Default)]
struct BreakpointEvidence<'a> {
    set: Option<&'a Breakpoint>,
    listed: Option<&'a Breakpoint>,
    unhit: Option<&'a Unhit>,
}

pub(super) enum Display<'a> {
    Recorded(&'a str),
    Unqualified,
    Missing,
    Ambiguous,
}

impl Display<'_> {
    const fn state(&self) -> RuntimeLocal {
        match self {
            Self::Recorded(_) | Self::Unqualified => RuntimeLocal::Recorded,
            Self::Missing => RuntimeLocal::Missing,
            Self::Ambiguous => RuntimeLocal::Ambiguous,
        }
    }
}

pub(super) struct Site<'a> {
    pub(super) report: RuntimeSite,
    pub(super) displays: Vec<Display<'a>>,
}

pub(super) struct Run<'a> {
    pub(super) end: RuntimeEnd,
    pub(super) sites: Vec<Site<'a>>,
}

impl Run<'_> {
    pub(super) fn report(&self) -> RuntimeRun {
        RuntimeRun { end: self.end, sites: self.sites.iter().map(|site| site.report.clone()).collect() }
    }
}

struct Launch<'a> {
    end: RuntimeEnd,
    at: Option<&'a Location>,
    unhit: &'a [Unhit],
    snapshot: Option<&'a Snapshot>,
    locals: Option<&'a LocalList>,
}

impl<'a> Launch<'a> {
    fn read(replies: &'a Replies, side: RuntimeSide) -> Result<Self, RuntimeRefusal> {
        let start = &replies.start_debugging;
        let data = start.data.as_ref();
        let at = agree(
            start.location.as_ref(),
            data.and_then(|data| data.location.as_ref()),
            side,
        )?;
        let exit = agree(
            start.exit_code.as_ref(),
            data.and_then(|data| data.exit_code.as_ref()),
            side,
        )?;
        let unhit = agree(
            start.unhit_breakpoints.as_ref(),
            data.and_then(|data| data.unhit_breakpoints.as_ref()),
            side,
        )?;
        if (exit.is_some() || unhit.is_some()) && (matches!(start.state, Some(State::Paused)) || breakpoint_reason(start)) {
            return Err(RuntimeRefusal::ConflictingReplies { run: side });
        }
        let end = end(start, exit);
        let top = start
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.frames.first())
            .and_then(Frame::location);
        let at = at.filter(|at| {
            breakpoint_stop(start) && !replies.has_function_breakpoints() && top.as_ref().is_none_or(|top| top == *at)
        });
        let snapshot = start.snapshot.as_ref().filter(|_| top.as_ref() == at);
        let locals = replies.locals_at_launch();
        Ok(Self { end, at, unhit: unhit.map_or(&[], Vec::as_slice), snapshot, locals })
    }

    fn displays(&self, watch: &[String]) -> Vec<Display<'a>> {
        let listed = self.locals.filter(|locals| {
            let frame = locals.frame.as_ref().and_then(Frame::location);
            locals.success && frame.as_ref() == self.at
        });
        let trustworthy =
            listed.is_some_and(|list| list.note.is_none() && list.truncation.is_none() && list.redaction.is_none());
        let snapshot = self
            .snapshot
            .filter(|snapshot| snapshot.note.is_none() && snapshot.truncation.is_none());
        let corroborating = snapshot
            .filter(|_| trustworthy)
            .and_then(|snapshot| snapshot.locals.as_ref());
        let variables = listed.and_then(|locals| locals.variables.as_deref());
        let inline = self.snapshot.and_then(|snapshot| snapshot.locals.as_ref());
        watch
            .iter()
            .map(|name| {
                let flat = inline.and_then(|locals| locals.get(name));
                match variables {
                    // The flat snapshot anchors the text to the stop. The structured reply is
                    // needed to check for shadowing, expandable values and clipped displays.
                    Some(variables) => listed_local(
                        variables,
                        name,
                        corroborating.and_then(|locals| locals.get(name)),
                    ),
                    None if flat.is_some() => Display::Unqualified,
                    None => Display::Missing,
                }
            })
            .collect()
    }
}

const fn end(start: &Start, exit: Option<&i32>) -> RuntimeEnd {
    match (start.success, &start.state, exit) {
        (true, Some(State::Stopped), Some(0)) => RuntimeEnd::NormalExit,
        (true, Some(State::Stopped), Some(_)) => RuntimeEnd::FailedExit,
        _ => RuntimeEnd::Unknown,
    }
}

fn breakpoint_stop(start: &Start) -> bool {
    start.success && matches!(start.state, Some(State::Paused)) && breakpoint_reason(start)
}

fn breakpoint_reason(start: &Start) -> bool {
    start
        .data
        .as_ref()
        .is_some_and(|data| matches!(data.reason, Some(StopReason::Breakpoint)))
}

fn listed_local<'a>(variables: &'a [Local], name: &str, corroborating: Option<&str>) -> Display<'a> {
    let mut found = variables.iter().filter(|local| local.name == name);
    match (found.next(), found.next()) {
        (Some(_), Some(_)) => Display::Ambiguous,
        (Some(local @ Local { variables_reference: 0, expandable: false, .. }), None) => {
            if !local.truncated && corroborating == Some(local.value.as_str()) {
                Display::Recorded(&local.value)
            } else {
                Display::Unqualified
            }
        }
        _ => Display::Missing,
    }
}

// The debugger duplicates these fields in its envelope and payload. A conflict is evidence of a bad capture.
fn agree<'a, T: PartialEq>(
    outer: Option<&'a T>,
    inner: Option<&'a T>,
    side: RuntimeSide,
) -> Result<Option<&'a T>, RuntimeRefusal> {
    match (outer, inner) {
        (Some(outer), Some(inner)) if outer != inner => Err(RuntimeRefusal::ConflictingReplies { run: side }),
        _ => Ok(outer.or(inner)),
    }
}

fn breakpoints<'a>(replies: &'a Replies, launch: &Launch<'a>, side: RuntimeSide) -> Result<Breakpoints<'a>, RuntimeRefusal> {
    let mut sites: Breakpoints<'a> = replies
        .set_breakpoint
        .iter()
        .map(|set| {
            (
                set.requested(),
                BreakpointEvidence { set: Some(set), ..BreakpointEvidence::default() },
            )
        })
        .collect();
    let listed = replies
        .list_breakpoints
        .iter()
        .filter(|list| list.success)
        .flat_map(|list| &list.breakpoints);
    for breakpoint in listed {
        let evidence = sites.entry(breakpoint.requested()).or_default();
        if evidence.listed.replace(breakpoint).is_some() {
            return Err(RuntimeRefusal::ConflictingReplies { run: side });
        }
    }
    if sites.len().saturating_add(launch.unhit.len()) > 2 * MAX_SITES {
        return Err(RuntimeRefusal::TooManySites { run: side });
    }
    add_unhit(&mut sites, launch.unhit, side)?;
    if sites.len() > MAX_SITES {
        return Err(RuntimeRefusal::TooManySites { run: side });
    }
    Ok(sites)
}

fn add_unhit<'a>(sites: &mut Breakpoints<'a>, unhit: &'a [Unhit], side: RuntimeSide) -> Result<(), RuntimeRefusal> {
    for unhit in unhit {
        let evidence = sites.entry(unhit.requested()).or_default();
        if evidence.unhit.replace(unhit).is_some() {
            return Err(RuntimeRefusal::ConflictingReplies { run: side });
        }
    }
    Ok(())
}

impl BreakpointEvidence<'_> {
    fn bound(&self) -> Option<Location> {
        self.listed.and_then(Breakpoint::bound)
    }

    fn could_have_stopped_at(&self, actual: &Location) -> bool {
        self.can_stop()
            && self
                .listed
                .or(self.set)
                .is_some_and(|breakpoint| breakpoint.placed() == *actual)
    }

    fn supports_hit(&self, actual: &Location) -> bool {
        self.set
            .is_some_and(|set| set.success == Some(true) && set.placed() == *actual)
    }

    fn can_stop(&self) -> bool {
        self.set
            .is_none_or(|set| set.success != Some(false) && set.log_message.is_none())
            && self
                .listed
                .is_none_or(|listed| listed.success != Some(false) && listed.log_message.is_none())
    }

    fn verified_zero(&self, requested: &Location, unhit: &Unhit, end: RuntimeEnd) -> bool {
        unhit.verified
            && end == RuntimeEnd::NormalExit
            && self.bound().as_ref() == Some(requested)
            && unhit.location() == *requested
            && self.can_stop()
    }

    fn without_stop(&self, requested: &Location, launch: &Launch<'_>) -> RuntimeObservation {
        let Some(unhit) = self.unhit else {
            return RuntimeObservation::Unresolved {};
        };
        if self.verified_zero(requested, unhit, launch.end) {
            RuntimeObservation::VerifiedZero {}
        } else if !unhit.verified && self.bound().is_none() && launch.end != RuntimeEnd::Unknown {
            RuntimeObservation::Unbound {}
        } else {
            RuntimeObservation::Unresolved {}
        }
    }
}

fn place(at: &Location, source_root: Option<&str>) -> RuntimeLocation {
    let file = source_root.and_then(|root| {
        let path = at
            .file
            .strip_prefix(root.trim_end_matches('/'))?
            .strip_prefix('/')?;
        if !shareable_path(path) {
            return None;
        }
        WorkspacePath::parse(path).ok()
    });
    RuntimeLocation { file, line: at.line }
}

fn shareable_path(path: &str) -> bool {
    path.len() <= 512 && !path.chars().any(char::is_control) && ait_core::redact::redact(path).found().is_empty()
}

pub(super) fn observe<'a>(
    replies: &'a Replies,
    source_root: Option<&str>,
    side: RuntimeSide,
    watch: &[String],
) -> Result<Run<'a>, RuntimeRefusal> {
    let launch = Launch::read(replies, side)?;
    let sites = breakpoints(replies, &launch, side)?;
    let hit_site = launch.at.and_then(|actual| hit_site(&sites, actual));
    let sites = sites
        .into_iter()
        .map(|(at, evidence)| {
            let bound = evidence
                .bound()
                .as_ref()
                .map(|bound| place(bound, source_root));
            let (observation, displays) = match launch.at.filter(|_| hit_site.as_ref() == Some(&at)) {
                Some(actual) => hit(&launch, actual, source_root, watch),
                None => (evidence.without_stop(&at, &launch), Vec::new()),
            };
            let report = RuntimeSite { requested: place(&at, source_root), bound, observation };
            Site { report, displays }
        })
        .collect();
    Ok(Run { end: launch.end, sites })
}

fn hit_site(sites: &Breakpoints<'_>, actual: &Location) -> Option<Location> {
    let mut candidates = sites
        .iter()
        .filter(|(_, evidence)| evidence.could_have_stopped_at(actual));
    let (at, evidence) = candidates.next()?;
    (candidates.next().is_none() && evidence.supports_hit(actual)).then(|| at.clone())
}

fn hit<'a>(
    launch: &Launch<'a>,
    actual: &Location,
    source_root: Option<&str>,
    watch: &[String],
) -> (RuntimeObservation, Vec<Display<'a>>) {
    let caller = launch
        .snapshot
        .and_then(|snap| snap.frames.get(1))
        .and_then(Frame::location)
        .map(|at| place(&at, source_root));
    let displays = launch.displays(watch);
    let observation = RuntimeObservation::Hit {
        actual: place(actual, source_root),
        caller,
        locals: displays.iter().map(Display::state).collect(),
    };
    (observation, displays)
}

impl Site<'_> {
    pub(super) fn gaps(&self) -> impl Iterator<Item = RuntimeGapReason> {
        let at = &self.report.requested;
        let placement = match &self.report.observation {
            RuntimeObservation::Hit { actual, .. } => Some(actual),
            _ => self.report.bound.as_ref(),
        };
        let moved = placement.is_some_and(|placement| placement != at);
        [
            at.file
                .is_none()
                .then_some(RuntimeGapReason::SourceUnmapped),
            moved.then_some(RuntimeGapReason::BreakpointMoved),
            self.observation_gap(),
        ]
        .into_iter()
        .flatten()
    }

    fn observation_gap(&self) -> Option<RuntimeGapReason> {
        match &self.report.observation {
            RuntimeObservation::Hit { locals, .. } if locals.iter().any(|local| *local != RuntimeLocal::Recorded) => {
                Some(RuntimeGapReason::LocalUnavailable)
            }
            RuntimeObservation::Unbound {} => Some(RuntimeGapReason::Unbound),
            RuntimeObservation::Unresolved {} => Some(RuntimeGapReason::BreakpointUnresolved),
            RuntimeObservation::Hit { .. } | RuntimeObservation::VerifiedZero {} => None,
        }
    }
}
