//! A single-file definition lookup through pinned tsserver in partial semantic mode.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use ait_core::Outcome;
use code_contract::{
    Definition, EvidenceSource, FindAnswer, FindOutcome, Gap, Origin, Position, Provider, Refusal, WorkspacePath,
};
use serde::Deserialize;
use serde_json::json;

use crate::Code;
use crate::question::{Ending, answer_failed};
use crate::session::{Budget, NotStarted, REQUEST_BOUND, SETTLEMENT, SessionEnd, TsServer};
use crate::syntax::{outline, vue_script};
use crate::workspace::{self, Occurrence};

use super::failure::Failure;
use super::javascript_bundle::{Bundle, BundlePin};
use super::place::declared_in_outline;
use super::text::columns_at;

pub(crate) const LANGUAGE_SERVER: &str = "tsserver";
const RELEASE: &str = "5.9.3";
const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_VUE_SERVER_DIR",
    package: None,
    files: 132,
    bytes: 23_625_066,
    digest: [
        0x55, 0x6a, 0xf2, 0xc6, 0xb5, 0xaf, 0x74, 0xa1, 0xd2, 0xf9, 0x7e, 0x94, 0x4a, 0xeb, 0x42, 0xf4, 0x8a, 0x5f, 0x56, 0x0a,
        0x3d, 0x39, 0x12, 0x10, 0x35, 0x06, 0x8e, 0xf2, 0x8b, 0x0d, 0x1c, 0xd9,
    ],
};

pub(crate) fn inspect() -> super::BundleSelection {
    super::javascript_bundle::inspect(&PIN, RELEASE)
}

#[derive(Deserialize)]
struct Place {
    line: NonZeroU32,
    offset: NonZeroU32,
}

// TypeScript also counts bare CR, LS and PS as line breaks. Code Belt's source positions count LF.
const LINE_BREAKS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

struct ScriptLines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> ScriptLines<'a> {
    fn of(text: &'a str) -> Self {
        let starts = text
            .match_indices(LINE_BREAKS)
            .filter_map(|(byte, separator)| {
                let next = byte + separator.len();
                (separator != "\r" || text.as_bytes().get(next) != Some(&b'\n')).then_some(next)
            });
        Self { text, starts: std::iter::once(0).chain(starts).collect() }
    }

    fn place(&self, byte: usize) -> Option<Place> {
        let line = self.starts.partition_point(|start| *start <= byte);
        let before = self
            .text
            .get(*self.starts.get(line.checked_sub(1)?)?..byte)?;
        Some(Place {
            line: NonZeroU32::new(u32::try_from(line).ok()?)?,
            offset: NonZeroU32::new(u32::try_from(before.encode_utf16().count() + 1).ok()?)?,
        })
    }
}

impl Place {
    fn byte(&self, lines: &ScriptLines<'_>) -> Option<usize> {
        let index = usize::try_from(self.line.get() - 1).ok()?;
        let start = *lines.starts.get(index)?;
        let end = lines
            .starts
            .get(index + 1)
            .copied()
            .unwrap_or(lines.text.len());
        let line = lines.text.get(start..end)?.trim_end_matches(LINE_BREAKS);
        let column = self.offset.get() - 1;
        let (byte, _) = *columns_at(line, &[column])?.get(&column)?;
        Some(start + byte)
    }
}

#[derive(Deserialize)]
struct Location {
    file: PathBuf,
    start: Place,
    end: Place,
}

impl Code {
    pub(crate) fn find_at_vue(
        &self,
        file: &WorkspacePath,
        at: Position,
        stop: &dyn Fn() -> bool,
    ) -> Result<FindOutcome, Ending> {
        let text = self.definition_source(file, stop)?;
        let unreadable = |reason: &str| Refusal::TargetFileNotRead { file: file.clone(), reason: reason.to_owned() };
        let script = vue_script::projection(&text).map_err(unreadable)?;
        let source_file = WorkspacePath::parse(script.file_name).map_err(|error| answer_failed(error.to_string()))?;
        let occurrence = workspace::require_identifier(file, at, identifier(&text, &script.text, &source_file, at))?;
        let runner = Bundle::resolve(&PIN).map_err(start_failure)?;
        let virtual_file = runner.entry(script.file_name);
        if virtual_file.starts_with(&self.workspace) {
            return Err(start_failure(NotStarted::Failed(
                "the Vue runner bundle must be outside the selected workspace".to_owned(),
            )));
        }
        let lines = ScriptLines::of(&script.text);
        let place = lines
            .place(occurrence.start_byte)
            .ok_or_else(|| answer_failed("the Vue identifier could not be placed in the script".to_owned()))?;
        let locations = ask(self, &runner, &virtual_file, &script.text, &place, stop)?;
        let (definitions, gaps) = definitions(file, &text, &lines, &source_file, &virtual_file, locations);
        let gaps = if definitions.is_empty() && gaps.is_empty() {
            vec![crate::answer::no_verdict(
                file.clone(),
                vec![at],
                "the Vue script provider gave no definition for this identifier".to_owned(),
            )]
        } else {
            gaps
        };
        Ok(Outcome::settle(FindAnswer::Place { definitions }, 1, gaps))
    }
}

