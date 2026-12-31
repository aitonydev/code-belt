//! Reads of a member of another type. After a method of `Player` is renamed to `tick`, the call
//! `self.timer.tick(…)` still means the method of `Timer`: Rust looks a member up through the type
//! of the value before the dot, so the two names never meet. The type is rust-analyzer's answer,
//! which also names each type that the value dereferences to.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{SymbolName, WorkspacePath};
use lsp_types::request::GotoTypeDefinition;

use crate::workspace::{self, Candidate, Occurrence, occurrence_at};

use super::Provider;
use super::failure::{Failure, failed};
use super::text::{Lines, byte_range};

/// The occurrences of a new name in the edited files that belong to another type, by the byte
/// where each starts.
pub(crate) type OtherMembers = BTreeSet<(WorkspacePath, usize)>;

impl Provider {
    /// The places of `read` that name a member of a type other than the one that holds `symbol`,
    /// a method of an `impl Type` in `file`. A place that the server does not settle is left out.
    pub(crate) fn members_of_other_types(
        &mut self,
        root: &Path,
        symbol: &SymbolName,
        read: &[(WorkspacePath, Candidate)],
        stop: &dyn Fn() -> bool,
    ) -> Result<OtherMembers, Failure> {
        let [.., holder, _] = symbol.parts() else {
            return Ok(OtherMembers::new());
        };
        let members = read.iter().flat_map(|(file, candidate)| {
            let code = candidate.occurrences.iter().filter(|at| at.is_code);
            code.filter_map(move |at| {
                Some((
                    file,
                    &candidate.text,
                    at,
                    value_before(&candidate.text, at.start_byte)?,
                ))
            })
        });
        let mut settled = OtherMembers::new();
        for (file, text, at, value) in members {
            let value = occurrence_at(text, value.start, value.end).map_err(failed)?;
            if self.is_another_type(root, (file, &value), holder, stop)? {
                settled.insert((file.clone(), at.start_byte));
            }
        }
        Ok(settled)
    }

    /// Whether the server names a type for the value, and none that could be the holder.
    fn is_another_type(
        &mut self,
        root: &Path,
        (file, value): (&WorkspacePath, &Occurrence),
        holder: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Failure> {
        let types = self.navigate::<GotoTypeDefinition>(file, value, stop)?;
        let could_hold = types
            .iter()
            .filter_map(|(declared_in, range)| Some((declared_in.as_ref()?, *range)))
            .any(|(declared_in, range)| {
                // A type whose file cannot be read could be any type.
                workspace::text(root, declared_in)
                    .ok()
                    .and_then(|text| Some(text.get(byte_range(&Lines::of(&text), range)?)? == holder))
                    .unwrap_or(true)
            });
        Ok(!types.is_empty() && !could_hold)
    }
}

/// The name of the value before the `.` that stands before the byte `at`: `timer` in
/// `self.timer.tick`. Nothing when another expression stands there, such as a call.
fn value_before(text: &str, at: usize) -> Option<std::ops::Range<usize>> {
    let before = text.get(..at)?.trim_end().strip_suffix('.')?.trim_end();
    let name = before
        .rfind(|letter: char| letter != '_' && !letter.is_alphanumeric())
        .map_or(0, |other| {
            other + before[other..].chars().next().map_or(0, char::len_utf8)
        });
    before[name..]
        .starts_with(|letter: char| letter == '_' || letter.is_alphabetic())
        .then_some(name..before.len())
}

#[cfg(test)]
mod tests {
    use super::value_before;

    #[test]
    fn the_value_before_a_member_is_its_last_name() {
        let named = |text: &str| {
            let at = text.find("tick").expect("the member");
            value_before(text, at).map(|range| text[range].to_owned())
        };
        assert_eq!(named("self.timer.tick(delta)").as_deref(), Some("timer"));
        assert_eq!(named("timer\n    .tick(delta)").as_deref(), Some("timer"));
        for other in [
            "timer().tick(delta)",
            "Timer::tick(delta)",
            "pair.0.tick()",
            "tick(delta)",
            "0..tick",
        ] {
            assert_eq!(named(other), None, "{other}");
        }
    }
}
