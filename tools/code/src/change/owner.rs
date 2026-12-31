//! The owner of an applied change: the one place that writes a plan. The order is fixed. The plan
//! is admitted, then existing files are read through their folders and absent destinations are
//! checked. It prepares the language check and keeps prior bytes and modes in a receipt before any
//! write. It publishes each transition, checks readback, then verifies the project. A failed
//! write, check or stopped change keeps the receipt and the landed transitions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{ChangeIntent, ChangePlan, ChangeRefusal, Refusal, WorkspacePath};

use super::admit::{self, AdmittedFile};
use super::check::{Check, missing_checker};
use super::receipt::Receipts;
use super::refused;
use super::target::Root;
use crate::Ending;
use crate::provider::Language;

mod prepare;
mod settle;
mod write;

pub(crate) use settle::Settled;

/// The new name and the old one of a plan that renames a symbol.
fn renamed_symbol(plan: &ChangePlan) -> Option<(String, String)> {
    let Some(ChangeIntent::Rename { target, new_name, .. }) = &plan.intent else {
        return None;
    };
    let (_, name, _) = target.symbol().ok()?;
    Some((new_name.clone(), name.parts().last()?.clone()))
}

/// Commits a plan: admits it, checks the language, writes each file and verifies the project. The
/// result is `Settled` once a write has started, and an `Ending` before the first write.
pub(crate) fn commit(
    root: &Path,
    plan: &ChangePlan,
    receipts: &Receipts,
    stop: &dyn Fn() -> bool,
    confirm: impl FnOnce() -> Result<(), Ending>,
) -> Result<Settled, Ending> {
    let admitted = admit::admit(plan)?;
    let root_fd = Root::open(root).map_err(root_refusal)?;
    let planned = prepare::read_planned(&root_fd, &admitted, &plan.file_changes)?;
    grammar_checked(&planned, &plan.file_changes)?;
    let aliases = prepare::path_aliases(plan);
    let languages = checked_languages(root, plan, &planned, &admitted, &aliases)?;
    let checks = checks(root, &languages, &planned, &aliases, plan, stop)?;
    Ending::check_stop(stop)?;
    confirm()?;
    prepare::unchanged(&root_fd, &planned)?;
    let folders = prepare::new_folders(&root_fd, &planned)?;
    let receipt = prepare::keep(receipts, root, plan, &planned, &folders)?;
    let checks: Vec<_> = checks
        .into_iter()
        .map(|check| check.measured(root, renamed_symbol(plan)))
        .collect();
    let writes = write::write_each(&root_fd, &planned, &folders, receipt.id(), stop);
    if let Some(ending) = refused_before_any_write(&writes) {
        receipt.discard();
        return Err(ending);
    }
    if writes.blocked.is_none() {
        remove_left_by_moves(&root_fd, plan, &aliases);
    }
    Ok(settle::settle(
        root, &root_fd, plan, &planned, writes, &checks, &receipt,
    ))
}

/// Removes the folders that a move leaves empty: the whole tree of a moved folder, and the folders
/// on the path of each file that moved.
fn remove_left_by_moves(root: &Root, plan: &ChangePlan, aliases: &BTreeMap<WorkspacePath, WorkspacePath>) {
    if let Some(ChangeIntent::Move { from, .. }) = &plan.intent {
        root.remove_empty_tree(from);
    }
    for from in aliases.values() {
        root.remove_left_folders(from);
    }
}

/// The languages whose checks judge the plan. A batch may edit files of several languages and
/// files that no compiler reads, so each language it touches is checked once; any other change has
/// at most one.
fn checked_languages(
    root: &Path,
    plan: &ChangePlan,
    planned: &[prepare::Planned],
    admitted: &[AdmittedFile],
    aliases: &BTreeMap<WorkspacePath, WorkspacePath>,
) -> Result<Vec<Language>, Refusal> {
    if !matches!(plan.intent, Some(ChangeIntent::Batch { .. })) {
        return Ok(checked_language(root, admitted, aliases)?
            .into_iter()
            .collect());
    }
    let languages: BTreeSet<Language> = planned
        .iter()
        .filter_map(|item| compiled_language(root, &item.file))
        .collect();
    Ok(languages.into_iter().collect())
}

