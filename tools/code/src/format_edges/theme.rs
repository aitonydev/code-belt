//! The uses of a Tailwind `@theme` token that no stylesheet or markup link names: the utilities
//! (`bg-primary`, `hover:bg-primary`, `text-primary/50`) in class strings. The project's own
//! Tailwind says which theme variables each utility reads (`provider::tailwind`); a token Code Belt
//! cannot ask about leaves a gap, and so does every class built at run time, which may be one.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use code_contract::{EvidenceSource, FileTarget, FormatReference, Gap, Origin, Provider, WorkspacePath};

use crate::provider::tailwind::{self, Scan, Scanned, Utility};
use crate::shown::Text;
use crate::syntax::formats::link::{DocumentTarget, document_target};
use crate::syntax::formats::{Destination, Link, StyleName};
use crate::{Ending, workspace};

use super::catalog::{Catalog, File};
use super::style::no_verdict;

const NO_ENTRY: &str = "the property is a Tailwind @theme token, but no stylesheet imports tailwindcss, so the utilities that use it cannot be read";
/// The most stylesheets that import Tailwind that one question asks: each is a run of Node.
const MOST_ENTRIES: usize = 6;
const DYNAMIC_CLASS: &str = "a class is built at run time here, and it may be a utility of this Tailwind theme token";
const STRING_START: &str = "a string spells the start of a class that a script may complete at run time, and it may be a utility of this Tailwind theme token";

type Found = (Vec<FormatReference>, Vec<Gap>);

/// A declaration of a name inside a Tailwind `@theme`.
struct Declared<'a> {
    path: &'a WorkspacePath,
    file: &'a File,
    at: usize,
}

