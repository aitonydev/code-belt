//! The classes and interfaces of TypeScript that extend or implement a type, at any distance. tsrs
//! names them in one request, which it did not answer in 100 s for `IDisposable` of VS Code. It names
//! each of them because the name after `extends` or `implements` resolves to the type or to another
//! heir, so Code Belt reads those names from the syntax and asks for the definition of each that is
//! spelled as an heir is.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use code_contract::{Declaration, Gap, SymbolKind, WorkspacePath};
use lsp_types::request::GotoDefinition;
use rayon::prelude::*;

use super::failure::{Failure, failed};
use super::listing::Listed;
use super::{Provider, Question};
use crate::session::NoAnswer;
use crate::syntax::{
    self,
    outline::{self, Outline},
};
use crate::workspace::{Occurrence, Source, View, occurrence_at};

/// Where a declaration stands: its file, and the line and UTF-16 unit of its name.
type Place = (WorkspacePath, (u32, u32));

/// The heirs of a type, and what stopped Code Belt from naming more.
type Heirs = (Vec<Declaration>, Vec<Gap>);

/// The bases that a file writes, and the names that it exports under another one.
type Named = (Vec<Base>, Vec<(String, String)>);

/// A name after `extends` or `implements`, with the class or interface that writes it.
struct Base {
    file: WorkspacePath,
    at: Occurrence,
    /// The name that the module it comes from gives it, or the one written here.
    exported: String,
    heir: Occurrence,
    name: String,
    /// What it is defined as, once that was asked.
    defined: Option<Vec<Place>>,
}

impl Base {
    /// Whether it could name an heir that is exported as one of `names`. What follows
    /// `import name =` is either a module or a name that this one stands for.
    fn must_be_asked(&self, names: &HashSet<String>) -> bool {
        self.defined.is_none() && (self.exported == "=" || names.contains(&self.exported))
    }
}

struct SourceFile {
    path: WorkspacePath,
    source: Arc<Source>,
    is_read: bool,
}

/// The bases that the files of a workspace write, read only from files that spell a name asked for.
struct Bases {
    files: Vec<SourceFile>,
    found: Vec<Base>,
    /// The names that the files read export under another one, with that one.
    renamed: Vec<(String, String)>,
    /// The files that do not parse and may extend a type that was asked for, and the bases that
    /// tsrs did not define.
    gaps: Vec<Gap>,
}

impl Bases {
    fn of(view: &View, stop: &dyn Fn() -> bool) -> Result<Self, Failure> {
        let files = view
            .typescript(stop)
            .map_err(|_| Failure::Cancelled)?
            .into_iter()
            .filter(|(_, source)| writes_a_base(&source.text) || exports_a_list(&source.text))
            .map(|(path, source)| SourceFile { path, source, is_read: false })
            .collect();
        Ok(Self { files, found: Vec::new(), renamed: Vec::new(), gaps: Vec::new() })
    }

    /// Reads the files that can name one of `names`, and adds to them the names that those files
    /// export them under.
    fn read(&mut self, names: &mut HashSet<String>) -> Result<(), Failure> {
        let mut known = 0;
        while known < names.len() {
            known = names.len();
            self.read_once(names)?;
            let also = self.renamed.iter().filter(|(name, _)| names.contains(name));
            let also: Vec<_> = also.map(|(_, exported)| exported.clone()).collect();
            names.extend(also);
        }
        Ok(())
    }

    fn read_once(&mut self, names: &HashSet<String>) -> Result<(), Failure> {
        let under_any = names.contains("default") || names.contains("=");
        let read: Vec<_> = self
            .files
            .par_iter_mut()
            .filter(|file| !file.is_read && file.can_name(names, under_any))
            .map(|file| {
                file.is_read = true;
                let bases = bases_in(&file.path, &file.source.text);
                (&*file, bases)
            })
            .collect();
        for (file, bases) in read {
            if let Some((bases, renamed)) = bases.map_err(failed)? {
                self.found.extend(bases);
                self.renamed.extend(renamed);
            } else {
                self.gaps.extend(file.unparsed(names));
            }
        }
        Ok(())
    }
}

impl SourceFile {
    /// Whether it can write one of `names`, or, with `under_any`, import one under any name.
    fn can_name(&self, names: &HashSet<String>, under_any: bool) -> bool {
        let text = &self.source.text;
        spells_one(text, names) || (under_any && imports_under_any_name(text))
    }

