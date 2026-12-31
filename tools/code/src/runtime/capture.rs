//! The selected wire fields in retained mcp-debugger replies.

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;

use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use code_contract::{RuntimeRefusal, RuntimeSide};

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Run(Box<Replies>),
    Start(Box<BareStart>),
}

#[derive(Deserialize)]
struct BareStart {
    // A malformed reply group must not be decoded as a bare launch.
    #[serde(
        default,
        rename = "start_debugging",
        deserialize_with = "reject_reply_group"
    )]
    _nested: (),
    #[serde(flatten)]
    start: Start,
}

fn reject_reply_group<'de, D: Deserializer<'de>>(_: D) -> Result<(), D::Error> {
    Err(de::Error::custom(
        "a reply group requires a valid start_debugging reply",
    ))
}

#[derive(Deserialize)]
pub(super) struct Replies {
    pub(super) start_debugging: Start,
    pub(super) set_breakpoint: Option<Breakpoint>,
    pub(super) list_breakpoints: Option<BreakpointList>,
    get_local_variables: Option<LocalList>,
    #[serde(flatten)]
    other: Activity,
}

/// Only the presence of these replies matters. Never retain arbitrary debugger
/// payloads or treat a missing event order as evidence of a single stop.
#[derive(Default)]
struct Activity {
    function_breakpoint: bool,
    transition: bool,
}

impl<'de> Deserialize<'de> for Activity {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_map(Self::default())
    }
}

impl<'de> Visitor<'de> for Activity {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("debugger replies keyed by operation")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut entries: A) -> Result<Self, A::Error> {
        while let Some((name, _)) = entries.next_entry::<String, IgnoredAny>()? {
            match name.as_str() {
                "set_function_breakpoint" => self.function_breakpoint = true,
                "continue_execution" | "step_into" | "step_over" | "step_out" | "pause_execution" | "wait_for_stop"
                | "restart_debugging" | "attach_to_process" => self.transition = true,
                _ => {}
            }
        }
        Ok(self)
    }
}

impl Replies {
    pub(super) fn has_function_breakpoints(&self) -> bool {
        self.other.function_breakpoint
            || self
                .list_breakpoints
                .as_ref()
                .is_some_and(|list| list.success && !list.function_breakpoints.is_empty())
    }

    pub(super) fn locals_at_launch(&self) -> Option<&LocalList> {
        self.get_local_variables
            .as_ref()
            .filter(|_| !self.other.transition)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Start {
    pub(super) success: bool,
    pub(super) state: Option<State>,
    pub(super) location: Option<Location>,
    pub(super) snapshot: Option<Snapshot>,
    pub(super) data: Option<StartData>,
    pub(super) exit_code: Option<i32>,
    pub(super) unhit_breakpoints: Option<Vec<Unhit>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Paused,
    Stopped,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartData {
    pub(super) reason: Option<StopReason>,
    pub(super) location: Option<Location>,
    pub(super) exit_code: Option<i32>,
    pub(super) unhit_breakpoints: Option<Vec<Unhit>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StopReason {
    Breakpoint,
    #[serde(other)]
    Other,
}

#[derive(Clone, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Location {
    pub(super) file: String,
    pub(super) line: NonZeroU32,
}

#[derive(Deserialize)]
pub(super) struct Frame {
    file: Option<String>,
    line: Option<u32>,
}

impl Frame {
    pub(super) fn location(&self) -> Option<Location> {
        Some(Location { file: self.file.clone()?, line: NonZeroU32::new(self.line?)? })
    }
}

#[derive(Deserialize)]
pub(super) struct Snapshot {
    pub(super) frames: Vec<Frame>,
    pub(super) locals: Option<LocalDisplays>,
    pub(super) note: Option<IgnoredAny>,
    pub(super) truncation: Option<IgnoredAny>,
}

pub(super) struct LocalDisplays(BTreeMap<String, String>);

impl LocalDisplays {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }
}

struct Displays;

impl<'de> Deserialize<'de> for LocalDisplays {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_map(Displays)
    }
}

impl<'de> Visitor<'de> for Displays {
    type Value = LocalDisplays;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("one display per local name")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut displays = BTreeMap::new();
        while let Some((name, display)) = entries.next_entry()? {
            if displays.insert(name, display).is_some() {
                return Err(de::Error::custom("duplicate local display"));
            }
        }
        Ok(LocalDisplays(displays))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Breakpoint {
    file: String,
    line: NonZeroU32,
    requested_line: Option<NonZeroU32>,
    verified: bool,
    verified_by: Option<VerifiedBy>,
    pub(super) success: Option<bool>,
    pub(super) log_message: Option<IgnoredAny>,
}

impl Breakpoint {
    pub(super) fn requested(&self) -> Location {
        Location { file: self.file.clone(), line: self.requested_line.unwrap_or(self.line) }
    }

