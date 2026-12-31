//! Links and declarations from the admitted files of one workspace read.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    FileAnswer, FileOutcome, FileTarget, FormatReference, Limit, Refs, Refusal, Selector, Uses, WorkspacePath,
};

use crate::syntax::formats::Format;
use crate::workspace;
use crate::{Code, Ending, settled};

use catalog::Catalog;
use domain::Domain;

mod catalog;
mod consumers;
mod deletion;
mod domain;
mod edges;
mod matching;
mod orm;
mod rename;
mod residual;
mod resolve;
mod select;
mod style;
mod theme;
mod unused;
pub(crate) use deletion::{document_links, used_files};
pub(crate) use rename::{Renamed, renames_names};
#[cfg(test)]
#[path = "../tests/process/internal/format_snapshots.rs"]
mod process;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
enum Direction {
    Incoming,
    /// Incoming evidence for a deletion, which also names the SQL in a database that Code Belt reads
    /// only as a statement it does not record, a function body or a table of another schema.
    Deleting,
    Outgoing,
}

impl Code {
    /// Incoming format evidence for a file, anchor, CSS custom property or SQL table.
    pub(crate) fn format_refs(&self, request: &Refs, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        let target = format_file(&request.target)?;
        Some(settled(answer(
            &self.workspace,
            target,
            &request.target,
            Direction::Incoming,
            &stop,
        )))
    }

    /// What may stop the deletion of a SQL table or column: its incoming format evidence, and a gap for
    /// each application file that may use it. `None` for a request that is not about SQL.
    pub(crate) fn format_deletion(&self, request: &Refs, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        let target = format_file(&request.target).filter(|(_, format)| format.is_sql())?;
        Some(settled(answer(
            &self.workspace,
            target,
            &request.target,
            Direction::Deleting,
            &stop,
        )))
    }

    /// Outgoing format evidence for a file or a named target within it.
    pub(crate) fn format_uses(&self, request: &Uses, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        let (file, format) = format_file(&request.target)?;
        if request.usage.is_some() || matches!(request.target, Selector::Anchor { .. }) {
            return Some(Outcome::Refused { refusal: Refusal::NoProviderForFile { file: file.clone() } });
        }
        Some(settled(answer(
            &self.workspace,
            (file, format),
            &request.target,
            Direction::Outgoing,
            &stop,
        )))
    }
}

fn format_file(selector: &Selector) -> Option<(&WorkspacePath, Format)> {
    let (Selector::File { file } | Selector::Anchor { file, .. } | Selector::Symbol { file, .. }) = selector else {
        return None;
    };
    Format::of(Path::new(file.as_str())).map(|format| (file, format))
}

fn answer(
    root: &Path,
    target: (&WorkspacePath, Format),
    selector: &Selector,
    direction: Direction,
    stop: &dyn Fn() -> bool,
) -> Result<FileOutcome, Ending> {
    let (catalog, target, format_references) = evidence(root, target, selector, direction, stop)?;
    let snapshot = catalog.snapshot()?;
    let answer = FileAnswer {
        target,
        module_edges: Vec::new(),
        format_references,
        framework_uses: Vec::new(),
        declaration_uses: Vec::new(),
        limits: vec![
            Limit::FileIgnoredByGit,
            Limit::OtherLanguage,
            Limit::ConsumerOutsideTheWorkspace,
        ],
        snapshot,
    };
    Ok(Outcome::settle(answer, catalog.population, catalog.gaps))
}

/// The catalog of the files read for a target, with the target and its references; the gaps are
/// the catalog's.
fn evidence<'r>(
    root: &'r Path,
    (file, format): (&WorkspacePath, Format),
    selector: &Selector,
    direction: Direction,
    stop: &dyn Fn() -> bool,
) -> Result<(Catalog<'r>, FileTarget, Vec<FormatReference>), Ending> {
    Ending::check_stop(stop)?;
    workspace::admitted_path(root, file).map_err(|reason| {
        if workspace::missing_file(root, file) == Ok(true) {
            Refusal::FormatTargetMissing { target: FileTarget::File { file: file.clone() } }
        } else {
            target_not_read(file, reason)
        }
    })?;
    let mut catalog = Catalog::new(root);
    catalog.parse_file(file, format);
    let (target, extent) = catalog.select(file, selector)?;
    catalog.wanted = style::wanted(&target);
    catalog.note_gaps(file);
    let (format_references, gaps) = match direction {
        Direction::Incoming | Direction::Deleting => {
            let domain = Domain::of_target(&target);
            catalog.read_domains(&[domain], Some(file), stop)?;
            let (mut references, mut gaps) = catalog.incoming(&target, domain, stop)?;
            let consumers = consumers::consumers(root, &target, stop)?;
            references.extend(consumers.references);
            gaps.extend(consumers.gaps);
            if matches!(direction, Direction::Deleting) {
                gaps.extend(catalog.residual_gaps(&target));
            }
            (references, gaps)
        }
        Direction::Outgoing => {
            catalog.read_outgoing(file, extent.as_deref(), stop)?;
            catalog.outgoing(file, extent.as_deref())
        }
    };
    catalog.gaps.extend(gaps);
    Ending::check_stop(stop)?;
    Ok((catalog, target, format_references))
}

fn target_not_read(file: &WorkspacePath, reason: String) -> Refusal {
    Refusal::TargetFileNotRead { file: file.clone(), reason }
}
