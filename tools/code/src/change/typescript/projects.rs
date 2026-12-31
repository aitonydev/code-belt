//! The project graph of a TypeScript scope: the config of each project, and the configs that the
//! compiler resolves from its references.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;
use oxc_resolver::TsConfig;

use crate::Ending;
use crate::change::process::{check_not_run, run_listing};
use crate::workspace;

#[derive(serde::Deserialize)]
struct ProjectConfig {
    #[serde(default)]
    references: Vec<ProjectReference>,
}

#[derive(serde::Deserialize)]
struct ProjectReference {
    path: PathBuf,
}

/// Default configs and every explicit project reference form the admitted compiler graph.
pub(super) fn project_scope(
    root: &Path,
    compiler: &str,
    defaults: Vec<WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<WorkspacePath>, Ending> {
    let mut pending = defaults;
    let mut seen = BTreeSet::new();
    while let Some(project) = pending.pop() {
        if seen.insert(project.clone()) {
            pending.extend(project_references(root, compiler, &project, stop)?);
        }
    }
    Ok(seen.into_iter().collect())
}

/// The config that the compiler printed. Its output must be UTF-8: a reference with another byte
/// would be renamed, and the config that it names would go unread.
fn project_config(command: &[String], stdout: Vec<u8>) -> Result<ProjectConfig, Ending> {
    let text = String::from_utf8(stdout).map_err(|error| {
        check_not_run(
            command,
            &format!("the compiler's config is not UTF-8: {error}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|_| check_not_run(command, &text))
}

/// The diagnostic of a config that names no TypeScript source, as in a project of plain JavaScript.
/// Such a config owns no file and references no project.
const NO_INPUTS: &str = "TS18003";

/// The diagnostic of a config that names an absent file, as its `extends` does where the packages of
/// a folder are not installed. The compiler then prints no config, though it still checks the project.
const ABSENT_FILE: &str = "TS6053";

/// What the config itself references. The compiler lets no config inherit `references`, so a base
/// that is absent holds none that would go unread.
fn own_config(root: &Path, command: &[String], project: &WorkspacePath) -> Result<ProjectConfig, Ending> {
    let unread = |reason: String| check_not_run(command, &format!("{project} could not be read: {reason}"));
    let text = workspace::text(root, project).map_err(unread)?;
    let path = root.join(project.as_str());
    let config = TsConfig::parse(true, &path, &path, text).map_err(|error| unread(error.to_string()))?;
    let references = config
        .references
        .into_iter()
        .map(|reference| ProjectReference { path: reference.path })
        .collect();
    Ok(ProjectConfig { references })
}

/// The configs that one project references, as the compiler resolves its config. A reference
/// to a folder names the `tsconfig.json` in it.
fn project_references(
    root: &Path,
    compiler: &str,
    project: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<WorkspacePath>, Ending> {
    let verification = [
        compiler.to_owned(),
        "--project".to_owned(),
        format!("./{project}"),
    ];
    let command: Vec<_> = verification
        .iter()
        .cloned()
        .chain(["--showConfig", "--pretty", "false"].map(str::to_owned))
        .collect();
    let output = run_listing(root, &command, &[], stop, &crate::clock::Monotonic)?.stdout;
    let printed = String::from_utf8_lossy(&output);
    if printed.contains(NO_INPUTS) {
        return Ok(Vec::new());
    }
    let config = if printed.contains(ABSENT_FILE) {
        own_config(root, &command, project)?
    } else {
        project_config(&command, output)?
    };
    let bad = |reason: String| check_not_run(&verification, &reason);
    let file = root.join(project.as_str());
    let directory = file
        .parent()
        .ok_or_else(|| bad("project has no directory".to_owned()))?;
    config
        .references
        .into_iter()
        .enumerate()
        .map(|(index, reference)| {
            let path = directory.join(reference.path);
            let path = if path.is_dir() {
                path.join("tsconfig.json")
            } else {
                path
            };
            let path = std::fs::canonicalize(path).map_err(|error| {
                bad(format!(
                    "{project} references[{index}].path could not be resolved: {error}. Restore the referenced project or use --workspace to select a self-contained project."
                ))
            })?;
            path.strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .and_then(|name| WorkspacePath::parse(name).ok())
                .ok_or_else(|| bad("project reference leaves the admitted workspace".to_owned()))
        })
        .collect()
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;
