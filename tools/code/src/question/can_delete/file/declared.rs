//! A Go or Java file is judged by what it declares: no import names the file, so the file is
//! unused when no other file uses a declaration it holds and the runtime calls none of them.

use std::collections::BTreeSet;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    DeclarationUse, FileAnswer, FileOutcome, FrameworkUse, Gap, Position, Refs, RefsAnswer, Refusal, Runnable, Selector,
    SymbolKind, SymbolName, WorkspacePath,
};

use super::super::by_name;
use super::{admitted_file, limits};
use crate::provider::Language;
use crate::question::snapshot::{combine, verify_inputs};
use crate::question::{Ending, unchanged};
use crate::syntax::outline::Item;
use crate::{Code, format_edges, syntax, workspace};

/// Whether a file of this language is reached through its declarations, never by its path.
pub(super) fn judged_by_declarations(file: &WorkspacePath) -> bool {
    matches!(
        Language::of(Path::new(file.as_str())),
        Some(Language::Go | Language::Java)
    )
}

/// The uses of one file's declarations, as each declaration's `refs` answers them.
struct Judged<'a> {
    file: &'a WorkspacePath,
    text: &'a str,
    uses: Vec<DeclarationUse>,
    runtime: Vec<FrameworkUse>,
    gaps: Vec<Gap>,
}

impl Code {
    pub(super) fn declarations_judgment(
        &self,
        requested: &WorkspacePath,
        selector: &Selector,
        stop: &dyn Fn() -> bool,
    ) -> Result<FileOutcome, Ending> {
        let root = self.workspace();
        let file = admitted_file(root, requested)?;
        let text = workspace::target_text(root, &file)?;
        let outline = syntax::outline::outline(&text, &file).ok_or_else(|| Refusal::TargetFileNotRead {
            file: file.clone(),
            reason: "the file could not be parsed".to_owned(),
        })?;
        let before = workspace::capture(root, stop);
        let documents = format_edges::document_links(root, &file, selector, stop)?;
        let mut read = workspace::Digests::from([(file.clone(), blake3::hash(text.as_bytes()))]);
        combine(&mut read, documents.read)?;
        let mut judged = Judged { file: &file, text: &text, uses: Vec::new(), runtime: Vec::new(), gaps: documents.gaps };
        for item in &outline.items {
            Ending::check_stop(stop)?;
            judged.item(self, item, stop);
        }
        judged.gaps.extend(last_file_of_package(root, &file));
        judged.gaps.extend(effects_no_name_shows(&file, &text));
        if Language::of(Path::new(file.as_str())) == Some(Language::Java) {
            let used: BTreeSet<&WorkspacePath> = judged.uses.iter().map(|used| used.from.file()).collect();
            let names: Vec<String> = outline
                .items
                .iter()
                .map(|item| by_name::qualified_name(&text, &item.name))
                .collect();
            let spelled = by_name::spelled_elsewhere(
                root,
                &file,
                &names,
                |file| used.contains(file),
                by_name::JAVA_LOADS,
            );
            judged.gaps.extend(spelled);
        }
        judged
            .gaps
            .extend(verify_inputs(root, &file, before, stop)?);
        judged.runtime.dedup();
        let value = FileAnswer {
            target: documents.target,
            module_edges: Vec::new(),
            format_references: documents.references,
            framework_uses: judged.runtime,
            declaration_uses: judged.uses,
            snapshot: unchanged(root, &read)?,
            limits: limits(),
        };
        let population = u32::try_from(read.len()).unwrap_or(u32::MAX);
        Ok(Outcome::settle(value, population, judged.gaps))
    }
}

