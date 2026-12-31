//! Resolve item macros in the loaded Rust project. A null expansion alone
//! cannot distinguish inactive code from a missing macro.

use std::ops::Range;

use code_contract::WorkspacePath;
use lsp_types::request::Request;
use lsp_types::{NumberOrString, TextDocumentPositionParams};
use serde::{Deserialize, Serialize};

use super::failure::failed;
use super::{AHEAD, Failure, Provider};
use crate::workspace::occurrence_at;

/// A macro call that the closing rule did not settle, with the expansion rust-analyzer printed.
pub(crate) type OpenExpansion = (Range<usize>, Option<String>);

enum Expand {}

#[derive(Serialize, Deserialize)]
struct Expanded {
    expansion: String,
}

impl Request for Expand {
    type Params = TextDocumentPositionParams;
    type Result = Option<Expanded>;
    const METHOD: &'static str = "rust-analyzer/expandMacro";
}

impl Provider {
    pub(crate) fn uses_cargo(&self) -> bool {
        self.serves(super::Language::Rust) && self.project_digest.is_none()
    }

    pub(crate) fn unresolved_expansions(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        sites: &[Range<usize>],
        closed: impl Fn(&str) -> bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<OpenExpansion>, Failure> {
        self.open(file, text, stop)?;
        let mut pending = Vec::new();
        for chunk in sites.chunks(AHEAD) {
            let params = chunk
                .iter()
                .map(|site| {
                    let at = occurrence_at(text, site.start, site.start).map_err(failed)?;
                    self.place(file, &at)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let answers = self
                .session
                .request_pipelined::<Expand>(params, AHEAD, stop)?;
            let expanded = answers.into_iter().map(Option::flatten);
            pending.extend(chunk.iter().zip(expanded).filter_map(|(site, answer)| {
                let expansion = answer.map(|value| value.expansion);
                (!expansion.as_deref().is_some_and(&closed)).then(|| (site.clone(), expansion))
            }));
        }
        if !pending.is_empty() {
            let inactive = self.inactive_regions(file, text, stop)?;
            pending.retain(|(site, _)| !inactive.iter().any(|range| range.contains(&site.start)));
        }
        Ok(pending)
    }

    pub(super) fn inactive_regions(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Range<usize>>, Failure> {
        let items = self.pulled_diagnostics(file, stop)?;
        let lines = super::text::Lines::of(text);
        Ok(items
            .into_iter()
            .filter(|diagnostic| matches!(&diagnostic.code, Some(NumberOrString::String(code)) if code == "inactive_code"))
            .filter_map(|diagnostic| super::text::byte_range(&lines, diagnostic.range))
            .collect())
    }

    pub(crate) fn resolves_path(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        site: &Range<usize>,
        name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Failure> {
        if !text
            .get(site.clone())
            .is_some_and(|path| path.ends_with(name))
        {
            return Ok(false);
        }
        self.open(file, text, stop)?;
        let at = occurrence_at(text, site.end - name.len(), site.end).map_err(failed)?;
        if !self.definitions(file, &at, stop)?.is_empty() {
            return Ok(true);
        }
        Ok(self
            .inactive_regions(file, text, stop)?
            .iter()
            .any(|range| range.contains(&site.start)))
    }
}
