//! The report of `fallow dead-code --format json`, read by field name. Fallow changes its output
//! between releases, so a report is read only when its release and `schema_version` are ones that
//! Code Belt qualifies. Any other is refused, and the refusal names the version.

use std::path::Path;

use code_contract::{Gap, Provider, WorkspacePath};
use serde::Deserialize;

use crate::conventions::report::Diagnostic;
use crate::conventions::{install_command, name_of, unavailable, widens_only};

/// Each qualified version keeps these required fields and degrading diagnostics unchanged.
const SCHEMA_VERSIONS: [u32; 3] = [11, 12, 13];

/// The qualified schema of Fallow 4, which counts its schemas from 1 again and holds one list of
/// findings, each named by its rule.
const SCHEMA_OF_RELEASE_4: u32 = 1;

/// The fields that name a report. They are read first, so that a report of another schema is
/// refused by its version and not by a field that the schema changed.
#[derive(Deserialize)]
struct Envelope {
    kind: String,
    schema_version: u32,
    /// Only the reports of Fallow 4 name the protocol.
    protocol_version: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Report {
    pub unused_files: Vec<UnusedFile>,
    pub unused_exports: Vec<UnusedExport>,
    pub unused_types: Vec<UnusedExport>,
    pub workspace_diagnostics: Vec<Diagnostic>,
}

/// A file that nothing uses, by its path from the root of the workspace.
#[derive(Debug, Deserialize)]
pub(super) struct UnusedFile {
    pub path: String,
}

/// An export that nothing uses: the file that declares it and the name it is exported under.
#[derive(Debug, Deserialize)]
pub(super) struct UnusedExport {
    pub path: String,
    pub export_name: String,
}

/// The report, or the reason that it is not a dead-code report of the schema that Code Belt reads.
pub(super) fn parse(stdout: &[u8]) -> Result<Report, String> {
    if let Some(reason) = crate::conventions::run::refusal(stdout) {
        return Err(reason);
    }
    let envelope: Envelope =
        serde_json::from_slice(stdout).map_err(|error| format!("it is not a dead-code report: {error}"))?;
    if envelope.kind != "dead-code" {
        return Err(format!(
            "it is a {} report, not a dead-code report",
            envelope.kind
        ));
    }
    if envelope.protocol_version.is_some() {
        return of_release_4(stdout, envelope.schema_version);
    }
    if !SCHEMA_VERSIONS.contains(&envelope.schema_version) {
        return Err(format!(
            "its dead-code report has schema_version {}, and Code Belt reads schema_version 11, 12 or 13",
            envelope.schema_version
        ));
    }
    serde_json::from_slice(stdout).map_err(|error| format!("it is not the qualified dead-code report: {error}"))
}

/// The report of Fallow 4: the lists of the files, exports and types that nothing uses, taken
/// from its findings.
fn of_release_4(stdout: &[u8], schema_version: u32) -> Result<Report, String> {
    #[derive(Deserialize)]
    struct Current {
        findings: Vec<Finding>,
        workspace_diagnostics: Vec<Diagnostic>,
    }
    #[derive(Deserialize)]
    struct Finding {
        rule: String,
        details: serde_json::Value,
    }
    if schema_version != SCHEMA_OF_RELEASE_4 {
        return Err(format!(
            "its Fallow 4 dead-code report has schema_version {schema_version}, and Code Belt reads schema_version {SCHEMA_OF_RELEASE_4}"
        ));
    }
    let unqualified = |error: serde_json::Error| format!("it is not the qualified dead-code report: {error}");
    let current: Current = serde_json::from_slice(stdout).map_err(unqualified)?;
    let mut report = Report {
        unused_files: Vec::new(),
        unused_exports: Vec::new(),
        unused_types: Vec::new(),
        workspace_diagnostics: current.workspace_diagnostics,
    };
    for Finding { rule, details } in current.findings {
        match rule.as_str() {
            "unused-file" => report
                .unused_files
                .push(serde_json::from_value(details).map_err(unqualified)?),
            "unused-export" => report
                .unused_exports
                .push(serde_json::from_value(details).map_err(unqualified)?),
            "unused-type" => report
                .unused_types
                .push(serde_json::from_value(details).map_err(unqualified)?),
            _ => {}
        }
    }
    Ok(report)
}

/// The gaps of the conditions that degrade Fallow's analysis. A folder that Fallow skips hides the
/// uses it holds, so an export used only there would read as unused: every degrading condition is a
/// gap. A missing `node_modules` gets the command that installs the packages the workspace declares,
/// and is no gap when it declares none: there is nothing to install.
pub(super) fn degraded(report: &Report, root: &Path, provider: &Provider, stop: &dyn Fn() -> bool) -> Vec<Gap> {
    let harmless = |diagnostic: &Diagnostic| {
        diagnostic.kind == "node-modules-missing" && super::super::packages::declares_nothing(root, stop)
    };
    report
        .workspace_diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.degrades_analysis
                && hidden_folder(diagnostic).is_none()
                && !only_widens(diagnostic)
                && !harmless(diagnostic)
        })
        .map(|diagnostic| {
            if diagnostic.kind == "node-modules-missing" {
                let install = install_command(|lock| root.join(lock).is_file());
                return unavailable("node_modules", install.to_owned());
            }
            unavailable(
                &format!(
                    "{} ({}: {})",
                    name_of(provider),
                    diagnostic.kind,
                    diagnostic.message
                ),
                "fix the cause that the program names, then ask again".to_owned(),
            )
        })
        .collect()
}