impl Catalog<'_> {
    /// The declaration of `name` in a Tailwind `@theme`, if a stylesheet holds one.
    fn theme_declaration(&self, name: &str) -> Option<Declared<'_>> {
        self.ready.iter().find_map(|(path, file)| {
            let (_, item) = file
                .document
                .declarations()
                .into_iter()
                .find(|(holders, item)| item.name == name && holders.iter().any(|holder| holder.starts_with("@theme")))?;
            Some(Declared { path, file, at: item.at.start })
        })
    }

    /// Whether a Tailwind `@theme` declares `name`.
    pub(super) fn is_theme_token(&self, name: &str) -> bool {
        self.theme_declaration(name).is_some()
    }

    /// The gap at the declaration of `name` in a Tailwind `@theme`, with the reason given.
    pub(super) fn theme_gap(&self, name: &str, reason: &str) -> Option<Gap> {
        self.theme_declaration(name)
            .map(|declared| declared.gap(reason))
    }

    /// The uses of the theme token `name`, or `None` when no `@theme` declares it. Each stylesheet
    /// that imports Tailwind and reaches the declaration has its own design system and its own
    /// sources, so each is asked.
    pub(super) fn theme_uses(&self, name: &str, target: &FileTarget, stop: &dyn Fn() -> bool) -> Result<Option<Found>, Ending> {
        let Some(declared) = self.theme_declaration(name) else {
            return Ok(None);
        };
        let entries = self.tailwind_entries(declared.path);
        if entries.is_empty() {
            return Ok(Some((Vec::new(), vec![declared.gap(NO_ENTRY)])));
        }
        let mut found: Found = (Vec::new(), Vec::new());
        if entries.len() > MOST_ENTRIES {
            found.1.push(declared.gap(&format!(
                "{} stylesheets that import tailwindcss reach this token, and Code Belt reads the nearest {MOST_ENTRIES}",
                entries.len()
            )));
        }
        for entry in entries.into_iter().take(MOST_ENTRIES) {
            let (uses, gaps) = self.entry_uses(entry, (name, target), &declared, stop)?;
            push_new(&mut found.0, uses);
            push_new(&mut found.1, gaps);
        }
        Ok(Some(found))
    }

    /// The uses that one stylesheet's Tailwind reads, or the gap that says why it cannot.
    fn entry_uses(
        &self,
        entry: &WorkspacePath,
        (name, target): (&str, &FileTarget),
        declared: &Declared<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Found, Ending> {
        let asked = if self.builds_prefixed_classes() {
            self.asked_tokens(name)
        } else {
            Vec::new()
        };
        Ok(match &*self.scan_of(entry, asked, stop)? {
            Scan::Unavailable(reason) => (
                Vec::new(),
                vec![declared.gap(&format!("{entry}: {reason}"))],
            ),
            Scan::Read(scanned) => self.utilities(scanned, (name, target), declared.path),
        })
    }

    /// The tokens a scan is asked about for `name`: every one that the question judges, when it
    /// names them and `name` is among them, so that one scan serves them all.
    fn asked_tokens(&self, name: &str) -> Vec<String> {
        if self.tokens.iter().any(|token| token == name) {
            self.tokens.clone()
        } else {
            vec![name.to_owned()]
        }
    }

    /// The scan of one entry stylesheet for the tokens asked about, run once for each question.
    fn scan_of(&self, entry: &WorkspacePath, asked: Vec<String>, stop: &dyn Fn() -> bool) -> Result<Rc<Scan>, Ending> {
        let key = (entry.clone(), asked);
        if let Some(scan) = self.scans.borrow().get(&key) {
            return Ok(Rc::clone(scan));
        }
        let scan = Rc::new(tailwind::scan(self.root, entry, &key.1, stop)?);
        self.scans.borrow_mut().insert(key, Rc::clone(&scan));
        Ok(scan)
    }

    /// The stylesheets that import `tailwindcss` and reach the declaring one by their own imports,
    /// nearest first; when none does, the nearest of all, as an alias such as `@acme/ui/theme.css`
    /// hides the import.
    fn tailwind_entries(&self, declaring: &WorkspacePath) -> Vec<&WorkspacePath> {
        let shared = |path: &WorkspacePath| {
            path.as_str()
                .split('/')
                .zip(declaring.as_str().split('/'))
                .take_while(|(left, right)| left == right)
                .count()
        };
        let mut entries: Vec<&WorkspacePath> = self
            .ready
            .iter()
            .filter(|(_, file)| imports_tailwind(&file.source))
            .map(|(path, _)| path)
            .collect();
        entries.sort_by_key(|path| (*path != declaring, std::cmp::Reverse(shared(path))));
        let reaching: Vec<&WorkspacePath> = entries
            .iter()
            .copied()
            .filter(|entry| self.imports(entry, declaring))
            .collect();
        if reaching.is_empty() {
            entries.into_iter().take(1).collect()
        } else {
            reaching
        }
    }

    /// Whether `from` is `to` or imports it, through the local stylesheets that each one imports.
    fn imports(&self, from: &WorkspacePath, to: &WorkspacePath) -> bool {
        let mut seen = BTreeSet::from([from.clone()]);
        let mut pending = vec![from.clone()];
        while let Some(path) = pending.pop() {
            if &path == to {
                return true;
            }
            pending.extend(
                self.imported(&path)
                    .filter(|imported| seen.insert(imported.clone())),
            );
        }
        false
    }

    /// The local files that a stylesheet links to.
    fn imported(&self, path: &WorkspacePath) -> impl Iterator<Item = WorkspacePath> {
        self.ready.get(path).into_iter().flat_map(move |file| {
            file.document
                .links
                .iter()
                .filter_map(move |link| match &link.target {
                    Destination::Link(spelled) => match document_target(path, spelled) {
                        DocumentTarget::Local { file, .. } => Some(file),
                        _ => None,
                    },
                    _ => None,
                })
        })
    }

    /// The utilities that read `name`, as references, and a gap for each place where Code Belt could
    /// not place one or where a class may be built that reads it.
    fn utilities(&self, scanned: &Scanned, (name, target): (&str, &FileTarget), anchor: &WorkspacePath) -> Found {
        let origin = Origin {
            source: EvidenceSource::LanguageProvider,
            program: Provider { name: "@tailwindcss/oxide".to_owned(), version: scanned.version.clone() },
        };
        let mut by_file: BTreeMap<&str, Vec<&Utility>> = BTreeMap::new();
        for utility in scanned
            .uses
            .iter()
            .filter(|utility| utility.variables.iter().any(|read| read == name))
        {
            by_file.entry(&utility.file).or_default().push(utility);
        }
        // Tailwind writes a utility only for a candidate that its scan finds spelled in a source
        // (https://tailwindcss.com/docs/detecting-classes-in-source-files), so a class built at run
        // time reads the token only when a scanned utility does, or when a stylesheet adds
        // candidates that the scan does not return. A plugin's utilities are in the design system
        // that the scan loaded, so they need no gap of their own.
        let may_be_built = !by_file.is_empty() || self.adds_unscanned_candidates();
        let dynamic = if may_be_built {
            self.dynamic_class_gaps(scanned, name)
        } else {
            Vec::new()
        };
        let (mut references, mut gaps) = (Vec::new(), dynamic);
        for (file, utilities) in by_file {
            let (placed, unplaced) = self.placed(file, &utilities, (target, &origin), anchor);
            references.extend(placed);
            gaps.extend(unplaced);
        }
        (references, gaps)
    }

    /// The references of the utilities of one file, or the gap that says why none can be placed.
    /// A file that is no file of the workspace puts its gap at `anchor`, the declaration.
    fn placed(
        &self,
        file: &str,
        utilities: &[&Utility],
        (target, origin): (&FileTarget, &Origin),
        anchor: &WorkspacePath,
    ) -> Found {
        let at_anchor = |reason: String| crate::answer::no_verdict(anchor.clone(), Vec::new(), reason);
        let Ok(path) = WorkspacePath::parse(file) else {
            return (
                Vec::new(),
                vec![at_anchor(format!(
                    "Tailwind read {file}, which is not a file inside the workspace"
                ))],
            );
        };
        let Ok(source) = workspace::text(self.root, &path) else {
            return (
                Vec::new(),
                vec![at_anchor(format!(
                    "Tailwind read {file}, which Code Belt cannot read as text"
                ))],
            );
        };
        let positions: Vec<usize> = utilities.iter().map(|utility| utility.position).collect();
        let offsets = tailwind::byte_offsets(&source, &positions);
        let text = Text::new(&path, &source);
        let (mut references, mut gaps) = (Vec::new(), Vec::new());
        for utility in utilities {
            match place(&text, &offsets, utility) {
                Ok(from) => references.push(FormatReference { from, to: target.clone(), origin: origin.clone() }),
                Err(reason) => gaps.push(crate::answer::no_verdict(path.clone(), Vec::new(), reason)),
            }
        }
        (references, gaps)
    }

    /// A gap at each class that a component builds at run time and that may be a utility of the
    /// token, and at each start of a class that a string spells for a script to complete: one that
    /// starts with a prefix is only a gap when a utility that reads the token starts that way.
    fn dynamic_class_gaps(&self, scanned: &Scanned, name: &str) -> Vec<Gap> {
        let built = self
            .links_where(is_dynamic_class)
            .filter(|(_, _, link)| scanned.may_build(name, known_start(link)))
            .map(|(text, _, link)| no_verdict(&text, link.at.start, DYNAMIC_CLASS));
        let started = self
            .spelled_starts()
            .filter(|(_, _, start)| scanned.may_build(name, start))
            .map(|(text, at, _)| no_verdict(&text, at, STRING_START));
        built.chain(started).collect()
    }

    /// Whether a stylesheet read adds candidates that the scan does not return: `@source inline()`
    /// lists them, and a legacy JavaScript configuration that `@config` loads may safelist them.
    fn adds_unscanned_candidates(&self) -> bool {
        self.ready.values().any(|file| {
            ["@source inline", "@config"]
                .iter()
                .any(|rule| file.source.contains(rule))
        })
    }

    /// Whether some class is built at run time with a start that is known.
    fn builds_prefixed_classes(&self) -> bool {
        self.links_where(is_dynamic_class)
            .any(|(_, _, link)| !known_start(link).is_empty())
            || self.spelled_starts().next().is_some()
    }

    /// Each start of a class that a string of a file read spells and that nothing in the string
    /// completes, with its byte: `"bg-" + tone`, `` `hover:text-${tone}` ``, `"bg-#{tone}"`.
    fn spelled_starts(&self) -> impl Iterator<Item = (Text<'_>, usize, &str)> {
        self.ready.iter().flat_map(|(path, file)| {
            file.document.strings.iter().flat_map(move |string| {
                let source = file.source.get(string.clone()).unwrap_or_default();
                class_starts(source).map(move |(at, start)| (Text::new(path, &file.source), string.start + at, start))
            })
        })
    }
}

