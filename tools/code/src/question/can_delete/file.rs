//! Live module, document and convention evidence for file and anchor deletion.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    EvidenceSource, FileAnswer, FileOutcome, Gap, Limit, Origin, Provider, Refs, Refusal, Selector, WorkspacePath,
};

use crate::answer::Second;
use crate::conventions::dead_code::read_second;
use crate::provider::Language;
use crate::question::snapshot::{combine, verify_inputs};
use crate::question::{Ending, settled, unchanged};
use crate::syntax::formats::Format;
use crate::{Code, conventions, format_edges, graph, workspace};

mod declared;

impl Code {
    /// Live incoming evidence of a file or an anchor selected for deletion.
    pub(crate) fn can_delete_file(&self, request: &Refs, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        match &request.target {
            Selector::File { file } if supported(file) => Some(settled(self.whole_file(file, &request.target, &stop))),
            Selector::Anchor { file, .. } => Some(settled(self.anchor_judgment(request, file, &stop))),
            Selector::Symbol { file, .. } if declares_names(file) => self
                .format_deletion(request, &stop)
                .or_else(|| self.format_refs(request, &stop)),
            _ => None,
        }
    }

    /// A Go or Java file is judged by what it declares, any other by the module graph.
    fn whole_file(&self, file: &WorkspacePath, selector: &Selector, stop: &dyn Fn() -> bool) -> Result<FileOutcome, Ending> {
        if declared::judged_by_declarations(file) {
            return self.declarations_judgment(file, selector, stop);
        }
        file_judgment(self.workspace(), file, selector, stop)
    }

    fn anchor_judgment(&self, request: &Refs, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<FileOutcome, Ending> {
        let root = self.workspace();
        let file = admitted_file(root, file)?;
        let before = workspace::capture(root, stop);
        let mut documents = format_edges::document_links(root, &file, &request.target, stop)?;
        documents
            .gaps
            .extend(verify_inputs(root, &file, before, stop)?);
        let population = u32::try_from(documents.read.len()).unwrap_or(u32::MAX);
        Ok(Outcome::settle(
            FileAnswer {
                target: documents.target,
                module_edges: Vec::new(),
                format_references: documents.references,
                framework_uses: Vec::new(),
                declaration_uses: Vec::new(),
                snapshot: unchanged(root, &documents.read)?,
                limits: limits(),
            },
            population,
            documents.gaps,
        ))
    }
}

/// Whether a name of this file is declared by its format, not by a language provider.
pub(super) fn declares_names(file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    Language::of(path).is_none() && Format::of(path).is_some()
}

fn supported(file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    Language::of(path).is_some() || Format::of(path).is_some()
}

fn admitted_file(root: &Path, file: &WorkspacePath) -> Result<WorkspacePath, Refusal> {
    graph::physical_file(root, file).map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })
}

fn file_judgment(
    root: &Path,
    requested: &WorkspacePath,
    selector: &Selector,
    stop: &dyn Fn() -> bool,
) -> Result<FileOutcome, Ending> {
    let file = admitted_file(root, requested)?;
    let source = workspace::target_text(root, &file)?;
    let before = workspace::capture(root, stop);
    let (sources, gaps) = workspace::sources(root, None)?;
    let graph = graph::module_edges(root, &sources, gaps, stop)?;
    let documents = format_edges::document_links(root, &file, selector, stop)?;
    let mut read = workspace::Digests::from([(file.clone(), blake3::hash(source.as_bytes()))]);
    combine(&mut read, graph.read)?;
    combine(&mut read, documents.read)?;
    let naming = graph::Naming::new(root, &file, stop);
    let mut gaps: Vec<Gap> = graph
        .gaps
        .into_iter()
        .filter(|gap| naming.may_name(gap))
        .collect();
    gaps.extend(documents.gaps);
    let (frameworks, convention_gaps) = conventions::read(root, stop);
    gaps.extend(convention_gaps);
    gaps.extend(frameworks.unread().iter().cloned());
    let mut value = FileAnswer {
        target: documents.target,
        module_edges: graph
            .edges
            .into_iter()
            .filter(|edge| edge.to == file && edge.from.file() != &file)
            .collect(),
        format_references: documents.references,
        framework_uses: frameworks.uses_where(|entry| entry == &file),
        declaration_uses: Vec::new(),
        snapshot: String::new(),
        limits: limits(),
    };
    let (cargo_use, cargo_gaps) = graph::cargo_root_use(root, &file, stop)?;
    value.framework_uses.extend(cargo_use);
    gaps.extend(cargo_gaps);
    if value.nothing_depends_on_the_target()
        && gaps.is_empty()
        && Language::of(Path::new(file.as_str())) == Some(Language::TypeScript)
    {
        gaps.extend(verify_fallow(root, &file, stop));
    }
    gaps.extend(verify_inputs(root, &file, before, stop)?);
    value.snapshot = unchanged(root, &read)?;
    let population = u32::try_from(read.len()).unwrap_or(u32::MAX);
    Ok(Outcome::settle(value, population, gaps))
}

fn limits() -> Vec<Limit> {
    vec![
        Limit::OtherLanguage,
        Limit::FileIgnoredByGit,
        Limit::ConsumerOutsideTheWorkspace,
        Limit::NameBuiltFromStrings,
        Limit::MacroBody,
    ]
}

fn verify_fallow(root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Vec<Gap> {
    match read_second(root, stop, true) {
        Second::Report(report) if !report.files.contains(file) => vec![Gap::SourcesDisagree {
            file: file.clone(),
            at: Vec::new(),
            first: Box::new(Origin {
                source: EvidenceSource::ModuleGraph,
                program: Provider { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() },
            }),
            second: Box::new(report.origin),
        }],
        Second::Unavailable(gaps) => gaps,
        _ => Vec::new(),
    }
}
