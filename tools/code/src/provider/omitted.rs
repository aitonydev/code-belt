//! The places that the provider defines as the target and yet leaves out of the list of its
//! references. TypeScript 7 resolves a `CommonJS` consumer to the export that it reads, but
//! lists the references of `exports.name` without it; asked at the consumer, it lists both.

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{Gap, Position, WorkspacePath};

use crate::answer::{Examined, Said};
use crate::session::NoAnswer;
use crate::syntax::forwarding::Destination;
use crate::workspace::{Candidate, Occurrence};

use super::by_scope::ByScope;
use super::failure::Failure;
use super::forwarding::at;
use super::listing::Listed;
use super::open_types::{follows_a_dot, on_an_open_type};
use super::prefetch::AHEAD;
use super::rename::Edits;
use super::{Provider, Question};

/// The target: its file and its declarations there.
pub(super) type Target<'t> = (&'t WorkspacePath, &'t [Occurrence]);

/// What following the omitted places found.
pub(super) struct Followed {
    /// Whether the list holds places that it did not hold before.
    pub(super) grew: bool,
    /// The places that the list leaves out even when it is asked at them.
    omitted_where_asked: Vec<(WorkspacePath, (u32, u32))>,
    /// The places where `module.exports = { name }` exports the target under its own name.
    exported: Vec<Occurrence>,
}

impl Followed {
    /// Takes each place that the list leaves out where it was asked, and that the provider still
    /// defines as the target, as listed.
    pub(super) fn settle(&self, question: &Question<'_>, examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>) {
        for (file, place) in &self.omitted_where_asked {
            let site = examined.get_mut(file).and_then(|sites| {
                sites
                    .iter_mut()
                    .find(|site| site.occurrence.place() == *place)
            });
            if let Some(site) = site.filter(|site| defines_the_target(question, &self.exported, &site.said)) {
                site.said = Said::Listed;
            }
        }
    }
}

/// rust-analyzer may list only the import even when asked at an alias.
/// Require a unique compiler definition for each additional use.
pub(super) fn confirm_rust_aliases(question: &Question<'_>, examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>) {
    for site in examined
        .values_mut()
        .flatten()
        .filter(|site| site.alias.is_some())
    {
        if matches!(&site.said, Said::Defined(defs) if defs.len() == 1) && defines_the_target(question, &[], &site.said) {
            site.said = Said::Listed;
        }
    }
}

impl Provider {
    /// Asks TypeScript or Python for the references at each code place whose definition is the target and
    /// that the list leaves out, until the list holds every such place or was asked at it.
    pub(super) fn follow_omitted(
        &mut self,
        question: &Question<'_>,
        examined: &BTreeMap<WorkspacePath, Vec<Examined>>,
        listed: &mut Listed,
    ) -> Result<Followed, Failure> {
        let before = listed.len();
        let mut omitted_where_asked = Vec::new();
        // Python resolves an import to the stub (`.pyi`) of a module, and lists the references of the
        // stub and of the source apart.
        if ![super::Language::TypeScript, super::Language::Python]
            .iter()
            .any(|language| self.serves(*language))
        {
            return Ok(Followed { grew: false, omitted_where_asked, exported: Vec::new() });
        }
        let exported = exported(question, listed)?;
        for (file, site) in examined
            .iter()
            .flat_map(|(file, sites)| sites.iter().map(move |site| (file, site)))
            .filter(|(_, site)| site.occurrence.is_code && defines_the_target(question, &exported, &site.said))
        {
            if listed.holds(file, &site.occurrence) {
                continue;
            }
            self.list(file, &site.occurrence, listed, question.stop)?;
            if !listed.holds(file, &site.occurrence) {
                omitted_where_asked.push((file.clone(), site.occurrence.place()));
            }
        }
        Ok(Followed { grew: listed.len() > before, omitted_where_asked, exported })
    }
}

