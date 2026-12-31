//! The complete prospective source set of one language, before and after a uses question.
use crate::provider::Language;
use crate::{Ending, workspace};
use code_contract::{Gap, Refusal, WorkspacePath};
use std::path::Path;

pub(super) struct Inputs {
    language: Language,
    pub(super) files: workspace::Digests,
    embeddings: workspace::Digests,
    pub(super) gaps: Vec<Gap>,
}

impl Inputs {
    pub(super) fn read(
        root: &Path,
        file: &WorkspacePath,
        text: &str,
        language: Language,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        let view = workspace::View::new(root.to_owned());
        let inventory = view.files(None, stop)?;
        let corpus = workspace::Corpus::from_entries(&view, language, &inventory.entries)?;
        let imports = crate::graph::AlternateImports::read(&view, language, std::iter::once((file, text)), stop)?;
        let mut files = corpus.source_digests()?;
        // Template bytes participate in the snapshot, never in the set of
        // definition locations a language provider can return.
        let mut embeddings: workspace::Digests = files
            .extract_if(.., |path, _| {
                !workspace::is_source(Path::new(path.as_str()), language)
            })
            .collect();
        let mut gaps = corpus.into_gaps();
        gaps.retain(|gap| !matches!(gap, Gap::UnreadLanguage { .. }));
        gaps.extend(imports.gap(file));
        crate::question::combine(&mut embeddings, imports.read)?;
        let digest = blake3::hash(text.as_bytes());
        if let Some(previous) = files.insert(file.clone(), digest)
            && previous != digest
        {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
        Ok(Self { language, files, embeddings, gaps })
    }

    /// The name of the source set that was read.
    pub(super) fn name(mut self) -> String {
        self.files.append(&mut self.embeddings);
        workspace::snapshot_name(&self.files)
    }

    pub(super) fn finish(&mut self, root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<String, Ending> {
        let text = workspace::text(root, file).map_err(|_| Refusal::SnapshotChanged { file: file.clone() })?;
        let mut now = Self::read(root, file, &text, self.language, stop)?;
        self.files.append(&mut self.embeddings);
        now.files.append(&mut now.embeddings);
        workspace::view::require_same(&self.files, &now.files)?;
        self.gaps.extend(now.gaps);
        Ok(workspace::snapshot_name(&now.files))
    }
}
