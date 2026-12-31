//! The target that a selector names inside one file, with the extent of its declaration.

use std::num::NonZeroU32;
use std::ops::Range;

use code_contract::{FileTarget, Refusal, Selector, SymbolName, WorkspacePath};

use crate::shown::Text;
use crate::syntax::formats::{Item, Kind};

use super::catalog::Catalog;
use super::matching::{column_target, names_match};
use super::resolve::declared_target;

/// Whether a name of this kind is one name however many rules declare it: the cascade lets a
/// stylesheet repeat a custom property or a class.
const fn cascades(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::CustomProperty | Kind::Class | Kind::Id | Kind::Keyframes
    )
}

/// The parts of a file whose uses are the selected declaration's.
pub(super) type Extents = Vec<Range<usize>>;

impl Catalog<'_> {
    pub(super) fn select(&self, file: &WorkspacePath, selector: &Selector) -> Result<(FileTarget, Option<Extents>), Refusal> {
        match selector {
            Selector::File { .. } => Ok((FileTarget::File { file: file.clone() }, None)),
            Selector::Anchor { anchor, .. } => self
                .anchor(file, anchor)
                .map(|target| (target, None))
                .or_else(|failure| {
                    let refusal = failure.refusal(file);
                    if matches!(refusal, Refusal::FormatTargetMissing { .. }) {
                        self.snapshot()?;
                    }
                    Err(refusal)
                }),
            Selector::Symbol { name, line, .. } => self
                .selected(file, name, *line)
                .map(|(target, extent)| (target, Some(extent))),
            _ => Err(Refusal::SymbolTargetRequired {}),
        }
    }

    fn selected(
        &self,
        file: &WorkspacePath,
        name: &SymbolName,
        line: Option<NonZeroU32>,
    ) -> Result<(FileTarget, Extents), Refusal> {
        let not_found = || Refusal::SymbolNotFound { file: file.clone(), name: name.clone() };
        let held = self.file(file).ok_or_else(not_found)?;
        let text = Text::new(file, &held.source);
        let declarations = held.document.declarations();
        let targets = declarations
            .iter()
            .filter(|(parts, _)| names_match(parts, name))
            .filter_map(|&(ref parts, item)| {
                let target = match (item.kind, parts.as_slice()) {
                    (Kind::Column, [table, name]) => column_target(file, table, name),
                    _ => declared_target(file, item)?,
                };
                let span = text.span(item.at.start, item.at.end).ok()?;
                line.is_none_or(|line| span.start().line == line)
                    .then_some((target, item, span))
            })
            .collect::<Vec<_>>();
        let extents = || {
            targets
                .iter()
                .map(|(_, item, _)| used_extent(&declarations, item))
                .collect()
        };
        match targets.as_slice() {
            [(target, _, _)] => Ok((target.clone(), extents())),
            [(target, item, _), rest @ ..] if cascades(item.kind) && rest.iter().all(|(other, _, _)| other == target) => {
                Ok((target.clone(), extents()))
            }
            [] => Err(not_found()),
            _ => Err(Refusal::TargetAmbiguous { declarations: targets.into_iter().map(|(_, _, span)| span).collect() }),
        }
    }
}

/// The part of the file whose uses are the declaration's. A class or an id declares only its name,
/// and the rule that names it in its selector uses what its block reads.
fn used_extent(declarations: &[(Vec<&str>, &Item)], item: &Item) -> Range<usize> {
    let rule = declarations
        .iter()
        .map(|(_, rule)| rule)
        .filter(|rule| rule.kind == Kind::Selector && rule.extent.contains(&item.at.start))
        .min_by_key(|rule| rule.extent.len());
    match (item.kind, rule) {
        (Kind::Class | Kind::Id, Some(rule)) => rule.extent.clone(),
        _ => item.extent.clone(),
    }
}