impl Judged<'_> {
    /// Judges one top-level declaration. A Go method whose receiver type another file declares
    /// may satisfy an interface that the compiler checks elsewhere, which no reference shows.
    fn item(&mut self, code: &Code, item: &Item, stop: &dyn Fn() -> bool) {
        if item.kind == SymbolKind::Implementation {
            let reason = "a method of a type that another file declares may satisfy an interface that no reference names";
            for method in &item.members {
                self.no_verdict(method, reason.to_owned());
            }
        } else if !self.run_by_toolchain(item) {
            self.refs(code, item, stop);
        }
    }

    fn refs(&mut self, code: &Code, item: &Item, stop: &dyn Fn() -> bool) {
        let named = self
            .position(item)
            .zip(SymbolName::new(vec![item.name.clone()]).ok());
        let Some((position, name)) = named else {
            return self.no_verdict(
                item,
                "its name or its place in the file could not be read".to_owned(),
            );
        };
        let target = Selector::Symbol { file: self.file.clone(), name: name.clone(), line: Some(position.line) };
        match code.refs(
            &Refs { expect: None, target, usage: None, depth: None },
            stop,
        ) {
            Outcome::Answered { value, .. } => self.used(&name, &value, &[]),
            Outcome::Incomplete { value, coverage } => self.used(&name, &value, coverage.gaps()),
            Outcome::Cancelled {} => {}
            unanswered => self.no_verdict(
                item,
                format!("its references were not answered: {unanswered:?}"),
            ),
        }
    }

    /// Keeps each place in another file that depends on the declaration.
    fn used(&mut self, name: &SymbolName, answer: &RefsAnswer, gaps: &[Gap]) {
        let elsewhere = |span: &code_contract::Span| span.file() != self.file;
        let places = answer
            .references
            .iter()
            .map(|reference| &reference.span)
            .chain(
                answer
                    .implementations
                    .iter()
                    .map(|declaration| &declaration.span),
            )
            .chain(answer.related_declarations().map(|other| &other.span))
            .filter(|span| elsewhere(span));
        self.uses
            .extend(places.map(|from| DeclarationUse { declaration: name.clone(), from: from.clone() }));
        self.runtime.extend(answer.framework_uses.iter().cloned());
        self.run(&answer.runnables);
        self.gaps.extend(gaps.iter().cloned());
    }

    /// Whether the language's toolchain runs the declaration, which no reference shows.
    fn run_by_toolchain(&mut self, item: &Item) -> bool {
        let declared = workspace::occurrence_at(self.text, item.start, item.end).ok();
        let runnables = crate::provider::toolchain_runnables(self.file, self.text, declared.as_slice());
        self.run(&runnables);
        !runnables.is_empty()
    }

    fn run(&mut self, runnables: &[Runnable]) {
        let run = runnables.iter().map(|runnable| FrameworkUse {
            framework: runnable.kind.to_string(),
            file: self.file.clone(),
            origin: runnable.origin.clone(),
        });
        self.runtime.extend(run);
    }

    fn no_verdict(&mut self, item: &Item, reason: String) {
        let at = self.position(item).into_iter().collect();
        self.gaps
            .push(crate::answer::no_verdict(self.file.clone(), at, reason));
    }

    fn position(&self, item: &Item) -> Option<Position> {
        workspace::occurrence_at(self.text, item.start, item.end)
            .ok()
            .map(|occurrence| occurrence.position)
    }
}

/// A Go file can matter by what loading it runs, which no reference to a declaration shows.
fn effects_no_name_shows(file: &WorkspacePath, text: &str) -> Option<Gap> {
    if Language::of(Path::new(file.as_str())) != Some(Language::Go) {
        return None;
    }
    let at: Vec<Position> = syntax::go_unnamed_effects(text)?
        .into_iter()
        .filter_map(|at| workspace::occurrence_at(text, at, at).ok())
        .map(|occurrence| occurrence.position)
        .collect();
    let reason = "a blank import, a blank variable's call or a C export takes effect with no reference to this file";
    (!at.is_empty()).then(|| crate::answer::no_verdict(file.clone(), at, reason.to_owned()))
}

/// A package whose last source file goes is gone with it, and an import of it breaks.
fn last_file_of_package(root: &Path, file: &WorkspacePath) -> Option<Gap> {
    let path = Path::new(file.as_str());
    let name = path.file_name()?.to_str()?;
    if Language::of(path) != Some(Language::Go) || name.ends_with("_test.go") {
        return None;
    }
    let gap = |reason: String| crate::answer::no_verdict(file.clone(), Vec::new(), reason);
    let siblings = match std::fs::read_dir(root.join(path.parent()?)) {
        Ok(siblings) => siblings,
        Err(error) => {
            return Some(gap(format!(
                "its folder could not be read for the other files of its package: {error}"
            )));
        }
    };
    let source = |other: &str| {
        other != name
            && Path::new(other)
                .extension()
                .is_some_and(|extension| extension == "go")
            && !other.ends_with("_test.go")
    };
    let shared = siblings
        .flatten()
        .any(|entry| entry.file_name().to_str().is_some_and(source));
    (!shared).then(|| gap("it is the last source file of its Go package, which an import may name".to_owned()))
}
