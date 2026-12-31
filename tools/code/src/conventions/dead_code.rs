//! The second method of `unused` and `can-delete`: `fallow dead-code`, which knows the frameworks
//! and reads the script blocks of Astro, Vue and Svelte. This module runs Fallow, reads its report and
//! its entry points, and builds the list that `answer` judges. Where the two methods disagree, the
//! verdict is `answer`'s to qualify. Without a usable report, every TypeScript verdict is incomplete.

mod exports;
pub(crate) use exports::owner_of;
mod keep;
mod report;
mod run;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{EvidenceSource, Gap, Origin, Provider, WorkspacePath};

use super::{name_of, program, unavailable};
use crate::answer::{DeadCode, Entry, Hidden, Second};
use report::{Report, degraded, hidden_folders, place};

/// Asks Fallow once for the question, when the question has a TypeScript declaration. Fallow reads
/// nothing for a question with none.
pub(crate) fn read_second(root: &Path, stop: &dyn Fn() -> bool, typescript: bool) -> Second {
    if !typescript {
        return Second::NotAsked;
    }
    match read_dead_code(root, stop) {
        Ok(dead_code) => Second::Report(dead_code),
        Err(gaps) => Second::Unavailable(gaps),
    }
}

/// Runs the pinned Fallow and reads what it lists and what keeps each entry point. `Err` names the
/// gap that keeps the list from being trusted.
fn read_dead_code(root: &Path, stop: &dyn Fn() -> bool) -> Result<DeadCode, Vec<Gap>> {
    let program::Fallow { path, provider } = program::resolve(root).map_err(|gap| vec![gap])?;
    let stdout = run::dead_code(&path, root, stop).map_err(|reason| {
        vec![unavailable(
            &format!(
                "{} (its report could not be read: {reason})",
                name_of(&provider)
            ),
            "fix the cause that the program names, then ask again".to_owned(),
        )]
    })?;
    let report = report::parse(&stdout).map_err(|reason| {
        vec![unavailable(
            &format!("{} ({reason})", name_of(&provider)),
            program::INSTALL.to_owned(),
        )]
    })?;
    let degraded = degraded(&report, root, &provider, stop);
    if !degraded.is_empty() {
        return Err(degraded);
    }
    let hidden = hidden_folders(&report, &provider)
        .into_iter()
        .map(|(folder, gap)| Hidden { gap, text: text_under(&root.join(folder)) })
        .collect();
    let entries = keep::entries(&path, root, stop, &provider)?;
    from_report(&report, provider, entries).map(|dead_code| DeadCode { hidden, ..dead_code })
}

/// The most bytes of a hidden folder that Code Belt reads to learn which names it spells, 16 MiB.
const HIDDEN_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// The text of every file under a folder, as one string. `None` when a file cannot be read or the
/// folder holds more than Code Belt reads, so that the folder may spell any name.
fn text_under(folder: &Path) -> Option<String> {
    let mut text = String::new();
    for entry in crate::workspace::entries(folder) {
        let entry = entry.ok()?;
        if entry.file_type().is_some_and(|kind| kind.is_file()) {
            text.push_str(&String::from_utf8_lossy(&std::fs::read(entry.path()).ok()?));
            text.push('\n');
        }
        if text.len() > HIDDEN_TEXT_BYTES {
            return None;
        }
    }
    Some(text)
}

/// What Fallow lists, read from its report by the path that each entry names. A path that is not a
/// workspace path is a gap of the report.
fn from_report(report: &Report, provider: Provider, entries: BTreeMap<WorkspacePath, Entry>) -> Result<DeadCode, Vec<Gap>> {
    let files = report
        .unused_files
        .iter()
        .map(|file| place(&file.path, &provider))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let exports = report
        .unused_exports
        .iter()
        .chain(&report.unused_types)
        .map(|export| Ok((place(&export.path, &provider)?, export.export_name.clone())))
        .collect::<Result<BTreeSet<_>, Vec<Gap>>>()?;
    Ok(DeadCode {
        files,
        exports,
        entries,
        hidden: Vec::new(),
        origin: Origin { source: EvidenceSource::ConventionSource, program: provider },
    })
}
