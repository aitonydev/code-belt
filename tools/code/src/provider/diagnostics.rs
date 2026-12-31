//! The diagnostics a server holds for one document, handed to a code action request. A server's
//! quick fixes answer the diagnostics they are handed, so a request without them lists none of
//! the fixes a person would see in an editor.

use code_contract::WorkspacePath;
use lsp_types::request::Request;
use lsp_types::{Diagnostic, DocumentDiagnosticReport, DocumentDiagnosticReportResult, Range, TextDocumentIdentifier};
use serde::{Deserialize, Serialize};

use super::Provider;
use super::failure::{Failure, failed, replay_modified};
use crate::session::{FailureKind, NoAnswer};

/// `textDocument/diagnostic` with no `identifier` field rather than a null one, which the
/// TypeScript 7 server refuses as invalid params.
enum PullDiagnostics {}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    text_document: TextDocumentIdentifier,
}

impl Request for PullDiagnostics {
    type Params = Params;
    type Result = DocumentDiagnosticReportResult;
    const METHOD: &'static str = "textDocument/diagnostic";
}

// The diagnostic protocol permits server cancellation when analysis moves.
// A timeout closes the session. Caller cancellation has its own ending.
fn retry_cancelled<T>(mut pull: impl FnMut() -> (Result<T, NoAnswer>, bool)) -> Result<T, NoAnswer> {
    match pull() {
        (Err(NoAnswer::Failed(FailureKind::Unsettled, _)), false) => pull().0,
        (answer, _) => answer,
    }
}

impl Provider {
    /// The full diagnostic report of an open document; none with an unchanged report.
    pub(super) fn pulled_diagnostics(
        &mut self,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Diagnostic>, Failure> {
        let uri = self.uri(file)?;
        let report = retry_cancelled(|| {
            let answer = replay_modified(|| {
                self.session.request::<PullDiagnostics>(
                    Params { text_document: TextDocumentIdentifier { uri: uri.clone() } },
                    stop,
                )
            });
            (answer, self.session.is_closed())
        })?;
        let DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Full(full)) = report else {
            return Ok(Vec::new());
        };
        Ok(full.full_document_diagnostic_report.items)
    }

    /// Closes a document that the question before left open: a server pushes the diagnostics of a
    /// document when it is opened.
    fn close_left_open(&mut self, file: &WorkspacePath) -> Result<(), Failure> {
        self.take_back(file)?;
        if self.opened.contains_key(file) {
            self.close(std::slice::from_ref(file)).map_err(failed)?;
        }
        Ok(())
    }

    /// Opens `file` and returns its diagnostics that touch `range`: pulled from a server that
    /// offers them, else the ones a server pushes when the document is first opened. A document
    /// that was already open has had its push read past, so it is handed none.
    pub(super) fn open_with_diagnostics(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        range: Range,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Diagnostic>, Failure> {
        let pulls = self.capabilities.offers_diagnostics();
        let fresh = !self.opened.contains_key(file);
        if fresh && !pulls {
            self.close_left_open(file)?;
        }
        self.open(file, text, stop)?;
        let mut diagnostics = if pulls {
            self.pulled_diagnostics(file, stop)?
        } else if fresh {
            let uri = self.uri(file)?;
            self.session
                .diagnostics(&uri, stop)
                .map_err(Failure::from)?
        } else {
            Vec::new()
        };
        diagnostics.retain(|diagnostic| diagnostic.range.start <= range.end && range.start <= diagnostic.range.end);
        Ok(diagnostics)
    }
}

#[test]
fn a_server_cancelled_pull_is_retried_once_only_on_the_same_open_session() {
    for (closed, caller, succeeds, expected) in [
        (false, false, true, 2),
        (false, false, false, 2),
        (true, false, false, 1),
        (false, true, false, 1),
    ] {
        let mut calls = 0;
        let answer = retry_cancelled(|| {
            calls += 1;
            let result = match (caller, succeeds, calls) {
                (true, _, _) => Err(NoAnswer::Stopped),
                (_, true, 2) => Ok(42),
                _ => Err(NoAnswer::Failed(
                    FailureKind::Unsettled,
                    "diagnosis interrupted".to_owned(),
                )),
            };
            (result, closed)
        });
        assert_eq!(calls, expected);
        assert_eq!(answer.ok(), succeeds.then_some(42));
    }
}
