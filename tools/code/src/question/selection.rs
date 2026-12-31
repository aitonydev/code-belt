//! The target of a question, selected: the declarations of the symbol that the name selects in
//! its file, the candidate files that spell its last part, and what the syntax of each one says.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use code_contract::{ChangeRefusal, Gap, Refusal, Selector, ShownDeclaration, Span, SymbolName, WorkspacePath};

use crate::change;
use crate::conventions::Frameworks;
use crate::conventions::decorators::{self, Accounting, Purpose};
use crate::provider::Language;
use crate::syntax::Symbol;
use crate::workspace::{self, Occurrence, Scan};
use crate::{Phases, shown, syntax};

use super::ending::Ending;
use crate::workspace::View;

#[derive(Clone, Copy)]
pub(super) enum ReferenceScope {
    Target,
    /// The target of a rename: only what depends on its name matters.
    Rename,
    // Symbol reach needs the whole affected set, including consuming routes.
    Reach(code_contract::ReachDepth),
}

struct Population {
    scan: Scan,
    importers: BTreeMap<WorkspacePath, workspace::Candidate>,
    pub(super) view: View,
}

impl ReferenceScope {
    fn scan(self, root: &Path, name: &str, module: Option<&str>, language: Language) -> Result<Population, Ending> {
        let view = View::new(root.to_path_buf());
        let inventory = view.files(None, &|| false)?;
        let corpus = workspace::Corpus::from_entries(&view, language, &inventory.entries)?;
        // Reach and references need consumers of aliases. Renaming the
        // original declaration leaves the local spelling unchanged.
        let (scan, importers) = match (language, self) {
            (Language::Rust, Self::Target | Self::Reach(_)) => (Scan::rust_references(&corpus, name)?, BTreeMap::new()),
            _ => corpus.scan_names(name, module, language)?,
        };
        if matches!(self, Self::Target) {
            view.searched(language, scan.names.clone(), corpus.source_digests()?);
        } else {
            view.searched(language, scan.names.clone(), workspace::Digests::new());
        }
        Ok(Population { scan, importers, view })
    }
}

pub(crate) struct Selection<'a> {
    pub(super) view: View,
    pub(super) alternate: crate::graph::AlternateImports,
    pub(crate) spelled: &'a str,
    pub(crate) language: Language,
    pub(crate) candidates: BTreeMap<WorkspacePath, workspace::Candidate>,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) frameworks: Frameworks,
    pub(crate) declarations: Vec<Occurrence>,
    pub(crate) shown: Vec<ShownDeclaration>,
}

impl View {
    /// The target itself is examined even when Git ignores it.
    fn ignored_target(&self, file: &WorkspacePath, name: &str) -> Result<workspace::Candidate, Ending> {
        let target = self.source(file, &|| false)?;
        workspace::examine(target.text.to_string(), file, name).ok_or_else(|| {
            Refusal::TargetFileNotRead {
                file: file.clone(),
                reason: "the file could not be parsed, so its occurrences have no syntax".to_owned(),
            }
            .into()
        })
    }
}

impl<'a> Selection<'a> {
    pub(super) fn read(
        workspace: &Path,
        (file, name, line): (&'a WorkspacePath, &'a SymbolName, Option<NonZeroU32>),
        stop: &dyn Fn() -> bool,
        phases: &mut Phases,
        scope: ReferenceScope,
    ) -> Result<Self, Ending> {
        let language = workspace::source_language(file)?;
        let spelled = name.parts().last().ok_or_else(|| not_found(file, name))?;
        Ending::check_stop(stop)?;
        let module = (language == Language::Python)
            .then(|| module_name(file))
            .flatten();
        let Population { scan, importers, view } = scope.scan(workspace, spelled, module, language)?;
        let Scan { mut candidates, mut gaps, .. } = scan;
        phases.mark("walk and read the source files");
        let target = match candidates.entry(file.clone()) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(place) => place.insert(view.ignored_target(file, spelled)?),
        };
        let declarations = declared_or_unseen((file, name, line), language, &target.text, scope)?;
        let (shown, frameworks) = if language == Language::TypeScript {
            let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
            let outline = syntax::outline::outline(&target.text, file)
                .ok_or_else(|| not_read("the file could not be parsed".to_owned()))?;
            let source = shown::Text::new(file, &target.text);
            gaps.extend(
                source
                    .decorator_gaps(
                        &outline,
                        declarations.iter().map(|at| at.start_byte),
                        accounting(workspace, language, scope),
                    )
                    .map_err(not_read)?,
            );
            let shown = source.shown(&outline, &declarations).map_err(not_read)?;
            (shown, read_frameworks(workspace, stop, &mut gaps, scope))
        } else {
            gaps.extend(tree_gaps(
                file,
                language,
                &target.text,
                &declarations,
                (module, accounting(workspace, language, scope)),
                &importers,
            )?);
            gaps.extend(super::can_delete::built_beside(file, &target.text, spelled));
            (Vec::new(), Frameworks::default())
        };
        super::package_names::leave_out((language, file), &declarations, &mut candidates);
        phases.mark("declarations of the target");
        Ending::check_stop(stop)?;