    /// The gap of a file that does not parse and may extend one of `names`.
    fn unparsed(&self, names: &HashSet<String>) -> Option<Gap> {
        may_extend(&self.source.text, names).then(|| Gap::UnparsedFile { file: self.path.clone(), origin: syntax::origin() })
    }
}

fn source_of<'f>(files: &'f [SourceFile], path: &WorkspacePath) -> Option<&'f Source> {
    let at = files.binary_search_by(|file| file.path.cmp(path)).ok()?;
    files.get(at).map(|file| &*file.source)
}

fn writes_a_base(text: &str) -> bool {
    text.contains("extends ") || text.contains("implements ")
}

/// Whether a text has `export {`, which can give a name another one.
fn exports_a_list(text: &str) -> bool {
    text.split("export").skip(1).any(|rest| {
        let rest = rest.trim_start();
        rest.strip_prefix("type")
            .unwrap_or(rest)
            .trim_start()
            .starts_with('{')
    })
}

/// Whether a text has `import name from` or `import name =`, whose name is the importer's own.
fn imports_under_any_name(text: &str) -> bool {
    text.split("import").skip(1).any(|rest| {
        rest.starts_with(char::is_whitespace)
            && rest
                .trim_start()
                .starts_with(|first: char| first.is_alphabetic() || matches!(first, '_' | '$'))
    })
}

fn spells_one(text: &str, names: &HashSet<String>) -> bool {
    text.split(|part: char| !(part.is_alphanumeric() || part == '_' || part == '$'))
        .any(|word| names.contains(word))
}

/// Whether a text that does not parse writes one of `names` between `extends` or `implements` and
/// the body that follows.
fn may_extend(text: &str, names: &HashSet<String>) -> bool {
    let after = |word: &str| {
        text.split(word)
            .skip(1)
            .any(|rest| spells_one(rest.split('{').next().unwrap_or(rest), names))
    };
    after("extends ") || after("implements ")
}

/// The bases that a file writes, and the names that it exports under another one. `None`: it does not parse.
fn bases_in(file: &WorkspacePath, text: &str) -> Result<Option<Named>, String> {
    let Some(outline) = outline::outline(text, file) else {
        return Ok(None);
    };
    let mut found = Vec::new();
    for (_, item) in outline.walk() {
        for base in outline.bases.get(&item.start).into_iter().flatten() {
            found.push(Base {
                file: file.clone(),
                at: occurrence_at(text, base.start, base.end)?,
                exported: exported_name(&outline, text.get(base.clone()).unwrap_or_default()),
                heir: occurrence_at(text, item.start, item.end)?,
                name: item.name.clone(),
                defined: None,
            });
        }
    }
    let again = outline.re_exports.into_iter();
    let renamed = again
        .map(|export| (export.original, export.name))
        .chain(outline.renamed);
    Ok(Some((found, renamed.collect())))
}

fn exported_name(outline: &Outline, local: &str) -> String {
    let import = outline.imports.iter().find(|import| import.local == local);
    import
        .and_then(|import| import.imported.as_deref())
        .unwrap_or(local)
        .to_owned()
}

impl Provider {
    /// The heirs of a class or an interface, or `None` for a target of another kind.
    pub(super) fn heirs_of(
        &mut self,
        question: &Question<'_>,
        listed: &Listed,
        named: &mut BTreeMap<WorkspacePath, blake3::Hash>,
    ) -> Result<Option<Heirs>, Failure> {
        let Some(view) = question.view.filter(|_| declares_a_type(question)) else {
            return Ok(None);
        };
        let mut bases = Bases::of(view, question.stop)?;
        let mut reached = Search::from(question);
        // The references say which bases name the target itself, also under another name.
        bases.read(&mut HashSet::from([question.name.to_owned()]))?;
        let direct = bases
            .found
            .iter()
            .filter(|base| listed.holds(&base.file, &base.at));
        direct.for_each(|base| reached.reach(base));
        while !reached.new.is_empty() {
            let mut new = std::mem::take(&mut reached.new);
            bases.read(&mut new)?;
            self.define_bases(&mut bases, &new, question.stop)?;
            reached.follow(&bases.found);
        }
        for (file, _) in reached.heirs.keys() {
            if !question.candidates.contains_key(file)
                && let Some(source) = source_of(&bases.files, file)
            {
                named.entry(file.clone()).or_insert(source.digest);
            }
        }
        Ok(Some((reached.heirs.into_values().collect(), bases.gaps)))
    }

