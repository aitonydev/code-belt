//! The declarations that the language server names in a file.

use code_contract::WorkspacePath;
use lsp_types::request::DocumentSymbolRequest;
use lsp_types::{
    DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, PartialResultParams, TextDocumentIdentifier,
    WorkDoneProgressParams,
};

use super::Provider;
use super::failure::{Failure, failed, replay_modified};

impl Provider {
    /// Bounded document-symbol requests preserve input order. Replay only a failed slot
    /// through the ordinary request so the caller gets the server's actual error.
    pub(super) fn symbols_for(
        &mut self,
        files: &[(&WorkspacePath, &String)],
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<DocumentSymbol>>, Failure> {
        let params = files
            .iter()
            .map(|(file, text)| {
                self.open(file, text, stop)?;
                self.symbol_params(file)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let answers = self
            .session
            .request_pipelined::<DocumentSymbolRequest>(params, super::AHEAD, stop)?;
        files
            .iter()
            .zip(answers)
            .map(|(&(file, text), answer)| match answer {
                Some(symbols) => nested_symbols(symbols),
                None => self.symbols_in(file, text, stop),
            })
            .collect()
    }

    /// Reads the protocol's document symbols against the opened source snapshot.
    pub(crate) fn symbols_in(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<DocumentSymbol>, Failure> {
        self.open(file, text, stop)?;
        let params = self.symbol_params(file)?;
        nested_symbols(replay_modified(|| {
            self.session
                .request::<DocumentSymbolRequest>(params.clone(), stop)
        })?)
    }

    fn symbol_params(&self, file: &WorkspacePath) -> Result<DocumentSymbolParams, Failure> {
        Ok(DocumentSymbolParams {
            text_document: TextDocumentIdentifier { uri: self.uri(file)? },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
    }
}

/// The symbols of a document with their holders. An empty list has no holders to preserve.
fn nested_symbols(response: Option<DocumentSymbolResponse>) -> Result<Vec<DocumentSymbol>, Failure> {
    match response {
        None => Ok(Vec::new()),
        Some(DocumentSymbolResponse::Nested(symbols)) => Ok(symbols),
        Some(DocumentSymbolResponse::Flat(symbols)) if symbols.is_empty() => Ok(Vec::new()),
        Some(DocumentSymbolResponse::Flat(_)) => Err(failed(
            "the provider named the symbols without their holders",
        )),
    }
}
