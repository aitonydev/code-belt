//! Where a custom property, a class, an id or a keyframes name is used: in the stylesheets, and in
//! the markup, code and component templates that name classes. Nothing owns this join across
//! files, so Code Belt makes it.

use std::collections::BTreeSet;

use code_contract::{FileTarget, FormatReference, Gap};

use crate::Ending;
use crate::shown::Text;
use crate::syntax::formats::{Destination, Kind, Link, StyleName};

use super::catalog::{Catalog, File};
use super::matching::names;
use super::resolve::{Unresolved, declared_target};

/// The name that a target of a stylesheet asks about: a custom property, or a class, an id or
/// keyframes of the kind it says.
pub(super) fn named(target: &FileTarget) -> Option<(Option<StyleName>, &str)> {
    match target {
        FileTarget::CssCustomProperty { name, .. } => Some((None, name)),
        FileTarget::CssClass { name, .. } => Some((Some(StyleName::Class), name)),
        FileTarget::CssId { name, .. } => Some((Some(StyleName::Id), name)),
        FileTarget::CssKeyframes { name, .. } => Some((Some(StyleName::Keyframes), name)),
        _ => None,
    }
}

/// The class, id or keyframes name that a target asks about.
pub(super) fn style_target(target: &FileTarget) -> Option<(StyleName, &str)> {
    named(target).and_then(|(kind, name)| kind.map(|kind| (kind, name)))
}

/// The spelling that a region left unread must hold to matter to a question about `target`.
pub(super) fn wanted(target: &FileTarget) -> Option<String> {
    named(target).map(|(_, name)| name.to_owned())
}

const DYNAMIC: &str = "a class or id is built at run time here, and it may be this one";
const SPELLED: &str = "this name is spelled in a string that Code Belt does not read as a use of it";
const STARTED: &str = "a string spells the start of this name, and a script may build the rest of it at run time";

impl Catalog<'_> {
    /// The uses of the name of `target` in every file read, and the places where a use may hide.
    /// A use names the name, not a file: every declaration of a name in a cascade is one target.
    pub(super) fn style_incoming(
        &self,
        target: &FileTarget,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<FormatReference>, Vec<Gap>), Ending> {
        let mut found = (Vec::new(), Vec::new());
        for (path, file) in &self.ready {
            Ending::check_stop(stop)?;
            let text = Text::new(path, &file.source);
            let (uses, gaps) = uses_in(&text, file, target);
            found.0.extend(uses);
            found.1.extend(gaps);
        }
        if let FileTarget::CssCustomProperty { name, .. } = target {
            let (uses, gaps) = match self.theme_uses(name, target, stop)? {
                Some(read) => read,
                None => (self.in_class_words(target), Vec::new()),
            };
            found.0.extend(uses);
            found.1.extend(gaps);
        }
        found.1.extend(self.generated_family(target));
        found.1.extend(self.module_readers(target));
        Ok(found)
    }

    /// What a link to a name of a stylesheet resolves to: every target that declares a custom
    /// property, as the cascade may apply any of them, or the one that declares a class, an id or
    /// keyframes, when a file declares it.
    pub(super) fn style_declarations(&self, destination: &Destination) -> Result<Vec<FileTarget>, Unresolved> {
        let (kind, name, custom) = match destination {
            Destination::CustomProperty(name) => (Kind::CustomProperty, name, true),
            Destination::StyleName(kind, name) => (kind.declared(), name, false),
            _ => {
                return Err(
                    "a class or id is built at run time here, so it names no one declaration"
                        .to_owned()
                        .into(),
                );
            }
        };
        let targets = self.declared_targets(kind, name);
        match (targets.len(), custom) {
            (0, true) => Err("no file that Code Belt reads declares this custom property"
                .to_owned()
                .into()),
            (_, true) | (0 | 1, false) => Ok(targets),
            _ => Err("more than one stylesheet declares this name"
                .to_owned()
                .into()),
        }
    }

    /// The target of each file that declares the name, once.
    fn declared_targets(&self, kind: Kind, raw: &str) -> Vec<FileTarget> {
        let mut targets: Vec<FileTarget> = Vec::new();
        let declared = self.ready.iter().flat_map(|(path, file)| {
            file.document
                .declarations()
                .into_iter()
                .filter(|(_, item)| item.kind == kind && item.name == raw)
                .filter_map(move |(_, item)| declared_target(path, item))
        });
        for target in declared {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        targets
    }
}

const MODULE: &str = "a file that imports this CSS module spells this class, which it reads from the module's object";
const GENERATED: &str = "names that start like this one are declared, and nothing that Code Belt reads uses any of them: a library or a script may generate or read them at run time";

/// The fewest names that share a prefix and make a family that something else may generate.
const FAMILY: usize = 3;