fn identifier(original: &str, projected: &str, file: &WorkspacePath, at: Position) -> Result<Option<Occurrence>, String> {
    let Some(bytes) = workspace::identifier_bytes(original, at) else {
        return Ok(None);
    };
    if projected.get(bytes.clone()) != original.get(bytes.clone()) {
        return Ok(None);
    }
    let projected_at = workspace::occurrence_at(projected, bytes.start, bytes.end)?.position;
    workspace::code_identifier_at(projected, file, projected_at)
}

fn start_failure(error: NotStarted) -> Ending {
    match error {
        NotStarted::Missing => Ending::Unavailable(crate::describe::missing_program(LANGUAGE_SERVER)),
        NotStarted::Failed(detail) => Ending::start_failed(detail),
    }
}

fn ask(
    code: &Code,
    runner: &Bundle,
    file: &Path,
    text: &str,
    place: &Place,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Location>, Ending> {
    let budget = code.admit_provider_start(LANGUAGE_SERVER, REQUEST_BOUND, stop)?;
    // Partial semantic mode skips configured projects. The only opened file is an in-memory
    // projection located in the admitted bundle, outside the selected workspace.
    let mut server = TsServer::start(
        &runner.entry(""),
        &runner.node,
        runner.entry("lib/tsserver.js"),
        budget,
    )
    .map_err(|failure| code.provider_start_failed(LANGUAGE_SERVER, failure, stop))?;
    let answer = (|| {
        server
            .request(
                1,
                "open",
                &json!({ "file": file, "fileContent": text }),
                stop,
            )
            .map_err(Failure::from)?;
        let body = server
            .request(
                2,
                "definition",
                &json!({ "file": file, "line": place.line, "offset": place.offset }),
                stop,
            )
            .map_err(Failure::from)?
            .ok_or_else(|| answer_failed("the TypeScript server omitted its definition list".to_owned()))?;
        serde_json::from_value(body).map_err(|error| answer_failed(error.to_string()))
    })();
    if let SessionEnd::Pending(owner) = server.end(Budget::after(SETTLEMENT)) {
        let detail = owner.reason();
        code.servers.unsettled(code.workspace(), owner);
        return Err(answer_failed(detail));
    }
    answer
}

fn definitions(
    file: &WorkspacePath,
    original: &str,
    lines: &ScriptLines<'_>,
    source_file: &WorkspacePath,
    virtual_file: &Path,
    mut places: Vec<Location>,
) -> (Vec<Definition>, Vec<Gap>) {
    let Some(outline) = outline::outline(lines.text, source_file) else {
        return (
            Vec::new(),
            vec![Gap::UnreadableFile { file: file.clone(), reason: "the Vue script could not be parsed".to_owned() }],
        );
    };
    let origin = Origin {
        source: EvidenceSource::LanguageProvider,
        program: Provider { name: LANGUAGE_SERVER.to_owned(), version: RELEASE.to_owned() },
    };
    places.sort_by_key(|place| {
        (
            place.start.line,
            place.start.offset,
            place.end.line,
            place.end.offset,
        )
    });
    let mut definitions = Vec::new();
    let mut gaps = Vec::new();
    for place in &places {
        let Some(at) = occurrence(original, lines, virtual_file, place) else {
            gaps.push(Gap::DefinitionNotPlaced {
                file: file.clone(),
                reason: "tsserver did not place the definition in the admitted Vue script".to_owned(),
            });
            continue;
        };
        match declared_in_outline(file, original, &outline, &at) {
            Ok(found) => definitions.push(Definition::Workspace { origin: origin.clone(), found }),
            Err(gap) => gaps.push(gap),
        }
    }
    definitions.dedup();
    (definitions, gaps)
}

fn occurrence(original: &str, lines: &ScriptLines<'_>, file: &Path, place: &Location) -> Option<Occurrence> {
    if place.file != file {
        return None;
    }
    let start = place.start.byte(lines)?;
    let end = place.end.byte(lines)?;
    let target = workspace::occurrence_at(original, start, end).ok()?;
    let identifier = workspace::identifier_bytes(original, target.position)?;
    (identifier == (start..end)).then_some(target)
}

#[cfg(test)]
#[path = "../../tests/process/internal/find_at_vue.rs"]
mod process;

#[cfg(test)]
mod tests {
    use super::ScriptLines;

    #[test]
    fn tsserver_coordinates_account_for_all_its_line_breaks() {
        let text = "a\r\nb\rc\u{2028}d\u{2029}🐇name";
        let byte = text.find("name").expect("the fixture name");
        let lines = ScriptLines::of(text);
        let place = lines.place(byte).expect("a coordinate for the name");
        assert_eq!(place.line.get(), 5);
        assert_eq!(place.offset.get(), 3);
        assert_eq!(place.byte(&lines), Some(byte));
    }
}
