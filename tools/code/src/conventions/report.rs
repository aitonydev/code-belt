//! The report of `fallow list --plugins --entry-points --workspaces --format json`, read by field
//! name.
//!
//! The pinned Fallow prints no version for this command, so the report is checked by its
//! fields and by its own count of entry points. The pin of the program is the version check.

use std::path::Path;

use code_contract::{Gap, Provider, WorkspacePath};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(super) struct Report {
    pub plugins: Vec<Plugin>,
    pub entry_point_count: usize,
    pub entry_points: Vec<EntryPoint>,
    #[serde(default)]
    pub workspace_diagnostics: Vec<Diagnostic>,
}

/// What Fallow says limits its own analysis of the workspace, such as missing packages.
#[derive(Debug, Deserialize)]
pub(super) struct Diagnostic {
    /// The folder or file that the diagnostic is about, when it names one.
    #[serde(default)]
    pub path: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub message: String,
    #[serde(default)]
    pub degrades_analysis: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct Plugin {
    pub name: String,
}

/// A file that a framework plugin claims, by the plugin's name in `source`.
#[derive(Debug, Deserialize)]
pub(super) struct EntryPoint {
    pub path: String,
    pub source: String,
}

impl EntryPoint {
    /// A workspace configuration can name an external test setup file. Keep
    /// the other evidence, but never treat that pathname as an admitted file.
    pub(super) fn file(&self, provider: &Provider) -> Result<WorkspacePath, Gap> {
        crate::workspace::reported_path(Path::new(&self.path)).ok_or_else(|| {
            super::unavailable(
                &format!(
                    "{} (an entry point is outside the workspace or invalid)",
                    super::name_of(provider)
                ),
                "check the project root and entry points".to_owned(),
            )
        })
    }
}

/// The report, or the reason it is not in the form that the pinned release prints.
pub(super) fn parse(stdout: &[u8]) -> Result<Report, String> {
    let report: Report =
        serde_json::from_slice(stdout).map_err(|error| format!("it is not the report of the pinned release: {error}"))?;
    if report.entry_point_count != report.entry_points.len() {
        return Err(format!(
            "it counts {} entry points and lists {}",
            report.entry_point_count,
            report.entry_points.len()
        ));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"{"plugins":[{"name":"nextjs"}],"entry_point_count":2,
        "entry_points":[{"path":"app/layout.tsx","source":"nextjs"},
                        {"path":"app/page.tsx","source":"nextjs"}]}"#;

    #[test]
    fn a_report_names_each_entry_point_with_its_plugin() {
        let report = parse(REPORT.as_bytes()).expect("a report in the pinned form");
        let found: Vec<(&str, &str)> = report
            .entry_points
            .iter()
            .map(|entry| (entry.path.as_str(), entry.source.as_str()))
            .collect();
        assert_eq!(
            found,
            [("app/layout.tsx", "nextjs"), ("app/page.tsx", "nextjs")]
        );
        assert_eq!(report.plugins[0].name, "nextjs");
    }

    #[test]
    fn a_report_whose_count_disagrees_with_its_list_is_refused() {
        let short = REPORT.replace("\"entry_point_count\":2", "\"entry_point_count\":3");
        let reason = parse(short.as_bytes()).expect_err("the count disagrees");
        assert!(
            reason.contains("counts 3 entry points and lists 2"),
            "{reason}"
        );
    }

    #[test]
    fn an_error_object_is_not_a_report() {
        let error = br#"{"error":true,"message":"invalid root path","exit_code":2}"#;
        assert!(parse(error).is_err());
    }

    #[test]
    fn a_report_without_its_entry_points_is_not_a_report() {
        assert!(parse(br#"{"plugins":[]}"#).is_err());
    }
}