/// What a place that a rename leaves with the old name reads, as the provider answers there.
enum Left {
    /// A property of the target's module, `module.name`: the rename gives it the new name.
    Property,
    /// The same name taken out of the module, `const { name } = require("./module")`: it is renamed
    /// with its uses in the file.
    Taken,
    /// A local binding initialised from the target, `var name = module.name`: the binding keeps
    /// its name, and its initialiser is a place of its own.
    Local,
    /// Anything else, or a place where the provider gives no definition.
    Unknown,
}

/// What the provider defines a place as, when it answers.
pub(super) enum Meaning {
    Target,
    Another,
    Undefined,
    Unanswered,
}

impl Meaning {
    /// What the definitions that the provider gave for a place say about it.
    fn of(target: Target<'_>, definitions: &[(Option<WorkspacePath>, lsp_types::Range)]) -> Self {
        let is_target = |(path, range): &(Option<WorkspacePath>, lsp_types::Range)| {
            is_the_target(
                target,
                path.as_ref(),
                (range.start.line, range.start.character),
            )
        };
        match definitions.iter().any(is_target) {
            true => Self::Target,
            false if definitions.is_empty() => Self::Undefined,
            false => Self::Another,
        }
    }
}

/// A rename that the server answered, with what is needed to account for the places that it left.
#[derive(Clone, Copy)]
pub(crate) struct Leaving<'r> {
    pub root: &'r Path,
    pub target: Target<'r>,
    pub new_name: &'r str,
    pub candidates: &'r BTreeMap<WorkspacePath, Candidate>,
    /// The gaps that the rename has: a place that one of them names needs no second.
    pub named: &'r [Gap],
    /// Whether a module that a file names is outside the workspace, so that no declaration of the
    /// workspace names its members.
    pub is_outside: &'r dyn Fn(&WorkspacePath, &str) -> bool,
    pub stop: &'r dyn Fn() -> bool,
}

impl Provider {
    /// Accounts for every code place that spells the old name and that the edits leave: it is another
    /// symbol, by the word of the server or of the text; or it names the target, and gets the new
    /// name; or it is a gap. One rule for every language, so a rename is complete only where `refs`
    /// has a verdict for each place.
    pub(crate) fn left_by_rename(&mut self, leaving: Leaving<'_>, edits: &mut Edits) -> Result<Vec<Gap>, Failure> {
        let Leaving { target, new_name, candidates, .. } = leaving;
        let mut gaps = Vec::new();
        let keeps_its_export = edits
            .get(target.0)
            .is_some_and(|edits| keeps_export_name(edits, new_name));
        let is_javascript = self.serves(super::Language::TypeScript) && crate::syntax::source_type(target.0).is_javascript();
        if is_javascript && !keeps_its_export {
            for (file, candidate) in candidates {
                gaps.extend(self.complete_in((file, candidate), leaving, edits)?);
            }
        }
        gaps.extend(self.settle_left(leaving, is_javascript || keeps_its_export, edits)?);
        Ok(gaps)
    }

    /// Settles the places that keep the old name: code that this build leaves out, the body of a
    /// macro, a branch that no type checker reads, a member of a value of an unknown type, a package
    /// that did not load. Where the server or the text says that a place names the target, it gets the
    /// new name. A check of this build may not reach a place that nothing settles, so each is a gap.
    /// `keeps_targets`: a place that the server defines as the target is right to keep the old name.
    fn settle_left(&mut self, leaving: Leaving<'_>, keeps_targets: bool, edits: &mut Edits) -> Result<Vec<Gap>, Failure> {
        let Leaving { target, new_name, candidates, stop, .. } = leaving;
        let left: Vec<_> = all_left(candidates, edits)
            .into_iter()
            .filter(|(file, place)| !leaving.named.iter().any(|gap| names(gap, file, place)))
            .collect();
        self.prefetch_left(&left, candidates, stop)?;
        let text = Text::of(self, leaving, keeps_targets, edits);
        let mut open: BTreeMap<(&WorkspacePath, bool), Vec<Position>> = BTreeMap::new();
        for (file, place) in left {
            let meaning = self.meaning(target, file, place, stop)?;
            match text.settles(&meaning, file, place) {
                Some(false) => {}
                Some(true) => edits
                    .entry(file.clone())
                    .or_default()
                    .push(renamed(file, place, new_name)?),
                None => {
                    let is_member = self.is_an_open_member(leaving, file, place)?;
                    if is_member != Some(false) {
                        open.entry((file, is_member.is_some()))
                            .or_default()
                            .push(place.position);
                    }
                }
            }
        }
        let gap = self.gap_of_an_unread_place();
        Ok(open
            .into_iter()
            .map(|((file, is_member), at)| {
                if is_member {
                    on_an_open_type(file, at)
                } else {
                    gap(file, at)
                }
            })
            .collect())
    }

