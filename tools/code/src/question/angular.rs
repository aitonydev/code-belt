//! The templates of an Angular application, which name the members of its components and which no
//! TypeScript server reads. The Angular language server answers for them with the Angular
//! compiler, so a rename of a member that only its class's Angular decorator made uncertain can be
//! complete.

use std::collections::BTreeMap;

use code_contract::{Gap, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast::ast::Decorator;
use oxc::ast_visit::Visit;
use oxc::parser::Parser;

use crate::Code;
use crate::provider::{ANGULAR, LOAD_BOUND, Language, Renamed, Replacement, cannot_rename};
use crate::syntax::{source_type, spelling};
use crate::workspace::{self, Candidate, Occurrence};

use super::{Ending, Selection};

type Edits = BTreeMap<WorkspacePath, Vec<Replacement>>;

/// Names that Angular calls on a class of its own accord, with no reference in code or template.
/// Angular finds a lifecycle hook by its name, whether or not the class declares the interface, so
/// a name rule catches what an implementation request to tsrs would miss; a wrong match only keeps
/// a gap.
const CALLED_BY_ANGULAR: &[&str] = &[
    "transform",
    "writeValue",
    "registerOnChange",
    "registerOnTouched",
    "setDisabledState",
];

impl Code {
    /// Completes a TypeScript rename with the template edits of the Angular language server, and
    /// drops the decorator gap that they account for. Anything that it cannot settle keeps the
    /// gap, with the reason added to it.
    pub(super) fn angular_rename(
        &self,
        selection: &mut Selection<'_>,
        (file, first): (&WorkspacePath, &Occurrence),
        new_name: &str,
        edits: &mut Edits,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let Some(gap) = self.settleable(selection, file) else {
            return Ok(());
        };
        match self.template_edits(selection, file, first, new_name, edits, stop)? {
            Ok((renamed, templates)) => {
                *edits = renamed;
                selection.gaps.remove(gap);
                selection.gaps.retain(|gap| {
                    !matches!(gap, Gap::UnreadLanguage { file, .. } if edits.contains_key(file) || templates.contains(file))
                });
            }
            Err(why) => {
                if let Some(Gap::NoVerdict { reason, .. }) = selection.gaps.get_mut(gap) {
                    reason.push_str("; the Angular language server did not account for them: ");
                    reason.push_str(&why);
                }
            }
        }
        Ok(())
    }

    /// The index of the decorator gap of the target, when only Angular decorators of its class
    /// raise it and their own text does not spell the name.
    fn settleable(&self, selection: &Selection<'_>, file: &WorkspacePath) -> Option<usize> {
        if !self.asks_angular(selection) {
            return None;
        }
        let index = selection
            .gaps
            .iter()
            .position(|gap| decorator_gap(gap, file))?;
        let Some(Gap::NoVerdict { at, .. }) = selection.gaps.get(index) else {
            return None;
        };
        class_only(selection, file, at).then_some(index)
    }

    /// Whether the Angular server can answer for this target: a TypeScript name, not one that
    /// Angular calls of its own accord, in an Angular workspace with the server selected.
    fn asks_angular(&self, selection: &Selection<'_>) -> bool {
        selection.language == Language::TypeScript
            && !called_by_angular(selection.spelled)
            && crate::provider::angular_is_selected()
            && crate::change::is_angular(&self.workspace)
    }

    /// The edits of the Angular language server, when they hold every edit of the TypeScript
    /// server, and the unread markup files that its compiler read as templates; else why they
    /// cannot be used.
    fn template_edits(
        &self,
        selection: &mut Selection<'_>,
        file: &WorkspacePath,
        first: &Occurrence,
        new_name: &str,
        edits: &Edits,
        stop: &dyn Fn() -> bool,
    ) -> Result<Result<(Edits, Vec<WorkspacePath>), String>, Ending> {
        self.read_templates(selection)?;
        let (Renamed { edits: angular, files, .. }, templates) =
            match self.angular_renamed(selection, (file, first), new_name, stop)? {
                Ok(renamed) => renamed,
                Err(why) => return Ok(Err(why)),
            };
        if !files.is_empty() {
            return Ok(Err("it renames files".to_owned()));
        }
        Ok(holds_every(&angular, edits)
            .then_some((angular, templates))
            .ok_or_else(|| "its edits do not hold every edit of the TypeScript server".to_owned()))
    }

    /// Gives the Angular server the markup files that spell the name, which the scan left unread.
    fn read_templates(&self, selection: &mut Selection<'_>) -> Result<(), Ending> {
        let markup_files: Vec<_> = unread_markup(selection).cloned().collect();
        for file in &markup_files {
            let text = workspace::text(&self.workspace, file)
                .map_err(|reason| code_contract::Refusal::TargetFileNotRead { file: file.clone(), reason })?;
            selection
                .candidates
                .entry(file.clone())
                .or_insert_with(|| markup(text));
        }
        Ok(())
    }

    /// The rename that the Angular server gives, or why it gave none.
    fn angular_renamed(
        &self,
        selection: &Selection<'_>,
        (file, first): (&WorkspacePath, &Occurrence),
        new_name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Result<(Renamed, Vec<WorkspacePath>), String>, Ending> {
        let mut provider = match self.lease_profile(&ANGULAR, LOAD_BOUND, stop) {
            Ok(provider) => provider,
            Err(ending) => return why(ending).map(Err),
        };
        let renamed = match provider.rename(
            file,
            first,
            new_name,
            &selection.candidates,
            (&|| Err(cannot_rename()), stop),
        ) {
            Ok(renamed) => renamed,
            Err(failure) => return why(failure.into()).map(Err),
        };
        // A markup file that the compiler does not hold as a template keeps its gap, and so does
        // one that the server could not place.
        let templates = unread_markup(selection)
            .filter(|markup| {
                provider
                    .is_component_template(markup, stop)
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        Ending::check_stop(stop)?;
        Ok(Ok((renamed, templates)))
    }
}

/// Whether the decorators at `at` are only those of the target's class, and their own text does
/// not spell the name: a decorator on the member itself, or class metadata that names it in a
/// string (`host: { '(click)': 'toggle()' }`), is a use that no server reports.
fn class_only(selection: &Selection<'_>, file: &WorkspacePath, at: &[code_contract::Position]) -> bool {
    let (Some(shown), Some(target)) = (selection.shown.first(), selection.candidates.get(file)) else {
        return false;
    };
    let own = at
        .iter()
        .any(|place| (shown.lines.first..=shown.lines.last).contains(&place.line));
    let spelled = class_decorators(&target.text, file)
        .iter()
        .any(|decorator| spelling::has_word(decorator, selection.spelled));
    !own && !spelled
}

/// Why the Angular server gave no answer, in words; a cancellation ends the question.
fn why(ending: Ending) -> Result<String, Ending> {
    match ending {
        Ending::Refused(refusal) => Ok(serde_json::to_string(&refusal).unwrap_or_else(|error| error.to_string())),
        Ending::Unavailable(missing) => Ok(missing.to_string()),
        Ending::Cancelled => Err(Ending::Cancelled),
    }
}

/// Whether the edits of the Angular server hold every edit of the TypeScript server, at the same
/// place and with the same text. They may add more: the places in templates.
pub(super) fn holds_every(angular: &Edits, typescript: &Edits) -> bool {
    typescript.iter().all(|(file, wanted)| {
        angular.get(file).is_some_and(|held| {
            wanted.iter().all(|edit| {
                held.iter()
                    .any(|other| other.span == edit.span && other.new_text == edit.new_text)
            })
        })
    })
}

fn called_by_angular(name: &str) -> bool {
    let hook = name
        .strip_prefix("ng")
        .and_then(|rest| rest.chars().next())
        .is_some_and(char::is_uppercase);
    hook || CALLED_BY_ANGULAR.contains(&name)
}

fn decorator_gap(gap: &Gap, file: &WorkspacePath) -> bool {
    matches!(gap, Gap::NoVerdict { file: at, reason, .. } if at == file && reason.starts_with("the syntax tree found decorators"))
}

/// The text of each decorator of a class in the file: its metadata can name a member in a string.
fn class_decorators(text: &str, file: &WorkspacePath) -> Vec<String> {
    struct Decorators<'t> {
        text: &'t str,
        found: Vec<String>,
    }
    impl<'a> Visit<'a> for Decorators<'_> {
        fn visit_class(&mut self, class: &oxc::ast::ast::Class<'a>) {
            for Decorator { span, .. } in &class.decorators {
                let range = usize::try_from(span.start).unwrap_or(usize::MAX)..usize::try_from(span.end).unwrap_or(usize::MAX);
                self.found.extend(self.text.get(range).map(str::to_owned));
            }
            oxc::ast_visit::walk::walk_class(self, class);
        }
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    let mut decorators = Decorators { text, found: Vec::new() };
    decorators.visit_program(&parsed.program);
    decorators.found
}

/// A markup file read for the Angular server, which has no TypeScript occurrences.
pub(super) fn markup(text: String) -> Candidate {
    Candidate {
        digest: blake3::hash(text.as_bytes()),
        text: text.into(),
        occurrences: Vec::new(),
        bindings: Vec::new(),
        imports: Vec::new(),
        calls: BTreeMap::new(),
    }
}

/// The markup files that spell the name and that the scan left unread.
fn unread_markup<'s>(selection: &'s Selection<'_>) -> impl Iterator<Item = &'s WorkspacePath> {
    selection.gaps.iter().filter_map(|gap| match gap {
        Gap::UnreadLanguage { file, language } if language == "html" => Some(file),
        _ => None,
    })
}

#[cfg(test)]
#[path = "angular_tests.rs"]
mod tests;
