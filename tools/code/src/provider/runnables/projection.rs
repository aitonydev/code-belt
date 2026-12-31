//! Admission of native declaration associations. Null associations are workspace actions; no
//! label, command or environment decides whether a declaration is runnable.

use super::{NativeRunnable, RunnableEvidence};
use crate::provider::{
    text::{Lines, byte_range, span_of},
    uri::file_in,
};
use code_contract::{Gap, Limit, LineText, Origin, Runnable, RunnableKind, Span, WorkspacePath};
use lsp_types::LocationLink;
use std::{ops::Range, path::Path};

pub(super) struct Declaration {
    pub(super) name: Range<usize>,
    pub(super) extent: Range<usize>,
}

struct Projection<'a> {
    root: &'a Path,
    file: &'a WorkspacePath,
    lines: Lines<'a>,
    declarations: &'a [Declaration],
    origin: &'a Origin,
}

pub(super) fn project(
    root: &Path,
    file: &WorkspacePath,
    text: &str,
    declarations: &[Declaration],
    origin: &Origin,
    values: Vec<NativeRunnable>,
) -> RunnableEvidence {
    let unassociated = values.iter().any(|entry| entry.location.is_none());
    let mut result = RunnableEvidence {
        limits: unassociated
            .then_some(Limit::UnlocatedRunnablesNotLinked)
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let projection = Projection { root, file, lines: Lines::of(text), declarations, origin };
    let associated = values
        .into_iter()
        .filter_map(|mut entry| entry.location.take().map(|location| (entry, location)));
    for (entry, location) in associated {
        match projection.admit(entry, &location) {
            Ok(Some(value)) => result.runnables.push(value),
            Ok(None) => result.limits.push(Limit::UnlocatedRunnablesNotLinked),
            Err(gap) => projection.reject(&location, gap, &mut result),
        }
    }
    result.runnables.sort_by(|left, right| {
        (&left.declaration, &left.label, left.kind).cmp(&(&right.declaration, &right.label, right.kind))
    });
    result.runnables.dedup();
    result.limits.sort();
    result.limits.dedup();
    result
}

impl Projection<'_> {
    fn reject(&self, location: &LocationLink, gap: Gap, result: &mut RunnableEvidence) {
        match self.scope(location, &gap) {
            Some(extent) => result.unplaced.push((extent, gap)),
            None => result.gaps.push(gap),
        }
    }

    // A positioned request keeps an expansion if its full range includes the offset.
    // A foreign, invalid or contradictory range cannot narrow a gap.
    fn scope(&self, location: &LocationLink, gap: &Gap) -> Option<std::ops::RangeInclusive<usize>> {
        if !gap.positions().is_empty() || file_in(self.root, &location.target_uri).ok()?.ne(self.file) {
            return None;
        }
        let extent = byte_range(&self.lines, location.target_range)?;
        let name = byte_range(&self.lines, location.target_selection_range)?;
        (extent.start <= name.start && name.start <= name.end && name.end <= extent.end).then_some(extent.start..=extent.end)
    }

    /// Rust-analyzer selects the whole documented item for a doctest. Require a unique,
    /// exact document-symbol extent, never a nearby declaration or a matching label.
    fn declaration(&self, location: &LocationLink, bytes: Range<usize>) -> Option<Span> {
        if self.declarations.iter().any(|item| item.name == bytes) {
            return span_of(self.file, &self.lines, location.target_selection_range);
        }
        if location.target_selection_range != location.target_range {
            return None;
        }
        let mut exact = self.declarations.iter().filter(|item| item.extent == bytes);
        let (Some(item), None) = (exact.next(), exact.next()) else {
            return None;
        };
        crate::shown::Text::new(self.file, self.lines.text)
            .span(item.name.start, item.name.end)
            .ok()
    }

    fn admit(&self, native: NativeRunnable, location: &LocationLink) -> Result<Option<Runnable>, Gap> {
        let missing = |reason| no_verdict(self.file, None, reason);
        let file = file_in(self.root, &location.target_uri)
            .map_err(|_| missing("a native runnable association is outside the admitted workspace"))?;
        if file != *self.file {
            return Err(missing(
                "a native runnable association names a different source snapshot",
            ));
        }
        let bytes = byte_range(&self.lines, location.target_selection_range)
            .ok_or_else(|| missing("a native runnable selection has invalid source coordinates"))?;
        // Rust-analyzer also returns a file-wide test group. It names no symbol, so it cannot
        // establish either an implicit use or missing evidence for a particular declaration.
        let whole_source = 0..self.lines.text.len();
        if (&bytes, location.target_selection_range) == (&whole_source, location.target_range) {
            return Ok(None);
        }
        let declaration = self
            .declaration(location, bytes)
            .ok_or_else(|| missing("a native runnable selection does not name an exact current declaration"))?;
        let rejected = |reason| no_verdict(self.file, Some(&declaration), reason);
        let extent = span_of(self.file, &self.lines, location.target_range)
            .ok_or_else(|| rejected("a native runnable declaration extent has invalid source coordinates"))?;
        if !(extent.start() <= declaration.start() && declaration.end() <= extent.end()) {
            return Err(rejected(
                "a native runnable selection is outside its claimed declaration extent",
            ));
        }
        let kind: RunnableKind = serde_json::from_value(serde_json::Value::String(native.kind))
            .map_err(|_| rejected("the native provider reported an unknown associated runnable kind"))?;
        let redacted = ait_core::redact::redact(&native.label);
        let label = LineText::around(redacted.text(), 0..redacted.text().len())
            .map_err(|_| rejected("the native runnable label cannot be represented as bounded line text"))?;
        Ok(Some(Runnable {
            declaration,
            label,
            kind,
            origin: self.origin.clone(),
        }))
    }
}

pub(super) fn no_verdict(file: &WorkspacePath, declaration: Option<&Span>, reason: &str) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        declaration.map(Span::start).into_iter().collect(),
        reason.to_owned(),
    )
}

#[cfg(test)]
#[path = "projection_tests.rs"]
mod tests;