    /// The gap of a place that the server reads nothing at, in the words of its language.
    fn gap_of_an_unread_place(&self) -> UnreadGap {
        if self.serves(super::Language::Go) {
            in_no_build
        } else if self.serves(super::Language::Java) {
            in_no_project
        } else {
            left_with_the_old_name
        }
    }

    /// gopls may need a new build for a file outside the target's build. Open only the
    /// files being asked about in this batch, using the same text as the candidate scan.
    fn prefetch_left(
        &mut self,
        places: &[(&WorkspacePath, &Occurrence)],
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if !self.serves(super::Language::Go) {
            return self.definitions_ahead(places, stop);
        }
        for batch in places.chunks(AHEAD) {
            for &(file, _) in batch.chunk_by(|a, b| a.0 == b.0).filter_map(<[_]>::first) {
                let read = candidates
                    .get(file)
                    .ok_or_else(|| super::failure::failed(format!("the rename candidate {file} was not read")))?;
                self.open(file, &read.text, stop)?;
            }
            self.definitions_ahead(batch, stop)?;
        }
        Ok(())
    }

    /// What the provider defines a place as.
    pub(super) fn meaning(
        &mut self,
        target: Target<'_>,
        file: &WorkspacePath,
        occurrence: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<Meaning, Failure> {
        match self.definitions(file, occurrence, stop) {
            Ok(definitions) => Ok(Meaning::of(target, &definitions)),
            Err(NoAnswer::Stopped) => Err(Failure::Cancelled),
            Err(NoAnswer::Failed(..)) => Ok(Meaning::Unanswered),
        }
    }

    /// Completes the rename of a target that a JavaScript file declares, in one file. TypeScript 7
    /// renames a `CommonJS` export without the places that read it through `require`: each such place
    /// that reads the export as a property gets the new name, one that reads a local binding needs
    /// none, and every other place that the provider defines as the target is a gap.
    fn complete_in(
        &mut self,
        (file, candidate): (&WorkspacePath, &Candidate),
        leaving: Leaving<'_>,
        edits: &mut Edits,
    ) -> Result<Option<Gap>, Failure> {
        let Leaving { new_name, candidates, stop, .. } = leaving;
        let left = self.targets_left_in(leaving, (file, candidate), edits)?;
        for (occurrence, _) in left.iter().filter(|(_, read)| matches!(read, Left::Taken)) {
            let span = renamed(file, occurrence, new_name)?.span;
            self.rename_what_takes(
                &(file, *occurrence, span),
                edits,
                new_name,
                candidates,
                stop,
            )?;
        }
        let taken = edits.get(file).map_or(&[][..], Vec::as_slice);
        let edited: Vec<_> = taken.iter().map(|edit| edit.span.start()).collect();
        let mut at = Vec::new();
        for (occurrence, read) in left
            .into_iter()
            .filter(|(at, _)| !edited.contains(&at.position))
        {
            match read {
                Left::Property => edits
                    .entry(file.clone())
                    .or_default()
                    .push(renamed(file, occurrence, new_name)?),
                Left::Taken | Left::Local => {}
                Left::Unknown => at.push(occurrence.position),
            }
        }
        Ok((!at.is_empty()).then(|| left_with_the_old_name(file, at)))
    }

    /// The code places of `candidate` that no edit renames and that the provider defines as the
    /// target, each with what it reads.
    fn targets_left_in<'c>(
        &mut self,
        Leaving { target, stop, .. }: Leaving<'_>,
        (file, candidate): (&WorkspacePath, &'c Candidate),
        edits: &Edits,
    ) -> Result<Vec<(&'c Occurrence, Left)>, Failure> {
        let edited = edits.get(file).map_or(&[][..], Vec::as_slice);
        let mut left = Vec::new();
        for occurrence in left_by(candidate, edited) {
            if matches!(
                self.meaning(target, file, occurrence, stop)?,
                Meaning::Target
            ) {
                left.push((occurrence, self.read_by(file, candidate, occurrence, stop)?));
            }
        }
        Ok(left)
    }

    /// What a place that the provider defines as the target reads: a property when a member
    /// access names it, a local binding when its references hold a declaration of the file that
    /// an initialiser follows.
    fn read_by(
        &mut self,
        file: &WorkspacePath,
        candidate: &Candidate,
        occurrence: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<Left, Failure> {
        if follows_a_dot(candidate, occurrence) {
            return Ok(Left::Property);
        }
        if super::rename_exports::binds_the_name_it_takes(candidate, occurrence) {
            return Ok(Left::Taken);
        }
        let mut listed = Listed::default();
        self.list(file, occurrence, &mut listed, stop)?;
        let local = candidate.occurrences.iter().any(|binding| {
            binding.declares
                && binding.place() != occurrence.place()
                && listed.holds(file, binding)
                && initialised(&candidate.text, binding)
        });
        Ok(if local { Left::Local } else { Left::Unknown })
    }
}

type UnreadGap = fn(&WorkspacePath, Vec<Position>) -> Gap;

/// What the text of a language says of a place that its server reads nothing at.
enum Text<'c> {
    Rust(ByScope<'c>),
    Python(&'c BTreeMap<WorkspacePath, Candidate>, &'c WorkspacePath),
    /// Whether a place that the server defines as the target is right to keep the old name.
    TypeScript(bool),
    /// The text of Go and Java says nothing that their servers do not.
    Silent,
}

impl<'c> Text<'c> {
    fn of(
        provider: &Provider,
        Leaving { root, target, candidates, .. }: Leaving<'c>,
        keeps_targets: bool,
        edits: &Edits,
    ) -> Self {
        if provider.serves(super::Language::Rust) {
            Self::Rust(ByScope::new(
                root,
                name_of(target, candidates),
                candidates,
                edits,
            ))
        } else if provider.serves(super::Language::Python) {
            Self::Python(candidates, target.0)
        } else if provider.serves(super::Language::TypeScript) {
            Self::TypeScript(keeps_targets)
        } else {
            Self::Silent
        }
    }

    /// Whether a place names the target, by the word of the server and then by the text. Where the
    /// two disagree, nothing is settled.
    fn settles(&self, meaning: &Meaning, file: &WorkspacePath, place: &Occurrence) -> Option<bool> {
        let is_defined = matches!(meaning, Meaning::Target);
        match (self, meaning) {
            (_, Meaning::Another) | (Self::Python(..) | Self::TypeScript(true), Meaning::Target) => Some(false),
            (Self::Python(candidates, target), _) => python_settles((file, candidates.get(file)?), place, target),
            (_, Meaning::Unanswered) | (Self::TypeScript(_), _) => None,
            // gopls and jdtls define every identifier of a project that they loaded, so a place
            // without a definition is one that they did not read.
            (Self::Silent, _) => is_defined.then_some(true),
            // The text may add a place to what the server defines, and never takes one away.
            (Self::Rust(scope), _) => scope
                .names_the_target(file, place)
                .filter(|is_target| *is_target >= is_defined),
        }
    }
}

/// Whether a Python name is the one that its file takes from `target`.
fn python_settles((file, read): (&WorkspacePath, &Candidate), place: &Occurrence, target: &WorkspacePath) -> Option<bool> {
    let module = crate::syntax::python::taken_from(&read.text, &(place.start_byte..place.end_byte))?;
    names_the_file(&module, file, target).then_some(true)
}

/// Whether the module that `importer` writes, with its dots, is the Python file `file`.
fn names_the_file(module: &str, importer: &WorkspacePath, file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    let is_package = path.file_stem().is_some_and(|stem| stem == "__init__");
    let named = if is_package {
        path.parent().map(Path::to_path_buf)
    } else {
        Some(path.with_extension(""))
    };
    let Some(named) = named else {
        return false;
    };
    let written = module.trim_start_matches('.');
    let below: std::path::PathBuf = written.split('.').filter(|part| !part.is_empty()).collect();
    match module.len() - written.len() {
        0 => !below.as_os_str().is_empty() && named.ends_with(below),
        dots => Path::new(importer.as_str())
            .ancestors()
            .nth(dots)
            .is_some_and(|package| package.join(below) == named),
    }
}

/// The name of the target, as its declaration spells it.
fn name_of<'c>((file, declarations): Target<'_>, candidates: &'c BTreeMap<WorkspacePath, Candidate>) -> &'c str {
    declarations
        .first()
        .zip(candidates.get(file))
        .and_then(|(at, read)| read.text.get(at.start_byte..at.end_byte))
        .unwrap_or_default()
}

/// Whether the provider kept the export under its old name, as `old: new` in the export object:
/// every consumer then still reads the old name, and renaming one would break it.
fn keeps_export_name(edits: &[super::Replacement], new_name: &str) -> bool {
    edits.iter().any(|edit| {
        edit.new_text
            .strip_suffix(new_name)
            .is_some_and(|head| head.trim_end().ends_with(':'))
    })
}

/// Whether an import that does not resolve is the gap of a place.
fn names(gap: &Gap, file: &WorkspacePath, place: &Occurrence) -> bool {
    matches!(gap, Gap::UnresolvedImport { file: named, at, .. } if named == file && at.contains(&place.position))
}

/// The code places of every file that no edit renames.
fn all_left<'c>(candidates: &'c BTreeMap<WorkspacePath, Candidate>, edits: &Edits) -> Vec<(&'c WorkspacePath, &'c Occurrence)> {
    candidates
        .iter()
        .flat_map(|(file, read)| {
            let edited = edits.get(file).map_or(&[][..], Vec::as_slice);
            left_by(read, edited).map(move |at| (file, at))
        })
        .collect()
}

/// The code places of a file, other than declarations, that no edit covers. An edit may write more
/// than the name, such as a whole import line.
fn left_by<'c>(candidate: &'c Candidate, edits: &[super::Replacement]) -> impl Iterator<Item = &'c Occurrence> {
    let mut edited: Vec<_> = edits
        .iter()
        .map(|edit| (edit.span.start(), edit.span.end()))
        .collect();
    edited.sort_unstable();
    candidate
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.is_code && !occurrence.declares)
        .filter(move |occurrence| {
            let at = occurrence.position;
            let before = edited.partition_point(|(start, _)| *start <= at);
            let last = edited.split_at(before).0.last();
            last.is_none_or(|(_, end)| *end <= at)
        })
}

