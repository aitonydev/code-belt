//! The Angular compiler's check of a TypeScript project: it also type-checks the templates of the
//! components, which no TypeScript compiler reads, so a change that edits a template is verified.

use std::path::Path;

use code_contract::{ChangeGap, WorkspacePath};

use crate::workspace;

/// The Angular compiler that the project installs.
const NGC: &str = "node_modules/.bin/ngc";

/// Whether the workspace is an Angular application: its manifest declares `@angular/core`.
pub(crate) fn is_angular(root: &Path) -> bool {
    WorkspacePath::parse("package.json")
        .ok()
        .and_then(|manifest| workspace::text(root, &manifest).ok())
        .is_some_and(|manifest| crate::conventions::declares_package(manifest.as_bytes(), "@angular/core"))
}

/// Whether a file of a change is a template that the Angular compiler checks.
pub(crate) fn is_checked_template(root: &Path, file: &WorkspacePath) -> bool {
    Path::new(file.as_str())
        .extension()
        .is_some_and(|extension| extension == "html")
        && is_angular(root)
}

/// The Angular compiler's check of each project, or the gap that says the templates go unchecked.
/// The program is named by its absolute path: the runner does not search the workspace for it.
pub(super) fn checks(root: &Path, projects: &[WorkspacePath]) -> (Vec<Vec<String>>, Option<ChangeGap>) {
    if !is_angular(root) {
        return (Vec::new(), None);
    }
    let program = root.join(NGC);
    if !program.is_file() {
        let gap = ChangeGap::CheckerFallback {
            wanted: "ngc".to_owned(),
            used: "tsrs".to_owned(),
            reason: format!("{NGC} is not installed, so the templates of the components are not checked"),
        };
        return (Vec::new(), Some(gap));
    }
    let commands = projects
        .iter()
        .map(|project| {
            [
                program.display().to_string(),
                "-p".to_owned(),
                format!("./{project}"),
            ]
            .into_iter()
            .chain(["--noEmit", "--pretty", "false"].map(str::to_owned))
            .collect()
        })
        .collect();
    (commands, None)
}

#[cfg(test)]
#[path = "../../../tests/process/internal/angular_checks.rs"]
mod process;
