//! The files and declarations that a change set selects: named files as they are now, or the
//! difference that a Git change set makes to each file.

mod declarations;
mod git;
mod previous;
mod symbol;

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{ChangeSet, ChangedDeclaration, EvidenceSource, Gap, Limit, ReachDepth, Reached, WorkspacePath};

use self::declarations::Written;
pub(super) use self::previous::Previous;
use crate::Code;
use crate::graph::physical_file;
use crate::provider::Language;
use crate::question::Ending;
use crate::session;
use crate::workspace::{self, Sources};

#[derive(Default)]
pub(super) struct Changes {
    pub files: BTreeSet<WorkspacePath>,
    pub declarations: Vec<ChangedDeclaration>,
    pub gaps: Vec<Gap>,
    /// The limits that the reading of a changed symbol names.
    pub limits: Vec<Limit>,
    pub start: Start,
    pub previous: Option<Previous>,
}

/// Where the walk over module edges begins.
#[derive(Default)]
pub(super) enum Start {
    /// At the changed files: their dependents are reached at depth one.
    #[default]
    Files,
    /// At the files that refer to a changed symbol. Each is reached by that reference at depth one,
    /// and its dependents follow through module edges.
    Symbol { referring: Vec<Reached> },
}

impl Changes {
    pub(super) fn typescript_seed(&self, sources: &Sources, depth: ReachDepth) -> Option<&WorkspacePath> {
        if depth != ReachDepth::Transitive || !matches!(self.start, Start::Files) {
            return None;
        }
        let file = self.files.first().filter(|_| self.files.len() == 1)?;
        let (language, _) = sources.get(file)?;
        (*language == Language::TypeScript).then_some(file)
    }

    pub(super) fn read(
        code: &Code,
        request: &code_contract::Reach,
        sources: &mut Sources,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        let root = code.workspace();
        let change = &request.change;
        match change {
            ChangeSet::Files { files } => Self::files(root, files, sources, stop),
            ChangeSet::Symbol { file, name, line } => symbol::read(code, file, name, *line, request.depth, sources, stop),
            ChangeSet::Staged {} | ChangeSet::Range { .. } => Self::git(root, change, stop),
        }
    }

    fn files(root: &Path, files: &[WorkspacePath], sources: &mut Sources, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let mut selected = Self::default();
        for file in files {
            Ending::check_stop(stop)?;
            selected.select(root, file, sources);
        }
        Ok(selected)
    }

    fn select(&mut self, root: &Path, requested: &WorkspacePath, sources: &mut Sources) {
        let file = match physical_file(root, requested) {
            Ok(file) => file,
            Err(reason) => {
                self.gaps
                    .push(Gap::UnreadableFile { file: requested.clone(), reason });
                return;
            }
        };
        if !self.files.insert(file.clone()) {
            return;
        }
        let source = Language::of(Path::new(file.as_str()))
            .ok_or_else(|| no_syntax(&file))
            .and_then(|language| {
                workspace::text(root, &file)
                    .map(|text| (language, text))
                    .map_err(|reason| Gap::UnreadableFile { file: file.clone(), reason })
            });
        match source {
            Ok((language, text)) => {
                let facts = Written { file: &file, text: &text, language }.selected();
                self.include(facts);
                sources.insert(file, (language, text));
            }
            Err(gap) => self.gaps.push(gap),
        }
    }

    fn git(root: &Path, change: &ChangeSet, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let mut selected = Self::default();
        if !session::installed("git") {
            selected.gaps.push(Gap::EvidenceSourceUnavailable {
                source: EvidenceSource::ModuleGraph,
                program: "git".to_owned(),
                install: "Install Git and put it on PATH.".to_owned(),
            });
            return Ok(selected);
        }
        let git = git::Git::open(root, change, stop)?;
        selected.gaps.extend(git.drift()?);
        let touched = git.touched()?;
        git.expect(&touched)?;
        if selected.gaps.is_empty() {
            selected.previous = previous::read(&git, &touched, &mut selected.gaps)?;
        }
        for changed in &touched {
            selected.files.extend(
                changed
                    .before
                    .iter()
                    .chain(&changed.after)
                    .map(|side| side.file.clone()),
            );
            let before = read_blob(&git, changed.before.as_ref(), &mut selected.gaps)?;
            let after = read_blob(&git, changed.after.as_ref(), &mut selected.gaps)?;
            let before = before.as_ref().map(Blob::written);
            let after = after.as_ref().map(Blob::written);
            selected.include(declarations::between(before.as_ref(), after.as_ref()));
        }
        if git.touched()? != touched {
            return Err(code_contract::Refusal::WorkspaceNotRead {
                reason: "the selected Git change changed while Code Belt was reading it".to_owned(),
            }
            .into());
        }
        Ok(selected)
    }

    fn include(&mut self, facts: Result<Vec<ChangedDeclaration>, Gap>) {
        match facts {
            Ok(declarations) => self.declarations.extend(declarations),
            Err(gap) => self.gaps.push(gap),
        }
    }
}

/// The text of one side of a change, as Git holds it.
struct Blob<'a> {
    file: &'a WorkspacePath,
    language: Language,
    text: String,
}

impl Blob<'_> {
    fn written(&self) -> Written<'_> {
        Written { file: self.file, text: &self.text, language: self.language }
    }
}

fn read_blob<'a>(git: &git::Git<'_>, side: Option<&'a git::Side>, gaps: &mut Vec<Gap>) -> Result<Option<Blob<'a>>, Ending> {
    let Some(side) = side else { return Ok(None) };
    let file = &side.file;
    let Some(language) = Language::of(Path::new(file.as_str())).filter(|_| side.regular) else {
        gaps.push(no_syntax(file));
        return Ok(None);
    };
    let text = git.text(side)?;
    Ok(Some(Blob { file, language, text }))
}

fn no_syntax(file: &WorkspacePath) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        Vec::new(),
        "no declaration and module graph analysis is available for the file type".to_owned(),
    )
}
