//! The layout of a Java project's own Maven formatter, spring-javaformat or Spotless. Neither reads
//! a text on standard input: each rewrites the sources of its project. So it runs on a copy, in a
//! folder outside the workspace, that holds the poms, the settings of Maven and of the layout, and
//! the two texts of each edited file, and nothing of the workspace is written.

use std::path::{Path, PathBuf};
use std::time::Duration;

use code_contract::WorkspacePath;

use super::Edited;
use super::layout::Staged;
use super::process;
use crate::Ending;
use crate::clock::Monotonic;
use crate::workspace;

/// Each formatter plugin that a pom may name, with the goal that applies its layout. Maven takes
/// the plugin's version from the pom.
const PLUGINS: [(&str, &str); 2] = [
    (
        "spring-javaformat-maven-plugin",
        "io.spring.javaformat:spring-javaformat-maven-plugin:apply",
    ),
    (
        "spotless-maven-plugin",
        "com.diffplug.spotless:spotless-maven-plugin:apply",
    ),
];

/// The files at the root that say how sources are laid out.
const SETTINGS: [&str; 2] = [".editorconfig", ".springjavaformatconfig"];

/// The folder that says how Maven itself runs.
const MAVEN_SETTINGS: &str = ".mvn";

/// How long the formatter may run. It formats a few files; past this the edits stay as they are.
const LIMIT: Duration = Duration::from_mins(1);

pub(crate) struct MavenFormat {
    /// The project's Maven wrapper, or the `mvn` of `PATH`.
    program: String,
    goals: Vec<&'static str>,
    /// `LIMIT`, which a test shortens.
    limit: Duration,
}

impl MavenFormat {
    /// The formatter of a project whose root pom names a formatter plugin.
    pub(crate) fn of(root: &Path) -> Option<Self> {
        let pom = workspace::text(root, &WorkspacePath::parse("pom.xml").ok()?).ok()?;
        let goals: Vec<_> = PLUGINS
            .iter()
            .filter(|(plugin, _)| pom.contains(&format!("<artifactId>{plugin}</artifactId>")))
            .map(|(_, goal)| *goal)
            .collect();
        let wrapper = root.join("mvnw");
        let program = if wrapper.is_file() {
            wrapper.to_str()?.to_owned()
        } else {
            "mvn".to_owned()
        };
        (!goals.is_empty()).then_some(Self { program, goals, limit: LIMIT })
    }

    /// Runs the formatter goals on the copy that [`stage`] wrote.
    pub(super) fn run(&self, copy: &Path, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let command: Vec<String> = [
            self.program.as_str(),
            "--offline",
            "--quiet",
            "--batch-mode",
        ]
        .into_iter()
        .chain(self.goals.iter().copied())
        .map(str::to_owned)
        .collect();
        process::within(self.limit, copy, &command, stop, &Monotonic)
    }
}

/// Writes the copy: what Maven reads of the project, then the two texts of each file, the new one
/// at its own path and the old one beside it under a name of its own.
pub(super) fn stage(root: &Path, copy: &Path, files: Vec<Edited>) -> std::io::Result<Vec<Staged>> {
    // A link that leads out of the workspace is not admitted, so what it names is not copied.
    let admitted = settings(root)
        .into_iter()
        .filter_map(|file| Some((workspace::admitted_path(root, &file).ok()?, file)));
    for (from, file) in admitted {
        std::fs::copy(from, placed(copy, &file)?)?;
    }
    files
        .into_iter()
        .enumerate()
        .map(|(index, file)| {
            let after = placed(copy, &file.file)?;
            let before = after.with_file_name(format!("CodeBefore{index}.java"));
            Staged::write(file, before, after)
        })
        .collect()
}

/// The path of `file` in the copy, with the folders that lead to it.
fn placed(copy: &Path, file: &WorkspacePath) -> std::io::Result<PathBuf> {
    let path = copy.join(file.as_str());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    Ok(path)
}

/// Every pom of the workspace, the settings of the layout, and the files of the Maven folder. A
/// build folder's poms are not the project's.
fn settings(root: &Path) -> Vec<WorkspacePath> {
    let poms = files_of(root)
        .filter(|path| path.ends_with("pom.xml"))
        .filter(|path| !path.iter().any(|part| part == "target"));
    let layout = SETTINGS.map(|name| root.join(name));
    poms.chain(files_of(&root.join(MAVEN_SETTINGS)))
        .chain(layout)
        .filter(|path| path.is_file())
        .filter_map(|path| {
            path.strip_prefix(root)
                .ok()
                .and_then(workspace::reported_path)
        })
        .collect()
}

/// What the walk of a folder finds; a folder that is not there holds nothing.
fn files_of(folder: &Path) -> impl Iterator<Item = PathBuf> {
    workspace::entries(folder)
        .into_iter()
        .filter_map(Result::ok)
        .map(ignore::DirEntry::into_path)
}

#[cfg(test)]
#[cfg(unix)]
#[path = "maven_format_tests.rs"]
mod tests;
