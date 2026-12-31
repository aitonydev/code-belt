//! Renaming a CSS custom property across the stylesheets of a workspace. Code Belt reads every
//! declaration and `var()` of the name from the syntax of each stylesheet; a spelling it cannot
//! read as a use (a string in code, a component's style block, an unread statement) is a gap, and
//! a rename with a gap is planned and never written. After a write, Code Belt reads the files again and
//! counts the names it finds.

use std::collections::BTreeMap;
use std::path::Path;

use ait_core::Effected;
use code_contract::{
    ChangeDone, ChangeGap, ChangePlan, ChangeRefusal, ChangeRename, EditRange, FileTarget, Gap, Provider, Refusal,
    Verification, WorkspacePath,
};

use crate::provider::Replacement;
use crate::shown::Text;
use crate::syntax::formats::{Destination, Format, Kind};
use crate::{Code, Ending, change, workspace};

use super::catalog::Catalog;
use super::domain::Domain;

/// A Tailwind `@theme` token names utilities (`bg-primary`) in class strings, which Code Belt does not
/// rewrite: renaming one is planned with this gap and never written.
const THEME_RENAME: &str =
    "the property is a Tailwind @theme token, whose utilities in class strings Code Belt does not rewrite";

/// A rename that settled: its effect, its gaps, and how many files its outcome covers.
pub(crate) type Renamed = (Effected<ChangePlan, ChangeDone>, Vec<ChangeGap>, u32);

/// Whether the names of this file are renamed by Code Belt's reader of stylesheets or of SQL.
pub(crate) fn renames_names(file: &WorkspacePath) -> bool {
    Format::of(Path::new(file.as_str())).is_some_and(|format| format == Format::CSS || format.is_sql())
}

/// Whether `name` is a SQL identifier that needs no quotes to keep its spelling in any dialect
/// that reads it quoted.
fn is_sql_identifier(name: &str) -> bool {
    name.starts_with(|character: char| character.is_ascii_alphabetic() || character == '_')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '$'))
}

/// Whether `name` is a custom property: two hyphens, then what a CSS identifier holds.
fn is_custom_property(name: &str) -> bool {
    name.strip_prefix("--").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_') || !character.is_ascii())
    })
}

impl Code {
    /// Writes the plan of a rename of a custom property, then reads each stylesheet again.
    pub(crate) fn style_commit(
        &self,
        request: &ChangeRename,
        plan: &ChangePlan,
        stop: &dyn Fn() -> bool,
    ) -> Result<change::Settled, Ending> {
        let mut settled = self.commit(plan, stop)?;
        let (file, ..) = request.target.symbol()?;
        if Format::of(Path::new(file.as_str())).is_some_and(Format::is_sql) {
            return Ok(settled);
        }
        settled.done.verification = self.reread(&settled.done.verification, request, plan);
        if let Verification::Failed { by, output } = &settled.done.verification {
            settled
                .gaps
                .push(ChangeGap::VerificationFailed { check: by.clone(), output: output.clone() });
        }
        Ok(settled)
    }

    pub(crate) fn style_rename_plan(
        &self,
        request: &ChangeRename,
        stop: &dyn Fn() -> bool,
    ) -> Result<(ChangePlan, Vec<ChangeGap>), Ending> {
        let (file, name, _) = request.target.symbol()?;
        if Format::of(Path::new(file.as_str())).is_some_and(Format::is_sql) {
            return self.table_rename_plan(request, (file, name), stop);
        }
        let root = self.workspace();
        let mut catalog = Catalog::new(root);
        catalog.parse_file(file, Format::CSS);
        let (target, _) = catalog.select(file, &request.target)?;
        let FileTarget::CssCustomProperty { name: old, .. } = &target else {
            return Err(change::refused(ChangeRefusal::UnsupportedWriter {
                reason: format!(
                    "Code Belt renames a CSS custom property; {name} is a class, an id or keyframes, which markup also spells"
                ),
            })
            .into());
        };
        if !is_custom_property(&request.new_name) {
            return Err(change::refused(ChangeRefusal::NotAName { name: request.new_name.clone() }).into());
        }
        catalog.wanted = Some(old.clone());
        catalog.note_gaps(file);
        catalog.read_domains(&[Domain::Css], Some(file), stop)?;
        let (references, gaps) = catalog.style_incoming(&target, stop)?;
        catalog.gaps.extend(gaps);
        let mut places = declared(&catalog, Kind::CustomProperty, old);
        places.extend(references.iter().map(|reference| reference.from.clone()));
        refuse_a_taken_name(&catalog, &request.new_name)?;
        let (edits, outside) = replacements(&places, &request.new_name);
        let snapshot = catalog.snapshot()?;
        let texts = edited_texts(&catalog, &edits);
        let program = Format::CSS.origin().program;
        let plan = change::plan(
            &edits,
            &texts,
            snapshot,
            Provider { name: program.name, version: program.version },
            crate::question::rename_intent(request),
        );
        let theme = catalog.theme_gap(old, THEME_RENAME);
        let gaps = catalog
            .gaps
            .into_iter()
            .chain(outside)
            .chain(theme)
            .map(|gap| ChangeGap::Search { gap })
            .collect();
        Ok((plan, gaps))
    }

