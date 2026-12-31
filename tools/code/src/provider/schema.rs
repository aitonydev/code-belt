//! Schema findings returned for one open JSON or YAML document.
use code_contract::{SchemaFinding, SchemaSeverity, WorkspacePath};
use lsp_types::notification::Notification as LspNotification;
use lsp_types::request::Request;
use lsp_types::{Diagnostic, DiagnosticSeverity};

use super::Provider;
use super::failure::{Failure, failed};
use crate::provider::text::{Lines, span_of};

enum ValidateJson {}

enum RegisterYamlContent {}

impl LspNotification for RegisterYamlContent {
    type Params = ();
    const METHOD: &'static str = "yaml/registerContentRequest";
}

impl Request for ValidateJson {
    type Params = String;
    type Result = Vec<Diagnostic>;
    const METHOD: &'static str = "json/validate";
}

impl Provider {
    /// Opens the admitted text and returns the schema findings from its pinned provider.
    pub(crate) fn schema_findings(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<SchemaFinding>, Failure> {
        if self.profile.name == super::yaml::LANGUAGE_SERVER {
            self.session
                .notify::<RegisterYamlContent>(())
                .map_err(|reason| failed(format!("yaml schema content registration: {reason}")))?;
        }
        self.open(file, text, stop)?;
        let uri = self.uri(file)?;
        let diagnostics = match self.profile.name {
            super::json::LANGUAGE_SERVER => self
                .session
                .request::<ValidateJson>(uri.as_str().to_owned(), stop)
                .map_err(Failure::from)?,
            super::yaml::LANGUAGE_SERVER => self
                .session
                .diagnostics(&uri, stop)
                .map_err(Failure::from)?,
            _ => return Err(failed("this provider does not validate schemas")),
        };
        findings(file, text, diagnostics)
    }
}

fn findings(file: &WorkspacePath, text: &str, diagnostics: Vec<Diagnostic>) -> Result<Vec<SchemaFinding>, Failure> {
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let span = span_of(file, &Lines::of(text), diagnostic.range)
                .ok_or_else(|| failed("a schema finding had an invalid source range"))?;
            Ok(SchemaFinding { span, severity: severity(diagnostic.severity), message: diagnostic.message })
        })
        .collect()
}

const fn severity(severity: Option<DiagnosticSeverity>) -> SchemaSeverity {
    match severity {
        Some(DiagnosticSeverity::ERROR) => SchemaSeverity::Error,
        Some(DiagnosticSeverity::WARNING) => SchemaSeverity::Warning,
        Some(DiagnosticSeverity::INFORMATION) => SchemaSeverity::Information,
        Some(DiagnosticSeverity::HINT) => SchemaSeverity::Hint,
        _ => SchemaSeverity::Unknown,
    }
}