/// The language whose compiler reads a file of a batch: a source file, a template or project file
/// that the TypeScript check reads, or the manifest of a Cargo or Go build.
pub(crate) fn compiled_language(root: &Path, file: &WorkspacePath) -> Option<Language> {
    let path = Path::new(file.as_str());
    let manifest = match path.file_name().and_then(std::ffi::OsStr::to_str) {
        Some("Cargo.toml") => Some(Language::Rust),
        Some("go.mod") => Some(Language::Go),
        _ => None,
    };
    let template = || super::typescript::is_checked_beside_sources(root, file).then_some(Language::TypeScript);
    Language::of(path).or(manifest).or_else(template)
}

/// The planned files that the compiler of `language` reads.
fn files_of(root: &Path, language: Language, planned: &[prepare::Planned]) -> Vec<String> {
    planned
        .iter()
        .filter(|item| compiled_language(root, &item.file) == Some(language))
        .map(|item| item.file.to_string())
        .collect()
}

/// The check of each language, read before any write. A plan that no language judges has the
/// check of file presence alone.
fn checks<'s>(
    root: &Path,
    languages: &[Language],
    planned: &[prepare::Planned],
    aliases: &BTreeMap<WorkspacePath, WorkspacePath>,
    plan: &ChangePlan,
    stop: &'s dyn Fn() -> bool,
) -> Result<Vec<Check<'s>>, Ending> {
    if languages.is_empty() {
        return Ok(vec![Check::without_compiler(stop)]);
    }
    let removed = prepare::removed_paths(plan);
    let written = planned.iter().map(|item| &item.file);
    let touched: BTreeSet<WorkspacePath> = written
        .chain(&removed)
        .chain(aliases.keys())
        .cloned()
        .collect();
    languages
        .iter()
        .map(|&language| {
            let mut texts = checked_texts(root, language, prepare::texts_of(planned), aliases);
            if languages.len() > 1 {
                texts.retain(|file, _| compiled_language(root, file) == Some(language));
            }
            let read = || {
                let check = Check::read(root, language, &texts, aliases, &removed, stop)?;
                match language {
                    Language::Rust => check.covering(root, &touched),
                    _ => Ok(check),
                }
            };
            if !matches!(plan.intent, Some(ChangeIntent::Batch { .. })) {
                return read();
            }
            // A batch holds the edits that its caller wrote, so a checker that is not installed
            // leaves them written and unverified, where every other change refuses.
            match missing_checker(root, language).map_or_else(read, |missing| Err(Ending::Unavailable(missing))) {
                Err(Ending::Unavailable(missing)) => Ok(Check::unchecked(
                    missing,
                    &files_of(root, language, planned),
                    stop,
                )),
                other => other,
            }
        })
        .collect()
}

/// The ending of a change that stopped before its first write landed: a file that changed after
/// its plan, or a cancellation. A failed first write is not an ending. It settles as incomplete,
/// with the receipt that holds the bytes it kept.
fn refused_before_any_write(writes: &write::Writes) -> Option<Ending> {
    // A folder that the change created and could not remove keeps the receipt that names it.
    if !writes.changed_nothing() {
        return None;
    }
    match writes.blocked.as_ref()? {
        write::Blocked { file, stop: write::Stop::Changed } => Some(Refusal::SnapshotChanged { file: file.clone() }.into()),
        write::Blocked { stop: write::Stop::Cancelled, .. } => Some(Ending::Cancelled),
        write::Blocked { stop: write::Stop::Unsupported(reason), .. } => {
            Some(refused(ChangeRefusal::UnsupportedWriter { reason: reason.clone() }).into())
        }
        write::Blocked { stop: write::Stop::Failed(_) | write::Stop::Published(_), .. } => None,
    }
}

/// The files of the plan that a language checks. A stylesheet, a SQL file or a JSON file has no
/// compiler that Code Belt runs: its grammar checks it instead.
fn checked_by_language(files: &[AdmittedFile]) -> Vec<&AdmittedFile> {
    files
        .iter()
        .filter(|admitted| grammar_language(&admitted.file).is_none())
        .collect()
}

/// The language whose grammar checks a file, for a stylesheet, a SQL file or a JSON file.
pub(crate) fn grammar_language(file: &WorkspacePath) -> Option<code_contract::LanguageName> {
    crate::syntax::formats::Format::of(Path::new(file.as_str()))
        .map(crate::syntax::formats::Format::language_name)
        .filter(|language| {
            matches!(
                language,
                code_contract::LanguageName::Css | code_contract::LanguageName::Sql | code_contract::LanguageName::Json
            )
        })
}

