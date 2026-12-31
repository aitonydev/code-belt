use super::super::capability::Advertised;
use super::super::disk::Disk;
use super::super::failure::Failure;
use super::super::profile::{Language, Profile, Readiness};
use super::super::rust_project::Project;
use crate::session::{Budget, Session, SessionEnd};
use code_contract::WorkspacePath;
use lsp_types::notification::DidCloseTextDocument;
use lsp_types::{DidCloseTextDocumentParams, GotoDefinitionResponse, Location, TextDocumentIdentifier};
use std::collections::HashMap;
#[cfg(all(test, target_os = "linux"))]
use std::path::Path;
use std::path::PathBuf;

pub(crate) struct Provider {
    pub(in crate::provider) session: Session,
    /// The files that the server was given, each with the digest of the text it was given, so that
    /// no text is given twice and a kept session can close them.
    pub(in crate::provider) opened: HashMap<WorkspacePath, blake3::Hash>,
    /// The files that the last question left open, each with the digest of the text it was given. The
    /// session closes those that the next question does not open.
    pub(in crate::provider) carried: HashMap<WorkspacePath, blake3::Hash>,
    /// The disk as the server was last told of it; `None` when nobody tells it.
    pub(in crate::provider) disk: Option<Disk>,
    /// The worktree that the server answers for. Its texts are read here.
    pub(in crate::provider) root: PathBuf,
    /// The folder that the server was started in. Its URIs name files here.
    pub(in crate::provider) home: PathBuf,
    pub(in crate::provider) profile: &'static Profile,
    pub(in crate::provider) version: String,
    /// Why the answers of the server could still change, when it did not finish loading.
    pub(in crate::provider) not_ready: Option<String>,
    pub(in crate::provider) capabilities: Advertised,
    pub(in crate::provider) workspace_lock_absent: Option<PathBuf>,
    pub(in crate::provider) project_digest: Option<blake3::Hash>,
    /// The folder of the cache that the server works in, held for as long as it runs.
    pub(in crate::provider) _cache: Option<crate::cache::Folder>,
    /// The references that were asked ahead, by file and place, until the question that needs
    /// one takes it. A question ends with them, so a later one never reads a stale list.
    pub(in crate::provider) prefetched: HashMap<(WorkspacePath, (u32, u32)), Vec<Location>>,
    /// The definitions that were asked ahead, kept in the same way.
    pub(in crate::provider) defined: HashMap<(WorkspacePath, (u32, u32)), Option<GotoDefinitionResponse>>,
}

impl Provider {
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn with_session_for_test(root: &Path, session: Session, language: Language) -> Self {
        Self {
            session,
            opened: HashMap::new(),
            carried: HashMap::new(),
            disk: None,
            root: root.to_path_buf(),
            home: root.to_path_buf(),
            profile: language.profile(),
            version: "test".to_owned(),
            not_ready: None,
            capabilities: Advertised::default(),
            workspace_lock_absent: None,
            project_digest: None,
            _cache: None,
            prefetched: HashMap::new(),
            defined: HashMap::new(),
        }
    }

    /// Whether this is the server of `language`.
    pub(crate) fn serves(&self, language: Language) -> bool {
        self.profile.name == language.profile().name
    }

    pub(crate) fn resolution_is_current(&self, admitted: Option<&Project>) -> bool {
        self.workspace_lock_absent
            .as_ref()
            .is_none_or(|path| matches!(path.try_exists(), Ok(false)))
            && (self.profile.readiness != Readiness::Quiescent
                || admitted.map_or_else(
                    || Project::current(&self.root, self.project_digest),
                    |project| self.project_digest == Some(project.digest),
                ))
    }

    /// Why the answers of the server could still change: it had not finished loading, so it
    /// is asked nothing.
    pub(crate) fn not_ready(&self) -> Option<&str> {
        self.not_ready.as_deref()
    }

    /// Ends the server of this provider within `settle`, and says how it settled.
    pub(crate) fn end(self, settle: Budget) -> SessionEnd {
        self.session.shutdown(settle)
    }

    /// Whether the server of this provider still runs.
    pub(crate) fn running(&mut self) -> bool {
        self.session.running()
    }

    /// Whether the server offers the type hierarchy in its answer to the first request.
    pub(crate) const fn offers_type_hierarchy(&self) -> bool {
        self.capabilities.offers_type_hierarchy()
    }

    /// The provider as an answer names it: the name that Code Belt is configured with, and the
    /// version that the server reports of itself.
    pub(crate) fn info(&self) -> code_contract::Provider {
        code_contract::Provider { name: self.profile.name.to_owned(), version: self.version.clone() }
    }

    /// Ends a question on a kept session. The next question starts with no file open: each one that it
    /// does not open itself is closed before it asks anything, so no question changes the answer
    /// of a later one. A file that both open stays open, which saves the server its analysis. A
    /// server that chooses nothing by its open files keeps a bounded number of them.
    pub(crate) fn forget(&mut self) -> Result<(), String> {
        if self.session.is_closed() {
            return Err("the provider session is closed".to_owned());
        }
        self.prefetched.clear();
        self.defined.clear();
        if self.profile.keeps_open >= self.opened.len() {
            return Ok(());
        }
        for (file, given) in std::mem::take(&mut self.opened) {
            let uri = self.uri(&file).map_err(|_| format!("{file} has no URI"))?;
            self.session.leave(uri);
            self.carried.insert(file, given);
        }
        Ok(())
    }

    /// Takes a file back from the last question, when the server still holds it open.
    pub(in crate::provider) fn take_back(&mut self, file: &WorkspacePath) -> Result<(), Failure> {
        if let Some(given) = self.carried.remove(file) {
            let uri = self.uri(file)?;
            if self.session.take_back(&uri) {
                self.opened.insert(file.clone(), given);
            }
        }
        Ok(())
    }

    /// Brings the server to the disk as it is now, so that it judges the bytes of this question's own
    /// time: it is told of each file that changed since the last question, and a file still open
    /// with other bytes is closed. An error means that it must start again.
    pub(crate) fn follow_the_disk(&mut self) -> Result<(), String> {
        if let Some(before) = &self.disk {
            let now = Disk::of(&self.root, self.profile).ok_or("the server follows its files by itself")?;
            let changes = now
                .changes_since(before, &self.root)
                .ok_or("the installed packages changed")?;
            self.tell(changes)?;
            self.disk = Some(now);
        }
        let files: Vec<_> = self.opened.keys().collect();
        let now = crate::workspace::snapshot(&self.root, &files);
        let changed: Vec<_> = self
            .opened
            .iter()
            .filter(|(file, given)| now.get(*file) != Some(*given))
            .map(|(file, _)| file.clone())
            .collect();
        self.close(&changed)
    }

    pub(in crate::provider) fn close(&mut self, files: &[WorkspacePath]) -> Result<(), String> {
        for file in files {
            if self.opened.remove(file).is_some() {
                self.documents_changed();
            }
            let uri = self.uri(file).map_err(|_| format!("{file} has no URI"))?;
            self.session
                .notify::<DidCloseTextDocument>(DidCloseTextDocumentParams { text_document: TextDocumentIdentifier { uri } })?;
        }
        Ok(())
    }
}