        let files = candidates
            .iter()
            .map(|(file, candidate)| (file, candidate.text.as_ref()));
        let mut alternate = crate::graph::AlternateImports::read(&view, language, files, stop)?;
        view.observe(std::mem::take(&mut alternate.read).into())?;
        Ok(Self { view, alternate, spelled, language, candidates, gaps, frameworks, declarations, shown })
    }

    /// What the syntax of each examined file says about its places. The text of a candidate is
    /// the one that was read first; a file that the provider named is read now, and the second
    /// snapshot that follows sees a change of it. A file that cannot be read or parsed has no
    /// facts, so its references have the usage `other` and no holder.
    pub(crate) fn facts<'f>(
        &self,
        workspace: &Path,
        files: impl Iterator<Item = &'f WorkspacePath>,
    ) -> BTreeMap<WorkspacePath, Arc<shown::PlaceFacts>> {
        let files: Vec<_> = files.collect();
        files
            .into_par_iter()
            .filter_map(|file| {
                let facts = if let Some(candidate) = self.candidates.get(file) {
                    shown::PlaceFacts::of(file, &candidate.text)
                } else {
                    shown::PlaceFacts::of(file, &workspace::text(workspace, file).ok()?)
                };
                Some((file.clone(), facts?))
            })
            .collect()
    }
}

/// The name by which Python imports the module of a Python file: its stem, or its folder for a
/// package.
pub(super) fn module_name(file: &WorkspacePath) -> Option<&str> {
    let path = Path::new(file.as_str());
    match path.file_stem()?.to_str()? {
        "__init__" => path.parent()?.file_name()?.to_str(),
        stem => Some(stem),
    }
}

/// The gap of a Python module that no import statement of another file names. A framework or a
/// tool loads such a module by its name, as Django loads a management command and a migration,
/// so no reference shows that its declarations are used.
fn unimported_module_gap(
    file: &WorkspacePath,
    module: &str,
    importers: &BTreeMap<WorkspacePath, workspace::Candidate>,
    declarations: &[Occurrence],
) -> Option<Gap> {
    let imported = importers
        .iter()
        .any(|(importer, candidate)| importer != file && syntax::python::imports_module(&candidate.text, module));
    let at = declarations
        .iter()
        .map(|declaration| declaration.position)
        .collect();
    (!imported).then(|| {
        crate::answer::no_verdict(
            file.clone(),
            at,
            format!(
                "no import statement of the workspace names the module {module}; a framework or tool may load it by its name"
            ),
        )
    })
}

/// The gaps of a Python or Java declaration that its syntax shows a framework may reach: its
/// decorators or annotations, and a Python module that no import names.
fn tree_gaps(
    file: &WorkspacePath,
    language: Language,
    text: &str,
    declarations: &[Occurrence],
    (module, accounting): (Option<&str>, Accounting),
    importers: &BTreeMap<WorkspacePath, workspace::Candidate>,
) -> Result<Vec<Gap>, Refusal> {
    if !matches!(language, Language::Python | Language::Java) {
        return Ok(Vec::new());
    }
    let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
    let outline = syntax::outline::outline(text, file).ok_or_else(|| not_read("the file could not be parsed".to_owned()))?;
    let mut gaps = shown::Text::new(file, text)
        .decorator_gaps(
            &outline,
            declarations.iter().map(|at| at.start_byte),
            accounting,
        )
        .map_err(not_read)?;
    // What loads a module by its name may look up what the module declares, and no member of it.
    let is_looked_up = accounting.purpose == Purpose::Existence
        || outline
            .items
            .iter()
            .any(|item| declarations.iter().any(|at| at.start_byte == item.start));
    if let Some(module) = module.filter(|_| is_looked_up) {
        gaps.extend(unimported_module_gap(file, module, importers, declarations));
    }
    Ok(gaps)
}