/// Refuses a plan that leaves a stylesheet, a SQL file or a JSON file with a statement that its grammar does not
/// read and that the file did not already hold, at its own path or at the path it moves from.
fn grammar_checked(planned: &[prepare::Planned], changes: &[code_contract::FileChange]) -> Result<(), Refusal> {
    let before_of = |file: &WorkspacePath| {
        let source = changes.iter().find_map(|change| match change {
            code_contract::FileChange::Rename { from, to } if to == file => Some(from),
            _ => None,
        });
        let file = source.unwrap_or(file);
        planned
            .iter()
            .find(|item| &item.file == file)
            .and_then(|item| item.before.as_deref())
    };
    for item in planned {
        let (Some(after), Some(language)) = (&item.after, grammar_language(&item.file)) else {
            continue;
        };
        let before = before_of(&item.file).unwrap_or_default();
        if !crate::pattern::parses_cleanly(language, &item.file, before, after) {
            return Err(refused(ChangeRefusal::RewrittenNotParsed {
                file: item.file.clone(),
            }));
        }
    }
    Ok(())
}

/// The language whose check judges the plan: the one that most of the moved files are in, when it
/// moves files, since the texts that name them may be in any; otherwise the one of every file.
fn checked_language(
    root: &Path,
    files: &[AdmittedFile],
    aliases: &BTreeMap<WorkspacePath, WorkspacePath>,
) -> Result<Option<Language>, Refusal> {
    if aliases.len() < 2 {
        return language_of(root, &checked_by_language(files));
    }
    let mut counts = BTreeMap::<Language, usize>::new();
    for language in aliases
        .values()
        .filter_map(|from| Language::of(Path::new(from.as_str())))
    {
        *counts.entry(language).or_default() += 1;
    }
    let most = counts.into_iter().max_by_key(|(_, count)| *count);
    Ok(most.map(|(language, _)| language))
}

/// The texts that the check of a language reads: a folder move also edits texts that name the
/// folder, such as a build file, and no compiler takes those.
fn checked_texts(
    root: &Path,
    language: Language,
    mut texts: super::Texts,
    aliases: &BTreeMap<WorkspacePath, WorkspacePath>,
) -> super::Texts {
    if aliases.len() > 1 {
        texts.retain(|file, _| {
            Language::of(Path::new(file.as_str())) == Some(language) || super::typescript::is_checked_beside_sources(root, file)
        });
    }
    texts
}

/// The one language of every file of the plan. A plan of two languages has no single check. A
/// template of an Angular application, a component file and a project config belong to
/// TypeScript: its check reads them.
fn language_of(root: &Path, files: &[&AdmittedFile]) -> Result<Option<Language>, Refusal> {
    let mut found = None;
    for admitted in files {
        let path = Path::new(admitted.file.as_str());
        let template = super::typescript::is_checked_beside_sources(root, &admitted.file).then_some(Language::TypeScript);
        let Some(language) = Language::of(path).or(template) else {
            // A file with no text edit only moves or removes its path, so a syntax-only file needs no
            // compiler; a text edit still needs a provider that checks it.
            if admitted.edits.is_empty()
                && (crate::syntax::language::of(path).is_some() || crate::syntax::formats::Format::of(path).is_some())
            {
                continue;
            }
            return Err(Refusal::NoProviderForFile { file: admitted.file.clone() });
        };
        if found.is_some_and(|known| known != language) {
            return Err(super::malformed(
                "the files of a change must share one language",
            ));
        }
        found = Some(language);
    }
    Ok(found)
}

/// The refusal of a workspace that cannot be opened for descriptor-relative writes.
pub(super) fn root_refusal(fault: super::target::TargetFault) -> Refusal {
    match fault {
        super::target::TargetFault::Unsafe(reason) => Refusal::WorkspaceNotRead { reason },
        super::target::TargetFault::Unsupported(reason) => refused(ChangeRefusal::UnsupportedWriter { reason }),
    }
}

/// The refusal of a file that the change cannot write, or that changed after the plan read it.
pub(super) fn target_refusal(file: &WorkspacePath, fault: super::target::TargetFault) -> Refusal {
    match fault {
        super::target::TargetFault::Unsafe(reason) => refused(ChangeRefusal::UnsafeTarget { file: file.clone(), reason }),
        super::target::TargetFault::Unsupported(reason) => refused(ChangeRefusal::UnsupportedWriter { reason }),
    }
}
