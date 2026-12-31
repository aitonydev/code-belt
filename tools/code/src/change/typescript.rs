//! Compiler-owned project membership and checks for files outside those projects.
use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{ChangeGap, Refusal, WorkspacePath};

use super::Check;
use super::process::{Observed, check_not_run};
use crate::Ending;
use crate::provider::Language;
use crate::workspace;

mod angular;
mod checker;
mod components;
mod projects;
mod standalone;

pub(crate) use angular::is_angular;
use checker::Compiler;
pub(super) use checker::is_installed;
use projects::project_scope;

const VERIFY: &[&str] = &[
    "--noEmit",
    "--incremental",
    "false",
    "--composite",
    "false",
    "--noCheck",
    "false",
    "--skipLibCheck",
    "false",
    "--pretty",
    "false",
];

const STANDALONE: &[&str] = &[
    "--target",
    "esnext",
    "--module",
    "nodenext",
    "--moduleResolution",
    "nodenext",
    "--allowJs",
    "--checkJs",
    "--jsx",
    "react-jsx",
];

/// Whether the TypeScript check reads a file of a change other than as a source: a template of an
/// Angular application through the Angular compiler, a component file through its framework's
/// checker, and a project config (`tsconfig.app.json`, which a file rename edits) through the
/// compiler that checks the project.
pub(crate) fn is_checked_beside_sources(root: &Path, file: &WorkspacePath) -> bool {
    angular::is_checked_template(root, file) || components::is_checked_component(file) || is_project_config(file)
}

fn is_project_config(file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    path.extension()
        .is_some_and(|extension| extension == "json")
        && path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.starts_with("tsconfig") || stem.starts_with("jsconfig"))
}

/// The compiler, rather than a second glob implementation, says what each project owns.
pub(super) fn checks<'s>(
    root: &Path,
    edited: &super::Texts,
    aliases: &std::collections::BTreeMap<WorkspacePath, WorkspacePath>,
    removed: &BTreeSet<WorkspacePath>,
    stop: &'s dyn Fn() -> bool,
) -> Result<Check<'s>, Ending> {
    let compiler = Compiler::choose(root);
    let (defaults, sources) = inputs(root)?;
    let projects = project_scope(root, compiler.program(), defaults, stop)?;
    let sources = sources_after(root, sources, edited, aliases, removed);
    let mut owned = BTreeSet::new();
    let environment: Vec<_> = components::ENVIRONMENT
        .iter()
        .map(|(name, value)| (*name, std::ffi::OsString::from(value)))
        .collect();
    let (mut commands, project_runs): (Vec<_>, _) = projects
        .iter()
        .map(|project| {
            let command = project_command(&compiler.words, project);
            let run = project_check(root, &command, &environment, stop, &mut owned)?;
            Ok((command, run))
        })
        .collect::<Result<_, Ending>>()?;
    for (destination, source) in aliases {
        if owned.contains(source) {
            owned.insert(destination.clone());
        }
    }
    let unowned: Vec<_> = sources.difference(&owned).cloned().collect();
    let mut standalone = Vec::new();
    if !unowned.is_empty() {
        standalone = compiler.standalone(root, stop)?;
        commands.push(standalone_command(&standalone, &unowned));
    }
    let (templates, unchecked) = angular::checks(root, &projects);
    commands.extend(templates);
    let edited: BTreeSet<&WorkspacePath> = edited.keys().chain(aliases.keys()).collect();
    let (component_checks, components_unchecked) = components::checks(root, &projects, &edited);
    commands.extend(component_checks);
    let gaps = standalone::reached(root, &standalone, &unowned, &edited, stop)?
        .into_iter()
        .map(|file| ChangeGap::UnownedFile { file })
        .chain(compiler.fallback)
        .chain(unchecked)
        .chain(components_unchecked)
        .collect();
    Ok(Check { commands, environment, gaps, project_runs, ..Check::without_compiler(stop) })
}

/// The check of the files that no project owns.
fn standalone_command(compiler: &[String], unowned: &[WorkspacePath]) -> Vec<String> {
    let options = [strictness(unowned), VERIFY].concat();
    let files = unowned.iter().map(|file| format!("./{file}"));
    compiler
        .iter()
        .cloned()
        .chain(options.into_iter().map(str::to_owned))
        .chain(files)
        .collect()
}

/// Plain JavaScript states no types, so a strict check would call each parameter without a comment an
/// error of the change that wrote it. TypeScript's own project for such files is not strict either.
fn strictness(files: &[WorkspacePath]) -> &'static [&'static str] {
    let is_script = |file: &WorkspacePath| {
        Path::new(file.as_str())
            .extension()
            .is_some_and(|extension| {
                ["js", "cjs", "mjs", "jsx"]
                    .iter()
                    .any(|script| extension == *script)
            })
    };
    if files.iter().all(is_script) {
        &["--strict", "false"]
    } else {
        &["--strict"]
    }
}

