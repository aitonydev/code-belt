//! Read-once declaration enrichment, admitted and checked against the question's initial inputs.
use super::Language;
use super::place::target_occurrence;
use super::text::{Lines, edit_range_of};
use crate::syntax::outline::Outline;
use crate::{syntax, workspace};
use code_contract::{CodeSymbol, Declaration, UsedSymbol, WorkspacePath};
use lsp_types::Range;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) struct Sources<'a> {
    root: PathBuf,
    initial: &'a BTreeMap<WorkspacePath, blake3::Hash>,
    texts: BTreeMap<WorkspacePath, String>,
    outlines: BTreeMap<WorkspacePath, Outline>,
    symbols: BTreeMap<(WorkspacePath, u32, u32, u32, u32), UsedSymbol>,
}

impl<'a> Sources<'a> {
    pub(super) fn new(root: &Path, initial: &'a BTreeMap<WorkspacePath, blake3::Hash>) -> Self {
        Self { root: root.to_path_buf(), initial, texts: BTreeMap::new(), outlines: BTreeMap::new(), symbols: BTreeMap::new() }
    }

    /// The workspace symbol that a definition names, read from the syntax of its file.
    pub(super) fn symbol(&mut self, file: &WorkspacePath, range: Range) -> Result<UsedSymbol, String> {
        let Some(file) = self.admitted(file) else {
            return if workspace::is_in_package(file) {
                Ok(UsedSymbol::External {})
            } else {
                Err("the definition is outside the initial source snapshot".to_owned())
            };
        };
        let key = (
            file.clone(),
            range.start.line,
            range.start.character,
            range.end.line,
            range.end.character,
        );
        if let Some(symbol) = self.symbols.get(&key) {
            return Ok(symbol.clone());
        }
        self.load(&file)?;
        let text = self
            .texts
            .get(&file)
            .ok_or("the definition source was not retained")?;
        if !self.outlines.contains_key(&file) {
            let outline = syntax::outline::outline(text, &file).ok_or("the definition file could not be parsed")?;
            self.outlines.insert(file.clone(), outline);
        }
        let outline = self
            .outlines
            .get(&file)
            .ok_or("the definition outline was not retained")?;
        let symbol = symbol_at(&file, text, range, outline)?;
        self.symbols.insert(key, symbol.clone());
        Ok(symbol)
    }

    /// The file of the initial snapshot that `file` names: itself, or the file that its
    /// canonical path names.
    fn admitted(&self, file: &WorkspacePath) -> Option<WorkspacePath> {
        if self.initial.contains_key(file) {
            return Some(file.clone());
        }
        std::fs::canonicalize(self.root.join(file.as_str()))
            .ok()
            .and_then(|path| {
                path.strip_prefix(&self.root)
                    .ok()
                    .and_then(Path::to_str)
                    .and_then(|path| WorkspacePath::parse(path).ok())
            })
            .filter(|file| self.initial.contains_key(file))
    }

    /// Reads the text of a file of the initial snapshot once, and checks it against its digest.
    fn load(&mut self, file: &WorkspacePath) -> Result<(), String> {
        if self.texts.contains_key(file) {
            return Ok(());
        }
        let expected = self
            .initial
            .get(file)
            .ok_or("the definition is outside the initial source snapshot")?;
        let text = workspace::text(&self.root, file)?;
        if &blake3::hash(text.as_bytes()) != expected {
            return Err("the definition changed while the question was being answered".to_owned());
        }
        self.texts.insert(file.clone(), text);
        Ok(())
    }
}

/// An admitted native location, enriched with all named declarations only when its start names one.
fn symbol_at(file: &WorkspacePath, text: &str, range: Range, outline: &Outline) -> Result<UsedSymbol, String> {
    let target = edit_range_of(file, &Lines::of(text), range).ok_or("the native target has invalid source coordinates")?;
    let Some(occurrence) = target_occurrence(text, file, &target).map_err(|gap| gap.to_string())? else {
        return Ok(UsedSymbol::WorkspaceTarget { range: target });
    };
    let found = super::place::declared_in_outline(file, text, outline, &occurrence).map_err(|gap| gap.to_string())?;
    let name = found.name.parts();
    let language = Language::of(Path::new(file.as_str())).unwrap_or(Language::TypeScript);
    let candidates = syntax::declarations_in(language, text, file, name).ok_or("the definition file could not be parsed")?;
    let selected = candidates
        .iter()
        .find(|candidate| candidate.start == occurrence.start_byte)
        .map(|candidate| candidate.symbol);
    let declared = match selected {
        Some(symbol) => candidates
            .into_iter()
            .filter(|candidate| candidate.symbol == symbol)
            .map(|candidate| workspace::occurrence_at(text, candidate.start, candidate.end))
            .collect::<Result<Vec<_>, _>>()?,
        None => vec![occurrence],
    };
    let declarations = declared
        .into_iter()
        .map(|occurrence| Ok(Declaration { span: occurrence.span(file)?, line_text: occurrence.line_text }))
        .collect::<Result<_, String>>()?;
    CodeSymbol::new(found.name, declarations).map(|symbol| UsedSymbol::Workspace { symbol })
}