impl Catalog<'_> {
    /// The uses of a custom property inside the words of class attributes, such as Tailwind's
    /// `shadow-[var(--x)]` and `w-(--x)`. A property of an `@theme` is asked of Tailwind instead.
    fn in_class_words(&self, target: &FileTarget) -> Vec<FormatReference> {
        let FileTarget::CssCustomProperty { name, .. } = target else {
            return Vec::new();
        };
        self.links_where(|destination| {
            matches!(
                destination,
                Destination::StyleName(..) | Destination::DynamicStyleName(..)
            )
        })
        .flat_map(|(text, file, link)| named_in_word(&text, file, link, target, name))
        .collect()
    }

    /// A gap at each place of a file that mentions a CSS module and spells one of its classes, as
    /// `styles.card` or `const { cardBody } = styles` does: a module's class is read from the object
    /// that its importer holds, which is no class attribute.
    fn module_readers(&self, target: &FileTarget) -> Vec<Gap> {
        let FileTarget::CssClass { file, name } = target else {
            return Vec::new();
        };
        let Some(module) = file
            .as_str()
            .rsplit('/')
            .next()
            .filter(|leaf| leaf.contains(".module."))
        else {
            return Vec::new();
        };
        let spellings = [name.clone(), camel(name)];
        self.ready
            .iter()
            .filter(|(path, held)| *path != file && held.source.contains(module))
            .flat_map(|(path, held)| {
                let text = Text::new(path, &held.source);
                spellings.iter().flat_map(move |spelled| {
                    held.source
                        .match_indices(spelled.as_str())
                        .filter(|(at, found)| standing(&held.source, *at, found.len()))
                        .map(|(at, _)| no_verdict(&text, at, MODULE))
                        .collect::<Vec<_>>()
                })
            })
            .collect()
    }

    /// Each link of the files read whose destination `keep` accepts, with its file and the text of
    /// the file.
    pub(super) fn links_where(&self, keep: fn(&Destination) -> bool) -> impl Iterator<Item = (Text<'_>, &File, &Link)> {
        self.ready.iter().flat_map(move |(path, file)| {
            file.document
                .links
                .iter()
                .filter(move |link| keep(&link.target))
                .map(move |link| (Text::new(path, &file.source), file, link))
        })
    }

    /// A gap at the declaration of a class or custom property whose family (`hljs-keyword` among
    /// `hljs-string` and the like, `--lexxy-color-ink` among `--lexxy-*`) no file that Code Belt reads
    /// uses: highlight.js puts such classes on the page at run time, and an editor's stylesheet
    /// outside the workspace reads such properties, so the name is not proven unused.
    fn generated_family(&self, target: &FileTarget) -> Option<Gap> {
        let (file, name, kind) = match target {
            FileTarget::CssClass { file, name } => (file, name, Kind::Class),
            FileTarget::CssCustomProperty { file, name } if !self.is_theme_token(name) => (file, name, Kind::CustomProperty),
            _ => return None,
        };
        let prefix = family_prefix(name)?;
        if self.declared_names(kind, &prefix).len() < FAMILY || self.family_used(kind, &prefix) {
            return None;
        }
        let held = self.ready.get(file)?;
        let at = held
            .document
            .declarations()
            .into_iter()
            .find(|(_, item)| item.kind == kind && item.name == *name)?
            .1
            .at
            .start;
        Some(no_verdict(&Text::new(file, &held.source), at, GENERATED))
    }

    /// The distinct names of `kind` that stylesheets declare under `prefix`.
    fn declared_names(&self, kind: Kind, prefix: &str) -> BTreeSet<String> {
        self.ready
            .values()
            .flat_map(|file| file.document.declarations())
            .filter(|(_, item)| item.kind == kind && item.name.starts_with(prefix))
            .map(|(_, item)| item.name.clone())
            .collect()
    }

    /// Whether any file read names something of `kind` under `prefix`, or spells the prefix in a
    /// class word (`w-(--lexxy-gap)`).
    fn family_used(&self, kind: Kind, prefix: &str) -> bool {
        self.ready.values().any(|file| {
            file.document.links.iter().any(|link| match &link.target {
                Destination::StyleName(StyleName::Class, used) => {
                    kind == Kind::Class && used.starts_with(prefix) || file.source[link.at.clone()].contains(prefix)
                }
                Destination::CustomProperty(used) => kind == Kind::CustomProperty && used.starts_with(prefix),
                _ => false,
            })
        })
    }
}

/// The places in the word of a class attribute that spell the custom property `name`.
fn named_in_word(text: &Text<'_>, file: &File, link: &Link, target: &FileTarget, name: &str) -> Vec<FormatReference> {
    let word = file.source.get(link.at.clone()).unwrap_or_default();
    word.match_indices(name)
        .filter(|(at, spelled)| standing(word, *at, spelled.len()))
        .filter_map(|(at, spelled)| {
            let start = link.at.start + at;
            let from = text.span(start, start + spelled.len()).ok()?;
            Some(FormatReference { from, to: target.clone(), origin: link.format.meaning_origin() })
        })
        .collect()
}