    /// The plan of renaming a SQL table where its declarations, the SQL that names it and the
    /// table calls of an ORM spell it. The evidence is that of its deletion, so an application file
    /// that may name the table in a query is a gap, and a rename with a gap is never written.
    fn table_rename_plan(
        &self,
        request: &ChangeRename,
        (file, name): (&WorkspacePath, &code_contract::SymbolName),
        stop: &dyn Fn() -> bool,
    ) -> Result<(ChangePlan, Vec<ChangeGap>), Ending> {
        let target_format =
            Format::of(Path::new(file.as_str())).ok_or_else(|| Refusal::NoProviderForFile { file: file.clone() })?;
        let root = self.workspace();
        let (mut catalog, target, references) = super::evidence(
            root,
            (file, target_format),
            &request.target,
            super::Direction::Deleting,
            stop,
        )?;
        let FileTarget::SqlTable { name: old, .. } = &target else {
            return Err(change::refused(ChangeRefusal::UnsupportedWriter {
                reason: format!("Code Belt renames a SQL table; {name} is a column"),
            })
            .into());
        };
        if !is_sql_identifier(&request.new_name) {
            return Err(change::refused(ChangeRefusal::NotAName { name: request.new_name.clone() }).into());
        }
        let taken = declared(&catalog, Kind::Table, &request.new_name);
        if !taken.is_empty() {
            return Err(change::refused(ChangeRefusal::NameTaken { name: request.new_name.clone(), at: taken }).into());
        }
        let mut places = declared(&catalog, Kind::Table, old);
        places.extend(references.into_iter().map(|reference| reference.from));
        let (edits, texts) = written_in_places(&mut catalog, &places, old, &request.new_name);
        let program = target_format.origin().program;
        let plan = change::plan(
            &edits,
            &texts,
            catalog.snapshot()?,
            Provider { name: program.name, version: program.version },
            crate::question::rename_intent(request),
        );
        let gaps = catalog
            .gaps
            .into_iter()
            .map(|gap| ChangeGap::Search { gap })
            .collect();
        Ok((plan, gaps))
    }

    /// Reads each written file again: the old name must be gone, and the new one must stand where
    /// the plan put it.
    fn reread(&self, readback: &Verification, request: &ChangeRename, plan: &ChangePlan) -> Verification {
        match readback {
            Verification::Passed { .. } => self.counted_verdict(request, plan),
            other => other.clone(),
        }
    }

    fn counted_verdict(&self, request: &ChangeRename, plan: &ChangePlan) -> Verification {
        let by = "a second reading of each edited stylesheet with tree-sitter-css".to_owned();
        let Some(old) = renamed_name(request) else {
            return Verification::NotRun { reason: "the renamed name was not read again".to_owned() };
        };
        match self.counted(plan, old, &request.new_name) {
            Err(file) => Verification::Failed { by, output: format!("{file} could not be read again") },
            Ok((0, new_found)) if new_found >= plan.edits.len() => Verification::Passed { by, existing: None },
            Ok((old_left, new_found)) => Verification::Failed {
                by,
                output: format!(
                    "{old_left} spellings of {old} remain, and {new_found} of {} stand, for {} edits",
                    request.new_name,
                    plan.edits.len()
                ),
            },
        }
    }

    /// The spellings of the old and of the new name in every written file, or the file that could
    /// not be read.
    fn counted(&self, plan: &ChangePlan, old: &str, new: &str) -> Result<(usize, usize), WorkspacePath> {
        plan.files
            .iter()
            .map(|planned| &planned.file)
            .try_fold((0, 0), |(before, after), file| {
                let (old_here, new_here) = self.counts(file, old, new).ok_or_else(|| file.clone())?;
                Ok((before + old_here, after + new_here))
            })
    }