/// The words of `source` that may start a class and end where a script would join the rest: a
/// letter first, `-` last, and no class character after.
fn class_starts(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let in_class = |character: char| character.is_alphanumeric() || matches!(character, '-' | '_' | ':' | '!' | '[' | ']');
    source
        .split(move |character: char| !in_class(character))
        .filter(|word| word.ends_with('-') && word.starts_with(char::is_alphabetic))
        .map(move |word| (word.as_ptr().addr() - source.as_ptr().addr(), word))
}

const fn is_dynamic_class(destination: &Destination) -> bool {
    matches!(
        destination,
        Destination::DynamicStyleName(StyleName::Class, _)
    )
}

/// The text that every name a run-time class may build starts with, or empty.
fn known_start(link: &Link) -> &str {
    match &link.target {
        Destination::DynamicStyleName(_, prefix) => prefix,
        _ => "",
    }
}

impl Declared<'_> {
    fn gap(&self, reason: &str) -> Gap {
        no_verdict(&Text::new(self.path, &self.file.source), self.at, reason)
    }
}

/// The span of a utility where the scanner counted it, checked against the text it names.
fn place(text: &Text<'_>, offsets: &BTreeMap<usize, usize>, utility: &Utility) -> Result<code_contract::Span, String> {
    let start = *offsets.get(&utility.position).ok_or_else(|| {
        format!(
            "Tailwind placed {} at a position the file does not have",
            utility.candidate
        )
    })?;
    let end = start + utility.candidate.len();
    if text.source.get(start..end) != Some(utility.candidate.as_str()) {
        return Err(format!(
            "Tailwind placed {} where the file reads something else",
            utility.candidate
        ));
    }
    text.span(start, end)
}

/// Whether a stylesheet imports Tailwind: `@import "tailwindcss"` or one of its parts.
fn imports_tailwind(source: &str) -> bool {
    source
        .lines()
        .map(str::trim_start)
        .any(|line| line.starts_with("@import") && (line.contains("\"tailwindcss") || line.contains("'tailwindcss")))
}

/// Adds each of `more` that `found` does not hold yet.
fn push_new<T: PartialEq>(found: &mut Vec<T>, more: Vec<T>) {
    for item in more {
        if !found.contains(&item) {
            found.push(item);
        }
    }
}