/// The hidden folders that Fallow skipped, each with its gap. Fallow does not read them, so an
/// export used only there reads as unused; the gap stands for a verdict whose name they spell.
pub(super) fn hidden_folders(report: &Report, provider: &Provider) -> Vec<(String, Gap)> {
    report
        .workspace_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.degrades_analysis)
        .filter_map(|diagnostic| {
            let folder = hidden_folder(diagnostic)?;
            let reason = format!(
                "{} ({}: {})",
                name_of(provider),
                diagnostic.kind,
                diagnostic.message
            );
            Some((
                folder.to_owned(),
                unavailable(
                    &reason,
                    "fix the cause that the program names, then ask again".to_owned(),
                ),
            ))
        })
        .collect()
}

/// Whether the condition only makes Fallow report more uses, as for the framework answers. A
/// skipped folder is not one of these here: its uses are hidden from this report.
fn only_widens(diagnostic: &Diagnostic) -> bool {
    diagnostic.kind != "skipped-source-dotdir" && widens_only(&diagnostic.kind, diagnostic.reason.as_deref())
}

fn hidden_folder(diagnostic: &Diagnostic) -> Option<&str> {
    (diagnostic.kind == "skipped-source-dotdir")
        .then_some(diagnostic.path.as_deref())
        .flatten()
}

/// A path that Fallow names, as a workspace path. One that is not is a gap of the report.
pub(super) fn place(path: &str, provider: &Provider) -> Result<WorkspacePath, Vec<Gap>> {
    WorkspacePath::parse(path).map_err(|error| {
        vec![unavailable(
            &format!(
                "{} (it names {path:?}, which is not a workspace path: {error})",
                name_of(provider)
            ),
            "fix the cause that the program names, then ask again".to_owned(),
        )]
    })
}

#[cfg(test)]
mod tests {
    use code_contract::EvidenceSource;

    use super::*;

