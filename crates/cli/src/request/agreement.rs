//! A per-call check, before reading input or admitting effects. No separate describe race.
use super::{Reason, protocol_error};
use crate::Tool;
use crate::conclusion::Conclusion;
use ait_core::{ProtocolVersion, WireReply, WireResult};
use clap::ArgMatches;

pub(crate) struct Agreement(Option<String>);

impl Agreement {
    pub(crate) fn check(matches: &ArgMatches, tool: &Tool, command: &str, key: &str) -> Result<Self, Conclusion> {
        let expected = matches.get_one::<String>("contract");
        let agreement = Self(expected.and_then(|_| tool.identity()).map(str::to_owned));
        if expected.is_some_and(|expected| tool.agreement(command, key) != Some(expected.as_str())) {
            return Err(agreement.conclude(protocol_error(
                true,
                Reason::ContractMismatch,
                "the caller's contract does not match this native operation",
            )));
        }
        Ok(agreement)
    }

    pub(crate) fn conclude(&self, mut ended: Conclusion) -> Conclusion {
        let Some(identity) = &self.0 else {
            return ended;
        };
        let Ok(mut result) = serde_json::from_str::<serde_json::Value>(&ended.stdout) else {
            return ended;
        };
        result.sort_all_objects();
        let reply =
            WireReply { protocol: ProtocolVersion::V1, contract: identity.clone(), result: WireResult::Outcome(result) };
        ended.stdout = serde_json::to_string(&reply).unwrap_or_default();
        ended
    }
}