/// The declarations of the target in its file, or none for a Rust name that the syntax does not
/// show and a macro call may declare: the question then asks the provider where it is declared.
fn declared_or_unseen(
    (file, name, line): (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
    language: Language,
    text: &str,
    scope: ReferenceScope,
) -> Result<Vec<Occurrence>, Refusal> {
    // A name that the file does not spell is not found at once: no server has to load for it.
    let spelled = matches!(name.parts(), [only] if text.contains(only.as_str()));
    let may_be_unseen = language == Language::Rust && spelled && matches!(scope, ReferenceScope::Target);
    match declarations(file, language, text, name, line) {
        Err(Refusal::SymbolNotFound { .. }) if may_be_unseen => Ok(Vec::new()),
        found => found,
    }
}

/// The declarations of the target in its file: every declaration of one symbol, or the
/// refusal that says why the name does not select one symbol.
///
/// With a line, the target is the symbol that has a declaration on that line; its other
/// declarations come with it, so an overload on another line is not taken for a reference.
pub(crate) fn declarations(
    file: &WorkspacePath,
    language: Language,
    text: &str,
    name: &SymbolName,
    line: Option<NonZeroU32>,
) -> Result<Vec<Occurrence>, Refusal> {
    let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
    let declared = syntax::declarations_in(language, text, file, name.parts())
        .ok_or_else(|| not_read("the file could not be parsed".to_owned()))?;
    let places: Vec<(Symbol, Occurrence)> = declared
        .into_iter()
        .map(|declared| {
            workspace::occurrence_at(text, declared.start, declared.end).map(|occurrence| (declared.symbol, occurrence))
        })
        .collect::<Result<_, _>>()
        .map_err(not_read)?;
    let mut meant: Vec<&(Symbol, Occurrence)> = places
        .iter()
        .filter(|(_, occurrence)| line.is_none_or(|line| occurrence.position.line == line))
        .collect();
    if name.parts().len() == 1 {
        prefer_top_level(language, &mut meant);
    }
    let symbols: BTreeSet<Symbol> = meant.iter().map(|(symbol, _)| *symbol).collect();
    let mut symbols = symbols.into_iter();
    let (Some(symbol), None) = (symbols.next(), symbols.next()) else {
        if meant.is_empty() {
            return Err(not_found(file, name));
        }
        let spans: Result<Vec<_>, String> = meant
            .iter()
            .map(|(_, occurrence)| occurrence.span(file))
            .collect();
        return Err(Refusal::TargetAmbiguous { declarations: spans.map_err(not_read)? });
    };
    Ok(places
        .into_iter()
        .filter(|(declares, _)| *declares == symbol)
        .map(|(_, occurrence)| occurrence)
        .collect())
}

/// A bare name is the declaration at the top of the file where the file has one. In Go a field and a
/// method are named through their type, in Python a method through its class, and in TypeScript a
/// parameter or a local that has the same name hides it only inside its own function.
fn prefer_top_level(language: Language, meant: &mut Vec<&(Symbol, Occurrence)>) {
    let top_level = |declared: &&(Symbol, Occurrence)| match language {
        Language::Go => matches!(declared.0, Symbol::Bound { .. }),
        Language::Python | Language::TypeScript => declared.0 == syntax::MODULE_LEVEL,
        _ => false,
    };
    if meant.iter().any(top_level) {
        meant.retain(top_level);
    }
}

/// Reads the one declaration selected by a change request from its live source file.
pub(crate) fn declaration_for_change(
    workspace_root: &Path,
    target: &Selector,
) -> Result<(WorkspacePath, SymbolName, String, Occurrence), Ending> {
    let (file, ..) = target.symbol()?;
    workspace::source_language(file)?;
    let text = workspace::target_text(workspace_root, file)?;
    let (name, declaration) = declaration_in(&text, target)?;
    Ok((file.clone(), name, text, declaration))
}

/// The one declaration that a symbol target names in `text`, the text of its file.
pub(super) fn declaration_in(text: &str, target: &Selector) -> Result<(SymbolName, Occurrence), Ending> {
    let (file, name, line) = target.symbol()?;
    let language = workspace::source_language(file)?;
    let found = declarations(file, language, text, name, line)?;
    let declaration = one_declaration(file, &found)?;
    Ok((name.clone(), declaration.clone()))
}

fn one_declaration<'a>(file: &WorkspacePath, found: &'a [Occurrence]) -> Result<&'a Occurrence, Ending> {
    let [declaration] = found else {
        return Err(change::refused(ChangeRefusal::TargetSpansSeveral { declarations: spans(file, found)? }).into());
    };
    Ok(declaration)
}

pub(super) fn spans(file: &WorkspacePath, found: &[Occurrence]) -> Result<Vec<Span>, Refusal> {
    found
        .iter()
        .map(|occurrence| occurrence.span(file))
        .collect::<Result<_, String>>()
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })
}

/// What the decorators of the target must account for: a rename needs the name to be free, and
/// every other question needs the declaration to be unreached once nothing refers to it.
fn accounting(workspace: &Path, language: Language, scope: ReferenceScope) -> Accounting {
    let purpose = match scope {
        ReferenceScope::Rename => Purpose::Name,
        ReferenceScope::Target | ReferenceScope::Reach(_) => Purpose::Existence,
    };
    // Only a Java repository is published by Spring Data REST.
    let data_rest = language == Language::Java && decorators::data_rest(workspace);
    Accounting { purpose, data_rest }
}

/// The frameworks of the workspace, as the convention sources read them. Their gaps join the gaps
/// of the answer, so no framework file is judged unused or deletable while a gap stands.
fn read_frameworks(workspace: &Path, stop: &dyn Fn() -> bool, gaps: &mut Vec<Gap>, scope: ReferenceScope) -> Frameworks {
    if matches!(scope, ReferenceScope::Reach(_)) {
        return Frameworks::default();
    }
    let (frameworks, convention_gaps) = crate::conventions::read(workspace, stop);
    gaps.extend(convention_gaps);
    frameworks
}

pub(crate) fn not_found(file: &WorkspacePath, name: &SymbolName) -> Refusal {
    Refusal::SymbolNotFound { file: file.clone(), name: name.clone() }
}