    const REPORT: &str = r#"{"kind":"dead-code","schema_version":11,"version":"3.53.0",
        "unused_files":[{"path":"src/orphan.ts","finding_id":"x"}],
        "unused_exports":[{"path":"src/lib/format.ts","export_name":"unusedHelper","line":5}],
        "unused_types":[{"path":"src/lib/format.ts","export_name":"UnusedT","is_type_only":true}],
        "workspace_diagnostics":[{"path":"node_modules","kind":"node-modules-missing",
            "message":"'node_modules' does not exist","degrades_analysis":true},
            {"path":".","kind":"boundaries-not-configured","message":"no boundaries"}]}"#;

    #[test]
    fn settings_that_fallow_refuses_are_named_in_its_own_words() {
        let refused = br#"{"schema_version":1,"error":true,"message":"Run `fallow migrate v4`.","exit_code":2}"#;
        assert_eq!(
            parse(refused).unwrap_err(),
            "it refused: Run `fallow migrate v4`."
        );
    }

    #[test]
    fn a_report_of_the_read_schema_gives_its_lists_by_field_name() {
        let report = parse(REPORT.as_bytes()).expect("a report of schema 11");
        assert_eq!(report.unused_files[0].path, "src/orphan.ts");
        assert_eq!(report.unused_exports[0].export_name, "unusedHelper");
        assert_eq!(report.unused_types[0].export_name, "UnusedT");
        assert_eq!(report.workspace_diagnostics[0].kind, "node-modules-missing");
        assert!(report.workspace_diagnostics[0].degrades_analysis);
        assert!(!report.workspace_diagnostics[1].degrades_analysis);
    }

    #[test]
    fn the_pinned_fallow_355_report_keeps_the_qualified_dead_code_fields() {
        let current = REPORT.replace("\"schema_version\":11", "\"schema_version\":12");
        let report = parse(current.as_bytes()).expect("Fallow 3.55 schema 12 is qualified");
        assert_eq!(report.unused_files[0].path, "src/orphan.ts");
        assert_eq!(report.unused_exports[0].export_name, "unusedHelper");
        assert!(report.workspace_diagnostics[0].degrades_analysis);
    }

    #[test]
    fn the_pinned_fallow_358_report_keeps_the_qualified_dead_code_fields() {
        let current = REPORT.replace("\"schema_version\":11", "\"schema_version\":13");
        let report = parse(current.as_bytes()).expect("Fallow 3.58 schema 13 is qualified");
        assert_eq!(report.unused_files[0].path, "src/orphan.ts");
        assert_eq!(report.unused_types[0].export_name, "UnusedT");
        assert!(report.workspace_diagnostics[0].degrades_analysis);
    }

    const RELEASE_4: &str = r#"{"kind":"dead-code","protocol_version":1,"schema_version":1,"version":"4.1.0",
        "findings":[
            {"rule":"unused-file","details":{"path":"src/orphan.ts"}},
            {"rule":"unused-export","details":{"path":"src/lib/format.ts","export_name":"unusedHelper"}},
            {"rule":"unused-type","details":{"path":"src/lib/format.ts","export_name":"UnusedT"}},
            {"rule":"unused-dependency","details":{"package_name":"left-pad"}}],
        "workspace_diagnostics":[{"path":"node_modules","kind":"node-modules-missing",
            "message":"'node_modules' does not exist","degrades_analysis":true}]}"#;

    #[test]
    fn the_pinned_fallow_4_report_gives_the_same_lists_from_its_findings() {
        let report = parse(RELEASE_4.as_bytes()).expect("Fallow 4 schema 1 is qualified");
        assert_eq!(report.unused_files.len(), 1);
        assert_eq!(report.unused_files[0].path, "src/orphan.ts");
        assert_eq!(report.unused_exports.len(), 1);
        assert_eq!(report.unused_exports[0].export_name, "unusedHelper");
        assert_eq!(report.unused_types[0].export_name, "UnusedT");
        assert!(report.workspace_diagnostics[0].degrades_analysis);
    }

    #[test]
    fn a_fallow_4_report_of_another_schema_or_shape_is_not_read() {
        let newer = RELEASE_4.replace("\"schema_version\":1,", "\"schema_version\":2,");
        let reason = parse(newer.as_bytes()).expect_err("schema 2 is not qualified");
        assert!(reason.contains("schema_version 2"), "{reason}");
        let unnamed = RELEASE_4.replace(
            "\"export_name\":\"unusedHelper\"",
            "\"name\":\"unusedHelper\"",
        );
        assert!(parse(unnamed.as_bytes()).is_err());
    }

    #[test]
    fn a_report_of_another_schema_is_refused_by_name_with_its_version() {
        let newer = REPORT.replace("\"schema_version\":11", "\"schema_version\":14");
        let reason = parse(newer.as_bytes()).expect_err("schema 14 is not qualified");
        assert!(
            reason.contains("schema_version 14, and Code Belt reads schema_version 11, 12 or 13"),
            "{reason}"
        );
    }

    #[test]
    fn a_report_of_another_command_or_no_json_is_not_read() {
        let list = REPORT.replace("\"kind\":\"dead-code\"", "\"kind\":\"list\"");
        assert!(
            parse(list.as_bytes())
                .expect_err("another kind")
                .contains("list report")
        );
        assert!(parse(b"WARN not json").is_err());
        assert!(parse(br#"{"error":true}"#).is_err());
    }

    #[test]
    fn a_missing_node_modules_is_the_gap_that_names_the_install_command() {
        let report = parse(REPORT.as_bytes()).expect("a report of schema 11");
        let fallow = Provider { name: "fallow".to_owned(), version: "3.53.0".to_owned() };
        let gaps = degraded(
            &report,
            Path::new("/nonexistent/workspace"),
            &fallow,
            &|| false,
        );
        assert_eq!(
            gaps,
            vec![Gap::EvidenceSourceUnavailable {
                source: EvidenceSource::ConventionSource,
                program: "node_modules".to_owned(),
                install: "npm install".to_owned(),
            }]
        );
    }

    #[test]
    fn a_hidden_folder_that_fallow_skips_is_a_gap_kept_for_the_names_it_spells() {
        // `.storybook/preview.ts` may be the only user of an export; skipping it reads the export as
        // unused, so the folder is kept apart from the report's other degrading conditions.
        let hidden = REPORT.replace("node-modules-missing", "skipped-source-dotdir");
        let report = parse(hidden.as_bytes()).expect("a report of schema 11");
        let fallow = Provider { name: "fallow".to_owned(), version: "3.58.0".to_owned() };
        assert_eq!(
            degraded(
                &report,
                Path::new("/nonexistent/workspace"),
                &fallow,
                &|| false
            ),
            []
        );
        let folders: Vec<String> = hidden_folders(&report, &fallow)
            .into_iter()
            .map(|(folder, _)| folder)
            .collect();
        assert_eq!(folders, ["node_modules"]);
    }
}