    /// Asks what each base that could name one of `names` is.
    fn define_bases(&mut self, bases: &mut Bases, names: &HashSet<String>, stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        let mut asked: Vec<_> = bases
            .found
            .iter_mut()
            .filter(|base| base.must_be_asked(names))
            .collect();
        self.open_one_of_each_project(&bases.files, &asked, stop)?;
        for window in asked.chunks_mut(super::prefetch::REUSE_PLACES / 2) {
            let places: Vec<_> = window.iter().map(|base| (&base.file, &base.at)).collect();
            self.definitions_ahead(&places, stop)?;
            for base in window {
                base.defined = Some(self.places_of(base, &mut bases.gaps, stop)?);
            }
        }
        Ok(())
    }

    fn places_of(&mut self, base: &Base, gaps: &mut Vec<Gap>, stop: &dyn Fn() -> bool) -> Result<Vec<Place>, Failure> {
        match self.navigate_named::<GotoDefinition>(&base.file, &base.at, stop) {
            Ok(places) => Ok(places
                .into_iter()
                .filter_map(|(file, range)| Some((file.ok()?, (range.start.line, range.start.character))))
                .collect()),
            Err(NoAnswer::Stopped) => Err(Failure::Cancelled),
            Err(NoAnswer::Failed(_, reason)) => {
                gaps.push(crate::answer::no_verdict(
                    base.file.clone(),
                    vec![base.at.position],
                    reason,
                ));
                Ok(Vec::new())
            }
        }
    }

    /// tsrs answers for a file that is not open once it has loaded the project of the file.
    fn open_one_of_each_project(
        &mut self,
        files: &[SourceFile],
        asked: &[&mut Base],
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        let mut folders = super::governed::Folders::default();
        let mut loaded: HashSet<_> = self
            .opened
            .keys()
            .map(|file| folders.project(&self.root, file))
            .collect();
        for Base { file, .. } in asked.iter().map(|base| &**base) {
            let project = folders.project(&self.root, file);
            if (project.is_none() || loaded.insert(project))
                && let Some(source) = source_of(files, file)
            {
                self.open(file, &source.text, stop)?;
            }
        }
        Ok(())
    }
}

/// How far the heirs have been followed.
struct Search {
    reached: HashSet<Place>,
    /// The names of the heirs whose own heirs were not looked for yet.
    new: HashSet<String>,
    heirs: BTreeMap<Place, Declaration>,
}

impl Search {
    fn from(question: &Question<'_>) -> Self {
        let own = question
            .declarations
            .iter()
            .map(|at| (question.target_file.clone(), at.place()));
        Self { reached: own.collect(), new: HashSet::new(), heirs: BTreeMap::new() }
    }

    fn reach(&mut self, base: &Base) {
        let place = (base.file.clone(), base.heir.place());
        if !self.reached.insert(place.clone()) {
            return;
        }
        if let Ok(span) = base.heir.span(&base.file) {
            self.new.insert(base.name.clone());
            self.heirs.insert(
                place,
                Declaration { span, line_text: base.heir.line_text.clone() },
            );
        }
    }

    /// Reaches the heirs of what is reached, among the bases whose definition is known.
    fn follow(&mut self, bases: &[Base]) {
        for base in bases {
            let mut defined = base.defined.iter().flatten();
            if defined.any(|place| self.reached.contains(place)) {
                self.reach(base);
            }
        }
    }
}

/// Whether the target is a class or an interface, which others extend by its name.
fn declares_a_type(question: &Question<'_>) -> bool {
    let Some(target) = question.candidates.get(question.target_file) else {
        return false;
    };
    outline::kept(&target.text, question.target_file).is_some_and(|outline| {
        question.declarations.iter().all(|at| {
            outline
                .walk()
                .iter()
                .any(|(_, item)| item.start == at.start_byte && matches!(item.kind, SymbolKind::Class | SymbolKind::Interface))
        })
    })
}