    pub(super) fn bound(&self) -> Option<Location> {
        (self.success != Some(false) && self.verified && matches!(self.verified_by, Some(VerifiedBy::Adapter)))
            .then(|| self.placed())
    }

    pub(super) fn placed(&self) -> Location {
        Location { file: self.file.clone(), line: self.line }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum VerifiedBy {
    Adapter,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(super) struct BreakpointList {
    pub(super) success: bool,
    pub(super) breakpoints: Vec<Breakpoint>,
    #[serde(default, rename = "functionBreakpoints")]
    function_breakpoints: Vec<IgnoredAny>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Unhit {
    file: String,
    line: NonZeroU32,
    requested_line: Option<NonZeroU32>,
    pub(super) verified: bool,
}

impl Unhit {
    pub(super) fn requested(&self) -> Location {
        Location { file: self.file.clone(), line: self.requested_line.unwrap_or(self.line) }
    }

    pub(super) fn location(&self) -> Location {
        Location { file: self.file.clone(), line: self.line }
    }
}

#[derive(Deserialize)]
pub(super) struct LocalList {
    pub(super) success: bool,
    pub(super) variables: Option<Vec<Local>>,
    pub(super) frame: Option<Frame>,
    pub(super) note: Option<IgnoredAny>,
    pub(super) truncation: Option<IgnoredAny>,
    pub(super) redaction: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Local {
    pub(super) name: String,
    pub(super) value: String,
    pub(super) variables_reference: u32,
    pub(super) expandable: bool,
    #[serde(default)]
    pub(super) truncated: bool,
}

struct Selected<'a>(&'a str);

impl<'de> DeserializeSeed<'de> for Selected<'_> {
    type Value = Option<Entry>;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Self::Value, D::Error> {
        input.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Selected<'_> {
    type Value = Option<Entry>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object keyed by run name")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut selected = None;
        while let Some(name) = entries.next_key::<String>()? {
            if name != self.0 {
                entries.next_value::<IgnoredAny>()?;
            } else if selected.is_some() {
                return Err(de::Error::custom("duplicate selected run"));
            } else {
                selected = Some(entries.next_value()?);
            }
        }
        Ok(selected)
    }
}

pub(super) fn decode(bytes: &[u8], run: &str, side: RuntimeSide) -> Result<Replies, RuntimeRefusal> {
    let invalid = |_| RuntimeRefusal::InvalidCapture { run: side };
    let mut reader = serde_json::Deserializer::from_slice(bytes);
    let entry = Selected(run).deserialize(&mut reader).map_err(invalid)?;
    reader.end().map_err(invalid)?;
    match entry.ok_or(RuntimeRefusal::RunNotFound { run: side })? {
        Entry::Run(replies) => Ok(*replies),
        Entry::Start(start) => Ok(Replies {
            start_debugging: start.start,
            set_breakpoint: None,
            list_breakpoints: None,
            get_local_variables: None,
            other: Activity::default(),
        }),
    }
}
