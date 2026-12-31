//! The pinned Angular language server: the Angular compiler's own answers about the templates of
//! components, which no TypeScript server reads.
use std::path::Path;

use super::javascript_bundle::{Bundle, BundlePin};

pub(crate) const LANGUAGE_SERVER: &str = "ngserver";
pub(super) const RELEASE: &str = "22.4.0-next.1";
pub(super) const SERVER: &str = "node_modules/@angular/language-server/index.js";

pub(super) const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_ANGULAR_SERVER_DIR",
    package: None,
    files: 172,
    bytes: 52_871_768,
    digest: [
        0xd0, 0x64, 0xbb, 0x64, 0xac, 0xcd, 0xd9, 0xed, 0x32, 0x3a, 0x15, 0xa1, 0x46, 0x60, 0x59, 0x44, 0x0d, 0xec, 0xe4, 0x0d,
        0x3b, 0x09, 0x55, 0x8c, 0x2d, 0xd9, 0xc5, 0xca, 0x42, 0x61, 0xe8, 0xb8,
    ],
};

/// The server reads the project's own TypeScript first, and the bundle's when the project has
/// none; the Angular language service always comes from the bundle.
pub(super) fn arguments(root: &Path, runner: &Bundle) -> Vec<String> {
    let modules = runner.entry("node_modules");
    vec![
        "--stdio".to_owned(),
        "--tsProbeLocations".to_owned(),
        format!("{},{}", root.display(), modules.display()),
        "--ngProbeLocations".to_owned(),
        modules.display().to_string(),
    ]
}

/// The Angular server's own request for the components whose `templateUrl` is a file.
enum ComponentsWithTemplateFile {}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateFile {
    text_document: lsp_types::TextDocumentIdentifier,
}

impl lsp_types::request::Request for ComponentsWithTemplateFile {
    type Params = TemplateFile;
    type Result = Option<Vec<lsp_types::Location>>;
    const METHOD: &'static str = "angular/getComponentsWithTemplateFile";
}

impl super::Provider {
    /// Whether the Angular compiler of the open project holds `file` as the template of a
    /// component, so that it read the file when it answered.
    pub(crate) fn is_component_template(
        &mut self,
        file: &code_contract::WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, super::failure::Failure> {
        let text_document = lsp_types::TextDocumentIdentifier { uri: self.uri(file)? };
        let components = self
            .session
            .request::<ComponentsWithTemplateFile>(TemplateFile { text_document }, stop)?;
        Ok(components.is_some_and(|components| !components.is_empty()))
    }
}