fn left_with_the_old_name(file: &WorkspacePath, at: Vec<Position>) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        at,
        "the rename leaves this place with the old name, though the provider defines it as the target or gives no definition"
            .to_owned(),
    )
}

fn in_no_build(file: &WorkspacePath, at: Vec<Position>) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        at,
        "this place keeps the old name, and gopls reads nothing here: a `//go:build` line or a platform leaves the file out \
of the build, or Go could not load its package. Read these places and rename the ones that mean the symbol"
            .to_owned(),
    )
}

fn in_no_project(file: &WorkspacePath, at: Vec<Position>) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        at,
        "this place keeps the old name, and jdtls reads nothing here: its Maven or Gradle project may not have loaded. Read \
these places and rename the ones that mean the symbol"
            .to_owned(),
    )
}

/// Whether an initialiser follows a declared name: `name = value`, not a comparison or an arrow.
fn initialised(text: &str, binding: &Occurrence) -> bool {
    let after = text
        .get(binding.end_byte..)
        .unwrap_or_default()
        .trim_start();
    after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>")
}

/// The edit that gives the new name to one place.
pub(super) fn renamed(file: &WorkspacePath, occurrence: &Occurrence, new_name: &str) -> Result<super::Replacement, Failure> {
    let end = Position { line: occurrence.position.line, column: occurrence.end_column };
    let span = code_contract::EditRange::new(file.clone(), occurrence.position, end).map_err(super::failure::failed)?;
    Ok(super::Replacement { span, new_text: new_name.to_owned() })
}

