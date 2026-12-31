//! Runs the pinned Fallow on the workspace. Each run has no cache, so Fallow writes nothing into the
//! workspace. A run that exits with a failure code can still have printed its answer, as Fallow does
//! when it finds issues, so each caller reads the output and not only the status.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use code_contract::Provider;

use super::kept::{self, Inputs};
use super::program::is_release_4;
use crate::graph::process::Exit;
use crate::session::NoAnswer;

/// Runs the pinned Fallow with `arguments` on the workspace, and gives its exit whatever the status.
/// `Err` names why Fallow did not run to its end. A run whose inputs are as they were at the last one
/// is not repeated.
pub(super) fn fallow(program: &Path, arguments: &[&str], root: &Path, stop: &dyn Fn() -> bool) -> Result<Exit, String> {
    let asked = (
        program.to_owned(),
        root.to_owned(),
        arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect(),
    );
    let inputs = ait_process::clock::wall_clock().and_then(|(now, _)| Inputs::of(root, now.unix_seconds()));
    if let Some(exit) = inputs
        .as_ref()
        .and_then(|inputs| kept::printed(&asked, inputs))
    {
        return Ok(exit);
    }
    let program = program
        .to_str()
        .ok_or_else(|| "the program path is not text".to_owned())?;
    let mut args: Vec<OsString> = arguments.iter().map(OsString::from).collect();
    args.push(OsString::from("--root"));
    args.push(root.as_os_str().to_owned());
    let environment = BTreeMap::from([(
        OsString::from("PATH"),
        std::env::var_os("PATH").unwrap_or_default(),
    )]);
    let exit = crate::graph::process::exit(program, args, root, environment, stop).map_err(|reason| match reason {
        NoAnswer::Stopped => "the question was stopped".to_owned(),
        NoAnswer::Failed(_, detail) => no_report(detail.as_bytes()),
    })?;
    if let Some(inputs) = &inputs {
        kept::keep(asked, inputs, &exit);
    }
    Ok(exit)
}

/// The reason that Fallow gave no report, from what it printed on standard error.
pub(super) fn no_report(stderr: &[u8]) -> String {
    let detail = String::from_utf8_lossy(stderr);
    if detail.trim().is_empty() {
        return "it gave no report".to_owned();
    }
    format!(
        "it gave no report: {}",
        ait_core::redact::redact(&detail).text().trim()
    )
}

/// The plugins and entry points of the workspace, with the diagnostics that say what limits the
/// analysis, such as missing packages. Fallow 3 prints them with `list`; Fallow 4 has one command
/// for the entry points and another for the diagnostics. `Err` names why no report was given.
pub(super) fn list(program: &Path, provider: &Provider, root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    if !is_release_4(provider) {
        let arguments = [
            "list",
            "--plugins",
            "--entry-points",
            "--workspaces",
            "--format",
            "json",
            "--no-cache",
        ];
        return answered(program, &arguments, root, stop);
    }
    let arguments = [
        "project",
        "info",
        "--plugins",
        "--entry-points",
        "--format",
        "json",
        "--no-cache",
    ];
    let mut report = object(&answered(program, &arguments, root, stop)?)?;
    let arguments = ["project", "workspaces", "--format", "json", "--no-cache"];
    let mut workspaces = object(&answered(program, &arguments, root, stop)?)?;
    let diagnostics = workspaces
        .remove("workspace_diagnostics")
        .ok_or("the report of the workspaces holds no diagnostics")?;
    report.insert("workspace_diagnostics".to_owned(), diagnostics);
    serde_json::to_vec(&report).map_err(|error| error.to_string())
}

/// What Fallow says when it refuses, such as settings written for another major release. It says
/// it in an error document on standard output, not on standard error.
pub(super) fn refusal(stdout: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Refused {
        error: bool,
        message: String,
    }
    let refused: Refused = serde_json::from_slice(stdout).ok()?;
    refused.error.then(|| {
        format!(
            "it refused: {}",
            ait_core::redact::redact(&refused.message).text()
        )
    })
}

fn object(stdout: &[u8]) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    serde_json::from_slice(stdout).map_err(|error| format!("it is not the report of the pinned release: {error}"))
}

/// The output of a command that ends with success when it answers.
fn answered(program: &Path, arguments: &[&str], root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let exit = fallow(program, arguments, root, stop)?;
    if exit.success {
        Ok(exit.stdout)
    } else {
        Err(refusal(&exit.stdout).unwrap_or_else(|| no_report(&exit.stderr)))
    }
}