/// `card-body` as a CSS module's importer spells it: `cardBody`.
fn camel(name: &str) -> String {
    let mut spelled = String::with_capacity(name.len());
    let mut upper = false;
    for character in name.chars() {
        match character {
            '-' | '_' => upper = true,
            _ if upper => {
                spelled.extend(character.to_uppercase());
                upper = false;
            }
            _ => spelled.push(character),
        }
    }
    spelled
}

/// The first part of a name up to its first separator, with the separator: `hljs-` of
/// `hljs-keyword`, `--lexxy-` of `--lexxy-color-ink`.
fn family_prefix(name: &str) -> Option<String> {
    let dashes = name.len() - name.trim_start_matches('-').len();
    let (first, _) = name[dashes..].split_once('-')?;
    Some(format!("{}{first}-", &name[..dashes]))
}

/// The uses of the name of `target` in one file, and the gaps where a use may hide in it.
fn uses_in(text: &Text<'_>, file: &File, target: &FileTarget) -> (Vec<FormatReference>, Vec<Gap>) {
    let (mut uses, mut gaps) = (Vec::new(), Vec::new());
    for link in file
        .document
        .links
        .iter()
        .filter(|link| names(text.file, &link.target, target))
    {
        match use_of(text, link, target) {
            Ok(reference) => uses.push(reference),
            Err(gap) => gaps.push(gap),
        }
    }
    gaps.extend(spelled_in_strings(text, file, target));
    (uses, gaps)
}

fn use_of(text: &Text<'_>, link: &Link, target: &FileTarget) -> Result<FormatReference, Gap> {
    let gap = |reason: String| no_verdict(text, link.at.start, &reason);
    if matches!(link.target, Destination::DynamicStyleName(..)) {
        return Err(gap(DYNAMIC.to_owned()));
    }
    let from = text.span(link.at.start, link.at.end).map_err(gap)?;
    Ok(FormatReference { from, to: target.clone(), origin: link.format.meaning_origin() })
}

/// A gap with no verdict at byte `at` of the file that `text` reads.
pub(super) fn no_verdict(text: &Text<'_>, at: usize, reason: &str) -> Gap {
    crate::answer::no_verdict(
        text.file.clone(),
        text.position(at).ok().into_iter().collect(),
        reason.to_owned(),
    )
}

/// The places in strings of a code or component file that spell the name of `target`, or the start
/// of it that a script may complete at run time (`"is-" + state` builds `is-open`), and that no link
/// accounts for.
fn spelled_in_strings(text: &Text<'_>, file: &File, target: &FileTarget) -> Vec<Gap> {
    let Some((_, name)) = named(target) else {
        return Vec::new();
    };
    let starts = name_starts(name);
    file.document
        .strings
        .iter()
        .flat_map(|string| {
            let source = file.source.get(string.clone()).unwrap_or_default();
            let whole = source
                .match_indices(name)
                .filter(|(at, spelled)| standing(source, *at, spelled.len()))
                .map(|(at, _)| (string.start + at, SPELLED));
            let started = starts.iter().flat_map(move |start| {
                source
                    .match_indices(start.as_str())
                    .filter(|(at, spelled)| standing(source, *at, spelled.len()))
                    .map(|(at, _)| (string.start + at, STARTED))
            });
            whole.chain(started).collect::<Vec<_>>()
        })
        .map(|(at, reason)| no_verdict(text, at, reason))
        .collect()
}

/// The starts of a name that end at a separator: `is-open-now` starts `is-` and `is-open-`.
fn name_starts(name: &str) -> Vec<String> {
    let dashes = name.len() - name.trim_start_matches('-').len();
    name.char_indices()
        .filter(|(at, separator)| *at > dashes && matches!(separator, '-' | '_'))
        .map(|(at, separator)| name[..at + separator.len_utf8()].to_owned())
        .filter(|start| start != name)
        .collect()
}

/// Whether the text at `at` stands alone: no letter, digit, `-` or `_` touches it in front, and
/// behind it no letter or digit does, nor `-` or `_`. A start of a name that ends at a separator
/// is not whole: the rest is built elsewhere, so the text after it must not already go on as a word
/// (`align--middle` is no start of `align-self-start`).
fn standing(source: &str, at: usize, length: usize) -> bool {
    let word = |character: char| character.is_alphanumeric() || matches!(character, '-' | '_');
    let before = source.get(..at).and_then(|head| head.chars().next_back());
    let after = source
        .get(at + length..)
        .and_then(|tail| tail.chars().next());
    !before.is_some_and(word) && !after.is_some_and(word)
}