/// The places where the target's file exports it as `module.exports = { name }`. TypeScript 7
/// defines a name that `require` reads as that property, and never as the declaration behind it.
fn exported(question: &Question<'_>, listed: &Listed) -> Result<Vec<Occurrence>, Failure> {
    let Some(source) = question.candidates.get(question.target_file) else {
        return Ok(Vec::new());
    };
    let mut places = Vec::new();
    for edge in source
        .calls
        .get(question.name)
        .into_iter()
        .flat_map(|sites| &sites.forwards)
        .filter(|edge| edge.name == question.name && matches!(edge.destination, Destination::Member { exported: true, .. }))
    {
        if listed.holds(question.target_file, &at(source, &edge.value)?) {
            places.push(at(source, &edge.key)?);
        }
    }
    Ok(places)
}

fn defines_the_target(question: &Question<'_>, exported: &[Occurrence], said: &Said) -> bool {
    let Said::Defined(definitions) = said else {
        return false;
    };
    let is = |declarations| {
        definitions.iter().any(|definition| {
            is_the_target(
                (question.target_file, declarations),
                definition.file.as_ref(),
                definition.place,
            )
        })
    };
    is(question.declarations) || is(exported)
}

/// Whether a place that the provider gave as a definition is a declaration of the target.
fn is_the_target((file, declarations): Target<'_>, defined_in: Option<&WorkspacePath>, place: (u32, u32)) -> bool {
    defined_in == Some(file)
        && declarations
            .iter()
            .any(|declaration| declaration.place() == place)
}

