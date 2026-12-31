//! The population of the type-safety probe: every TypeScript and JavaScript file of the scope,
//! read for its crossings. Rust files are not judged by this probe, and the answer names them as
//! a limit. The provider resolves candidate direct calls of named relative imports under a cast.

use std::collections::BTreeMap;

use code_contract::{LineText, Position, ProbeClass, ProbeGap, SitePlace, Span, WorkspacePath};

use crate::probe::{Crossing, Guard, ImportedCall, find_crossings};
use crate::provider::Language;
use crate::{Code, shown, workspace};

use super::Ending;
use super::probe::Judged;
use super::probe_population::place;
mod imported;

struct Cast {
    import: Position,
    span: Span,
    line_text: LineText,
}

impl Code {
    pub(super) fn judge_crossings(&self, scope: Option<&WorkspacePath>, stop: &dyn Fn() -> bool) -> Result<Judged, Ending> {
        let mut sources = workspace::Sources::new();
        let mut casts = BTreeMap::new();
        let mut judged = self.judge_typescript(scope, |judged, file, text| {
            if let Some(candidates) = judge_file(judged, file, text) {
                sources.insert(file.clone(), (Language::TypeScript, text.to_owned()));
                casts.insert(file.clone(), candidates);
            }
        })?;
        Ending::check_stop(stop)?;
        if !casts.is_empty() {
            self.judge_imported(&mut judged, &sources, casts, stop)?;
            judged.sites.sort_by(|left, right| {
                (&left.file, expression_start(&left.place)).cmp(&(&right.file, expression_start(&right.place)))
            });
        }
        Ok(judged)
    }
}

const fn expression_start(place: &SitePlace) -> Option<Position> {
    match place {
        SitePlace::Expression { span, .. } => Some(span.start()),
        _ => None,
    }
}

fn prepare_cast(shown: &shown::Text<'_>, text: &str, imported: ImportedCall) -> Result<Cast, String> {
    let byte = |offset: u32| usize::try_from(offset).map_err(|error| error.to_string());
    let import = shown.position(byte(imported.import.start)?)?;
    let (span, line_text) = place(
        shown,
        text,
        byte(imported.call.start)?,
        byte(imported.call.end)?,
    )?;
    Ok(Cast { import, span, line_text })
}

fn judge_file(judged: &mut Judged, file: &WorkspacePath, text: &str) -> Option<Vec<Cast>> {
    let Some((crossings, imported)) = find_crossings(text, file) else {
        judged.unparsed(file);
        return None;
    };
    judged.examined.push(file.clone());
    for crossing in crossings {
        let Some(class) = class_of(&crossing) else {
            let at = usize::try_from(crossing.start)
                .ok()
                .and_then(|start| shown::Text::new(file, text).position(start).ok())
                .into_iter()
                .collect();
            judged.gaps.push(ProbeGap::Unclassified {
                file: file.clone(),
                at,
                reason: "the validator call is known only by its method name; runtime validation is not qualified".to_owned(),
            });
            continue;
        };
        match offsets(&crossing) {
            Ok(bytes) => judged.site(
                file,
                text,
                bytes,
                |span, line_text| SitePlace::Expression { span, line_text },
                class,
            ),
            Err(reason) => judged.unplaced(file, reason),
        }
    }
    let shown = shown::Text::new(file, text);
    let casts: Vec<_> = imported
        .into_iter()
        .filter_map(|imported| match prepare_cast(&shown, text, imported) {
            Ok(cast) => Some(cast),
            Err(reason) => {
                judged.unplaced(file, reason);
                None
            }
        })
        .collect();
    (!casts.is_empty()).then_some(casts)
}

/// The bytes of a crossing as the text indexes them. A position that does not fit is a gap of
/// its own, never a wrapped one.
fn offsets(crossing: &Crossing) -> Result<(usize, usize), String> {
    let start = usize::try_from(crossing.start).map_err(|error| error.to_string())?;
    let end = usize::try_from(crossing.end).map_err(|error| error.to_string())?;
    Ok((start, end))
}

const fn class_of(crossing: &Crossing) -> Option<ProbeClass> {
    let source = crossing.source;
    match crossing.guard {
        Guard::UnqualifiedValidation => None,
        Guard::Asserted => Some(ProbeClass::Asserted { source }),
        Guard::Unchecked => Some(ProbeClass::Unchecked { source }),
    }
}