/// The TypeScript sources of the workspace once the change is made: the edited files join them,
/// removed ones leave, and a moved file is named by its new path. A template is checked by the
/// Angular compiler, not as a TypeScript source, and a stylesheet or a JSON file that the change
/// also edits is checked by its grammar.
fn sources_after(
    root: &Path,
    mut sources: BTreeSet<WorkspacePath>,
    edited: &super::Texts,
    aliases: &std::collections::BTreeMap<WorkspacePath, WorkspacePath>,
    removed: &BTreeSet<WorkspacePath>,
) -> BTreeSet<WorkspacePath> {
    let is_script = |file: &WorkspacePath| Language::of(Path::new(file.as_str())) == Some(Language::TypeScript);
    sources.extend(
        edited
            .keys()
            .filter(|file| is_script(file) && !is_checked_beside_sources(root, file))
            .cloned(),
    );
    sources.retain(|source| !removed.contains(source));
    for (destination, source) in aliases {
        sources.remove(source);
        if is_script(destination) {
            sources.insert(destination.clone());
        }
    }
    sources
}

fn project_command(compiler: &[String], project: &WorkspacePath) -> Vec<String> {
    let mut command = compiler.to_vec();
    command.extend(["--project".to_owned(), format!("./{project}")]);
    command.extend(VERIFY.iter().map(ToString::to_string));
    command
}

/// --listFiles appends the absolute source paths after the normal diagnostics.
/// A filename must never become an error against which a later change is judged.
fn project_check(
    root: &Path,
    command: &[String],
    environment: &[(&str, std::ffi::OsString)],
    stop: &dyn Fn() -> bool,
    owned: &mut BTreeSet<WorkspacePath>,
) -> Result<Observed, Ending> {
    let mut listing = command.to_vec();
    listing.push("--listFiles".to_owned());
    let mut run = super::process::run_listing(root, &listing, environment, stop, &crate::clock::Monotonic)?;
    let bytes = run
        .stdout
        .split_inclusive(|byte| *byte == b'\n')
        .rev()
        .take_while(|line| line.starts_with(b"/"))
        .map(<[u8]>::len)
        .sum::<usize>();
    let paths = run.stdout.split_off(run.stdout.len() - bytes);
    owned.extend(owned_files(root, &listing, paths)?);
    let printed = super::compiler_output::Output::Text.readable(
        &String::from_utf8_lossy(&run.stdout),
        &String::from_utf8_lossy(&run.stderr),
    );
    Ok(Observed { succeeded: matches!(run.end, ait_process::End::Finished(status) if status.success()), printed })
}

/// The workspace paths of the files that the compiler lists. The listing must be UTF-8: a name read
/// with a replacement character would name a file that does not exist, and the real file would be
/// missing from the owned set. A listed file outside the workspace is a library that the compiler
/// reads, so it is not owned.
fn owned_files(root: &Path, check: &[String], stdout: Vec<u8>) -> Result<Vec<WorkspacePath>, Ending> {
    let text = String::from_utf8(stdout).map_err(|error| {
        check_not_run(
            check,
            &format!("the compiler's listing is not UTF-8: {error}"),
        )
    })?;
    let mut owned = Vec::new();
    for line in text.lines() {
        let Ok(relative) = Path::new(line).strip_prefix(root) else {
            continue;
        };
        let path = relative
            .to_str()
            .and_then(|name| WorkspacePath::parse(name).ok())
            .ok_or_else(|| {
                check_not_run(
                    check,
                    &format!("the compiler listed a file that is no workspace path: {line}"),
                )
            })?;
        owned.push(path);
    }
    Ok(owned)
}

/// The admitted compiler scope shares Code Belt's walk, ignore and symbolic-link policies.
fn inputs(root: &Path) -> Result<(Vec<WorkspacePath>, BTreeSet<WorkspacePath>), Refusal> {
    let inputs = workspace::entries(root)
        .into_iter()
        .filter_map(|entry| compiler_input(root, entry).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    let (projects, sources): (Vec<_>, Vec<_>) = inputs.into_iter().partition(|(project, _)| *project);
    let mut projects: Vec<_> = projects.into_iter().map(|(_, file)| file).collect();
    projects.sort();
    Ok((
        projects,
        sources.into_iter().map(|(_, file)| file).collect(),
    ))
}

/// One entry of the walk as an input of the compiler: a project config (`true`) or a
/// TypeScript source (`false`), with its workspace path, or nothing for any other entry.
fn compiler_input(
    root: &Path,
    entry: Result<ignore::DirEntry, ignore::Error>,
) -> Result<Option<(bool, WorkspacePath)>, Refusal> {
    let entry = entry.map_err(|error| Refusal::WorkspaceNotRead { reason: error.to_string() })?;
    let path = entry.path();
    let project = entry.file_name() == "tsconfig.json";
    if !path.is_file() || !project && Language::of(path) != Some(Language::TypeScript) {
        return Ok(None);
    }
    let relative = path
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .and_then(|path| WorkspacePath::parse(path).ok())
        .ok_or_else(|| Refusal::WorkspaceNotRead { reason: "a compiler input has no workspace path".to_owned() })?;
    // Also refuses a symbolic link that leaves the admitted workspace.
    workspace::text(root, &relative).map_err(|reason| Refusal::TargetFileNotRead { file: relative.clone(), reason })?;
    Ok(Some((project, relative)))
}

#[cfg(test)]
#[path = "typescript_tests.rs"]
mod tests;