#[cfg(test)]
mod tests {
    use code_contract::{EditRange, Position, WorkspacePath};

    use super::{left_by, renamed};
    use crate::provider::Replacement;

    #[test]
    fn a_place_inside_a_wider_edit_is_not_left() {
        let file = WorkspacePath::parse("Owner.java").expect("a path");
        let text = "class Owner {\n  void keep() { add(pet); add(dog); }\n}\n".to_owned();
        let read = crate::workspace::examine(text, &file, "add").expect("a candidate");
        let columns = |edits: &[Replacement]| {
            left_by(&read, edits)
                .map(|at| at.position.column.get())
                .collect::<Vec<_>>()
        };
        let one_based = |number| std::num::NonZeroU32::new(number).expect("a number from 1");
        let at = |column| Position { line: one_based(2), column: one_based(column) };
        let statement = EditRange::new(file.clone(), at(3), at(26)).expect("a range");
        let wide = Replacement { span: statement, new_text: "void keep() { put(pet);".to_owned() };
        assert_eq!(columns(&[]), [17, 27]);
        assert_eq!(columns(&[wide]), [27]);
        let second = &read.occurrences[1];
        let narrow = renamed(&file, second, "put").ok().expect("an edit");
        assert_eq!(columns(&[narrow]), [17]);
    }
}