    /// How many declarations and uses of `old` and of `new` the file holds now.
    fn counts(&self, file: &WorkspacePath, old: &str, new: &str) -> Option<(usize, usize)> {
        let text = workspace::text(&self.workspace, file).ok()?;
        let document = Format::of(Path::new(file.as_str()))?.parse(&text).ok()?;
        let named = |wanted: &str| {
            document
                .declarations()
                .iter()
                .filter(|(_, item)| item.name == wanted)
                .count()
                + document
                    .links
                    .iter()
                    .filter(|link| matches!(&link.target, Destination::CustomProperty(spelled) if spelled == wanted))
                    .count()
        };
        Some((named(old), named(new)))
    }
}

fn renamed_name(request: &ChangeRename) -> Option<&str> {
    let (_, name, _) = request.target.symbol().ok()?;
    name.parts().last().map(String::as_str)
}

/// The declarations of a name of one kind in every file that was read.
fn declared(catalog: &Catalog<'_>, kind: Kind, old: &str) -> Vec<code_contract::Span> {
    catalog
        .ready
        .iter()
        .flat_map(|(path, file)| {
            let text = Text::new(path, &file.source);
            file.document
                .declarations()
                .into_iter()
                .filter(|(_, item)| item.kind == kind && item.name == old)
                .filter_map(|(_, item)| text.span(item.at.start, item.at.end).ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The new name must be spelled nowhere yet: renaming onto it would join two properties.
fn refuse_a_taken_name(catalog: &Catalog<'_>, new_name: &str) -> Result<(), Ending> {
    let at = declared(catalog, Kind::CustomProperty, new_name);
    if at.is_empty() {
        return Ok(());
    }
    Err(change::refused(ChangeRefusal::NameTaken { name: new_name.to_owned(), at }).into())
}

/// The replacements of the places in files that Code Belt writes, and a gap for each place in a file
/// that it does not: a component's style block, which no stylesheet reader rewrites.
fn replacements(places: &[code_contract::Span], new_name: &str) -> (BTreeMap<WorkspacePath, Vec<Replacement>>, Vec<Gap>) {
    let mut edits: BTreeMap<WorkspacePath, Vec<Replacement>> = BTreeMap::new();
    let mut outside = Vec::new();
    for place in places {
        if Format::of(Path::new(place.file().as_str())).is_none() {
            outside.push(crate::answer::no_verdict(
                place.file().clone(),
                vec![place.start()],
                "a component's style block spells the property, and Code Belt does not rewrite components".to_owned(),
            ));
            continue;
        }
        edits
            .entry(place.file().clone())
            .or_default()
            .push(Replacement { span: EditRange::from(place.clone()), new_text: new_name.to_owned() });
    }
    (edits, outside)
}

fn edited_texts(catalog: &Catalog<'_>, edits: &BTreeMap<WorkspacePath, Vec<Replacement>>) -> change::Texts {
    edits
        .keys()
        .filter_map(|file| {
            let held = catalog.file(file)?;
            Some((
                file.clone(),
                (held.source.clone(), *catalog.read.get(file)?),
            ))
        })
        .collect()
}

/// The edits that write `new_name` for `old` inside each place, with the text of each edited file;
/// a place that does not spell `old` is a gap of the catalog.
fn written_in_places(
    catalog: &mut Catalog<'_>,
    places: &[code_contract::Span],
    old: &str,
    new_name: &str,
) -> (BTreeMap<WorkspacePath, Vec<Replacement>>, change::Texts) {
    let mut texts = change::Texts::new();
    let mut edits: BTreeMap<WorkspacePath, Vec<Replacement>> = BTreeMap::new();
    for place in places {
        let held = texts.entry(place.file().clone()).or_insert_with(|| {
            let source = catalog
                .file(place.file())
                .map(|file| file.source.clone())
                .or_else(|| workspace::text(catalog.root, place.file()).ok())
                .unwrap_or_default();
            let digest = blake3::hash(source.as_bytes());
            (source, digest)
        });
        match spelled_within(&held.0, place, old) {
            Some(span) => edits
                .entry(place.file().clone())
                .or_default()
                .push(Replacement { span, new_text: new_name.to_owned() }),
            None => catalog.gaps.push(crate::answer::no_verdict(
                place.file().clone(),
                vec![place.start()],
                format!("the table is named here in a spelling other than {old}, which Code Belt does not rewrite"),
            )),
        }
    }
    texts.retain(|file, _| edits.contains_key(file));
    (edits, texts)
}

/// The range of `name` inside a place, which may hold its quotes: a place that spells it in
/// another case or not at all has none.
fn spelled_within(text: &str, place: &code_contract::Span, name: &str) -> Option<EditRange> {
    let start = change::offset(text, place.start())?;
    let end = change::offset(text, place.end())?;
    let at = start + text.get(start..end)?.find(name)?;
    Text::new(place.file(), text)
        .span(at, at + name.len())
        .ok()
        .map(EditRange::from)
}
