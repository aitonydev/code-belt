//! The checkers of component files, which no TypeScript compiler reads: `astro check` for Astro
//! and `vue-tsc` for Vue, each as the project installs it. A workspace that installs one runs it
//! on every change, as the Angular compiler runs, so a use that a rename missed fails the check.
//! An edited component file with no checker names the gap.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{ChangeGap, WorkspacePath};

/// A checker of one kind of component file.
struct Checker {
    extension: &'static str,
    /// The program as the project installs it.
    program: Option<&'static str>,
    /// Its words after the program, for one project or for the whole workspace.
    words: fn(Option<&WorkspacePath>) -> Vec<String>,
    /// Whether it runs once for each project, rather than once for the workspace.
    each_project: bool,
}

const CHECKERS: [Checker; 3] = [
    Checker {
        extension: "astro",
        program: Some("node_modules/.bin/astro"),
        words: |_| vec!["check".to_owned()],
        each_project: false,
    },
    Checker {
        extension: "vue",
        program: Some("node_modules/.bin/vue-tsc"),
        words: |project| {
            let project = project.map_or_else(String::new, |project| format!("./{project}"));
            ["-p", &project, "--noEmit", "--pretty", "false"]
                .map(str::to_owned)
                .to_vec()
        },
        each_project: true,
    },
    Checker { extension: "mdx", program: None, words: |_| Vec::new(), each_project: false },
];

impl Checker {
    /// The program, when the project installs it.
    fn installed(&self, root: &Path) -> Option<String> {
        self.program
            .map(|program| root.join(program))
            .filter(|program| program.is_file())
            .map(|program| program.display().to_string())
    }

    /// Its commands: one for each project, or one for the workspace.
    fn commands(&self, program: &str, projects: &[WorkspacePath]) -> Vec<Vec<String>> {
        let scopes: Vec<Option<&WorkspacePath>> = if self.each_project {
            projects.iter().map(Some).collect()
        } else {
            vec![None]
        };
        scopes
            .into_iter()
            .map(|scope| {
                std::iter::once(program.to_owned())
                    .chain((self.words)(scope))
                    .collect()
            })
            .collect()
    }
}

/// The colour codes of `astro check` would hide the place of each error from the reader. The
/// other checks print no colour with `--pretty false`.
pub(super) const ENVIRONMENT: [(&str, &str); 2] = [("NO_COLOR", "1"), ("FORCE_COLOR", "0")];

/// Whether a file of a change is a component file, which these checkers own.
pub(crate) fn is_checked_component(file: &WorkspacePath) -> bool {
    crate::provider::components::is_component(file)
}

/// The commands of each installed checker, and a gap for each kind of edited component file that
/// no checker reads.
pub(super) fn checks(
    root: &Path,
    projects: &[WorkspacePath],
    edited: &BTreeSet<&WorkspacePath>,
) -> (Vec<Vec<String>>, Vec<ChangeGap>) {
    let mut commands = Vec::new();
    let mut gaps = Vec::new();
    for checker in &CHECKERS {
        match checker.installed(root) {
            Some(program) => commands.extend(checker.commands(&program, projects)),
            None if edited
                .iter()
                .any(|file| has_extension(file, checker.extension)) =>
            {
                gaps.push(unchecked(checker));
            }
            None => {}
        }
    }
    (commands, gaps)
}

fn unchecked(checker: &Checker) -> ChangeGap {
    let (wanted, reason) = checker.program.map_or_else(
        || {
            (
                "an MDX checker".to_owned(),
                "no checker reads MDX, so the edited .mdx files are not checked".to_owned(),
            )
        },
        |program| {
            (
                program.rsplit('/').next().unwrap_or(program).to_owned(),
                format!(
                    "{program} is not installed, so the edited .{} files are not checked",
                    checker.extension
                ),
            )
        },
    );
    ChangeGap::CheckerFallback { wanted, used: "tsrs".to_owned(), reason }
}

fn has_extension(file: &WorkspacePath, extension: &str) -> bool {
    Path::new(file.as_str())
        .extension()
        .is_some_and(|found| found == extension)
}

#[cfg(test)]
#[path = "../../../tests/process/internal/component_checks.rs"]
mod process;
