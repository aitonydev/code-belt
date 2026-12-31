//! Members of a value whose type the provider does not know. JavaScript, TypeScript and Python may
//! leave a type open, and the check of the project would then not show a call that a rename broke.

use code_contract::{Gap, Position, WorkspacePath};

use crate::workspace::{Candidate, Occurrence, occurrence_at};

use super::Provider;
use super::failure::{Failure, failed};
use super::omitted::Leaving;

impl Provider {
    /// Whether a place that nothing settles names a member, `value.name`, that could be the renamed
    /// one: false where `value` is a module from outside the workspace. None for any other name, and
    /// in a language that knows the type of every value it reads.
    pub(super) fn is_an_open_member(
        &mut self,
        leaving: Leaving<'_>,
        file: &WorkspacePath,
        place: &Occurrence,
    ) -> Result<Option<bool>, Failure> {
        let leaves_types_open = [super::Language::TypeScript, super::Language::Python].map(|language| self.serves(language));
        let Some(candidate) = leaving
            .candidates
            .get(file)
            .filter(|read| leaves_types_open.contains(&true) && follows_a_dot(read, place))
        else {
            return Ok(None);
        };
        let is_of_a_module = self.is_of_a_module(file, candidate, place, leaving.is_outside, leaving.stop)?;
        Ok(Some(!is_of_a_module))
    }

    /// Whether the value before the dot is a module from outside the workspace, whose members no
    /// declaration of the workspace names.
    fn is_of_a_module(
        &mut self,
        file: &WorkspacePath,
        candidate: &Candidate,
        member: &Occurrence,
        is_outside: &dyn Fn(&WorkspacePath, &str) -> bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Failure> {
        let Some(start) = value_start(&candidate.text, member.start_byte) else {
            return Ok(false);
        };
        let value = occurrence_at(&candidate.text, start, start).map_err(failed)?;
        let defined = self.definitions(file, &value, stop)?;
        let loads = |line: u32| {
            let line = usize::try_from(line)
                .ok()
                .and_then(|line| candidate.text.lines().nth(line));
            line.and_then(loaded_module)
                .is_some_and(|module| is_outside(file, module))
        };
        Ok(!defined.is_empty()
            && defined.iter().all(|(at, range)| {
                at.as_ref()
                    .is_none_or(|at| at == file && loads(range.start.line))
            }))
    }
}

pub(super) fn on_an_open_type(file: &WorkspacePath, at: Vec<Position>) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        at,
        "a member with the old name on a value whose type the provider does not know; it may be the renamed one".to_owned(),
    )
}

/// Whether a member access names the place: `value.name` or `value?.name`, not `...name`.
pub(super) fn follows_a_dot(candidate: &Candidate, place: &Occurrence) -> bool {
    let before = candidate
        .text
        .get(..place.start_byte)
        .unwrap_or_default()
        .trim_end();
    before.ends_with('.') && !before.ends_with("...")
}

/// Where the name before the dot of a member starts: `mime` in `mime.lookup`. None for any other value.
fn value_start(text: &str, member: usize) -> Option<usize> {
    let value = text.get(..member)?.trim_end().strip_suffix('.')?;
    let is_part = |part: char| part.is_alphanumeric() || part == '_' || part == '$';
    let rest = value.trim_end_matches(is_part);
    (rest.len() < value.len() && !rest.ends_with('.')).then_some(rest.len())
}

/// The module that a line binds to a name: `const mime = require('mime-types')`, `import mime from "mime"`.
fn loaded_module(line: &str) -> Option<&str> {
    let (_, module) = line
        .split_once("require(")
        .or_else(|| line.split_once(" from "))?;
    let module = module.trim_start();
    let quote = module
        .chars()
        .next()
        .filter(|first| "'\"`".contains(*first))?;
    module.get(1..)?.split_once(quote).map(|(module, _)| module)
}

#[cfg(test)]
mod tests {
    use super::{loaded_module, value_start};

    #[test]
    fn a_member_is_on_the_name_before_its_dot() {
        for (text, member, start) in [
            ("a(mime.lookup(x))", 7, Some(2)),
            ("this.mime.lookup(x)", 10, None),
            ("make().lookup(x)", 7, None),
        ] {
            assert_eq!(value_start(text, member), start, "{text}");
        }
    }

    #[test]
    fn a_line_says_which_module_it_binds() {
        for (line, module) in [
            ("var mime = require('mime-types')", Some("mime-types")),
            ("import mime from \"mime\";", Some("mime")),
            ("const mime = require(name)", None),
            ("function lookup(mime) {", None),
        ] {
            assert_eq!(loaded_module(line), module, "{line}");
        }
    }
}
