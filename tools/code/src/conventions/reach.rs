//! The pinned Fallow's transitive file reach. A degraded or unrecognised trace gives no verdict.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{EvidenceSource, Gap, Origin, WorkspacePath};
use serde::Deserialize;

use super::{install_command, name_of, program, run, unavailable};

pub(crate) struct Impact {
    pub(crate) files: BTreeSet<WorkspacePath>,
    pub(crate) origin: Origin,
}

#[derive(Deserialize)]
struct Trace {
    kind: String,
    seed: WorkspacePath,
    affected_not_shown: BTreeSet<WorkspacePath>,
}

pub(crate) fn read(root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<Impact, Gap> {
    if !root.join("node_modules").is_dir() && !super::packages::declares_nothing(root, stop) {
        let install = install_command(|lock| root.join(lock).is_file());
        return Err(unavailable("node_modules", install.to_owned()));
    }
    let program::Fallow { path, provider } = program::resolve(root)?;
    let trace = trace(&path, root, file, stop).map_err(|reason| {
        unavailable(
            &format!(
                "{} (its impact trace could not be read: {reason})",
                name_of(&provider)
            ),
            "fix the cause that the program names, then ask again".to_owned(),
        )
    })?;
    Ok(Impact {
        files: trace.affected_not_shown,
        origin: Origin { source: EvidenceSource::ConventionSource, program: provider },
    })
}

fn trace(program: &Path, root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<Trace, String> {
    let target = format!("--impact-closure={file}");
    let exit = run::fallow(
        program,
        &["dead-code", &target, "--format", "json", "--no-cache"],
        root,
        stop,
    )?;
    if !exit.stderr.is_empty() {
        return Err(run::no_report(&exit.stderr));
    }
    if !exit.success {
        return Err("the pinned program did not trace this file".to_owned());
    }
    parse(&exit.stdout, file)
}

fn parse(stdout: &[u8], file: &WorkspacePath) -> Result<Trace, String> {
    // The pinned trace output has no schema_version. Admit its kind, exact seed and typed paths.
    let trace: Trace = serde_json::from_slice(stdout).map_err(|error| error.to_string())?;
    if trace.kind != "trace" || trace.seed != *file {
        return Err("the report names a different kind or seed".to_owned());
    }
    Ok(trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_trace_with_the_requested_seed_and_workspace_paths_is_admitted() {
        let file = WorkspacePath::parse("src/seed.ts").expect("a workspace path");
        let report = r#"{"kind":"trace","seed":"src/seed.ts","affected_not_shown":["src/main.ts"],"coordination_gap":[]}"#;
        let trace = parse(report.as_bytes(), &file).expect("pinned trace");
        let expected = WorkspacePath::parse("src/main.ts").expect("a workspace path");
        assert_eq!(trace.affected_not_shown, BTreeSet::from([expected]));
        for (old, replacement) in [
            ("\"kind\":\"trace\"", "\"kind\":\"dead-code\""),
            ("src/seed.ts", "src/other.ts"),
            ("src/main.ts", "../main.ts"),
            ("affected_not_shown", "other"),
        ] {
            assert!(parse(report.replace(old, replacement).as_bytes(), &file).is_err());
        }
    }
}
