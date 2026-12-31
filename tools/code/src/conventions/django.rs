//! What Django reads from a name, which no language server knows.
//!
//! Django loads a template tag library by the name of its module, and only from a package named
//! `templatetags` of an installed app. No server reads a template, so a move that takes a library
//! away names each place that loads it.
//! <https://docs.djangoproject.com/en/stable/howto/custom-template-tags/>
//!
//! Django takes an app's label from the last part of its package where its `AppConfig` sets no
//! `label`. Migrations, relations and table names use that label, so a move that renames such an
//! app is named before anything is written.
//! <https://docs.djangoproject.com/en/stable/ref/applications/#django.apps.AppConfig.label>

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{ChangeGap, Position, Refusal, WorkspacePath};

use crate::change::Moves;
use crate::syntax::python::{Class, top_classes};

/// The text of each file of the workspace that could load a library.
type Texts = BTreeMap<WorkspacePath, String>;

/// The places that load a tag library that `moves` take away. The workspace is read only when
/// they take one.
pub(crate) fn lost_tag_libraries(root: &Path, moves: &Moves) -> Result<Vec<ChangeGap>, Refusal> {
    if taken(moves).is_empty() {
        return Ok(Vec::new());
    }
    let (texts, _) = crate::workspace::texts_of(root, None, |_| true)?;
    Ok(loading(moves, &texts))
}

/// The gap of a move of `folder` to `to` that renames a Django app with no label of its own. An
/// app inside the folder keeps the last part of its own package, so it is not named.
pub(crate) fn renamed_app(folder: &WorkspacePath, to: &WorkspacePath, texts: &Texts) -> Option<ChangeGap> {
    let old = last_part(folder);
    if old == last_part(to) {
        return None;
    }
    let (file, at, holds) = unlabelled(folder, texts)?;
    let reason = format!(
        "Django takes the label of this app from the name of its folder, `{old}`, because {holds}; \
         its migrations, relations and table names still use `{old}` after the move, and \
         `label = \"{old}\"` in its AppConfig keeps them"
    );
    Some(ChangeGap::Search { gap: crate::answer::no_verdict(file, vec![at], reason) })
}

fn last_part(folder: &WorkspacePath) -> &str {
    folder
        .as_str()
        .rsplit_once('/')
        .map_or(folder.as_str(), |(_, name)| name)
}

/// Where the app that `folder` is says that its label comes from the folder's name, and what says
/// so: its `AppConfig` class that sets no label, or, with no `AppConfig`, its migrations. `None`
/// for a folder that is no app, or whose `AppConfig` sets a label.
fn unlabelled(folder: &WorkspacePath, texts: &Texts) -> Option<(WorkspacePath, Position, &'static str)> {
    let apps = WorkspacePath::parse(&format!("{folder}/apps.py")).ok()?;
    let configs = texts.get(&apps).map(|text| (text, app_configs(text)));
    match configs {
        Some((text, configs)) if !configs.is_empty() => {
            let class = configs
                .iter()
                .find(|class| !class.assigns.iter().any(|name| name == "label"))?;
            let at = crate::pattern::position_of(text, class.name_at);
            Some((apps, at, "this AppConfig sets no `label`"))
        }
        _ => {
            let (package, start) = migrations(folder, texts)?;
            Some((
                package,
                start,
                "it has migrations in `migrations` and no AppConfig",
            ))
        }
    }
}

/// The classes of an `apps.py` of Django that configure an app.
fn app_configs(text: &str) -> Vec<Class> {
    let classes = text.contains("django").then(|| top_classes(text)).flatten();
    classes
        .unwrap_or_default()
        .into_iter()
        .filter(|class| class.bases.iter().any(|base| base.ends_with("Config")))
        .collect()
}

/// The `migrations` package of `folder` that holds a migration of Django, and its start.
fn migrations(folder: &WorkspacePath, texts: &Texts) -> Option<(WorkspacePath, Position)> {
    let inside = format!("{folder}/migrations/");
    let package = WorkspacePath::parse(&format!("{inside}__init__.py")).ok()?;
    let django = texts.iter().any(|(file, text)| {
        file.as_str()
            .strip_prefix(&inside)
            .is_some_and(|name| !name.contains('/') && text.contains("django.db"))
    });
    let start = crate::pattern::position_of("", 0);
    (django && texts.contains_key(&package)).then_some((package, start))
}

/// The name of the library that the file at `path` is.
fn library(path: &WorkspacePath) -> Option<&str> {
    let (folder, file) = path.as_str().rsplit_once('/')?;
    let name = file
        .strip_suffix(".py")
        .filter(|name| *name != "__init__")?;
    (folder == "templatetags" || folder.ends_with("/templatetags")).then_some(name)
}

fn taken(moves: &Moves) -> BTreeSet<&str> {
    moves
        .iter()
        .filter_map(|(from, to)| library(from).filter(|name| library(to) != Some(*name)))
        .collect()
}

/// A library that a file which stays also has, as a second app may, is still loaded from there.
fn loading(moves: &Moves, texts: &Texts) -> Vec<ChangeGap> {
    let staying = texts.keys().filter(|file| !moves.contains_key(file));
    let kept: BTreeSet<&str> = staying.clone().filter_map(library).collect();
    let lost: BTreeSet<&str> = taken(moves).difference(&kept).copied().collect();
    let templates = staying.filter_map(|file| Some((file, texts.get(file)?)));
    templates
        .filter(|(file, _)| {
            [".html", ".htm", ".txt", ".py"]
                .iter()
                .any(|kind| file.as_str().ends_with(kind))
        })
        .flat_map(|(file, text)| lost.iter().filter_map(move |name| gap(file, text, name)))
        .collect()
}

/// The places of one file that load the library `name`.
fn gap(file: &WorkspacePath, text: &str, name: &str) -> Option<ChangeGap> {
    let at: Vec<_> = text
        .match_indices("{%")
        .filter(|(at, _)| text.get(at + 2..).is_some_and(|tag| loads(tag, name)))
        .map(|(at, _)| crate::pattern::position_of(text, at))
        .collect();
    let reason = format!(
        "this `{{% load %}}` names the tag library `{name}`, which the move takes; Django loads a \
         library by the name of its module, only from a package named `templatetags`"
    );
    (!at.is_empty()).then(|| ChangeGap::Search { gap: crate::answer::no_verdict(file.clone(), at, reason) })
}

/// Whether the tag that starts `rest` loads the library `name`: `{% load a b %}` names each, and
/// `{% load tag from a %}` only the last word.
fn loads(rest: &str, name: &str) -> bool {
    let Some((tag, _)) = rest.split_once("%}") else {
        return false;
    };
    let mut words = tag.split_whitespace();
    if words.next() != Some("load") {
        return false;
    }
    let words: Vec<&str> = words.collect();
    match words.as_slice() {
        [.., "from", library] => *library == name,
        libraries => libraries.contains(&name),
    }
}

#[cfg(test)]
mod tests {
    use code_contract::{ChangeGap, Gap, WorkspacePath};

    use super::{Moves, Texts, loading, renamed_app, taken};

    fn path(text: &str) -> WorkspacePath {
        WorkspacePath::parse(text).expect("a path inside the workspace")
    }

    fn moves(pairs: &[(&str, &str)]) -> Moves {
        pairs
            .iter()
            .map(|(from, to)| (path(from), path(to)))
            .collect()
    }

    /// The file and the lines of each gap.
    fn places(moves: &Moves, files: &[(&str, &str)]) -> Vec<(String, Vec<u32>)> {
        let texts: Texts = files
            .iter()
            .map(|(file, text)| (path(file), (*text).to_owned()))
            .collect();
        loading(moves, &texts)
            .into_iter()
            .map(|gap| match gap {
                ChangeGap::Search { gap: Gap::NoVerdict { file, at, .. } } => (
                    file.to_string(),
                    at.iter().map(|at| at.line.get()).collect(),
                ),
                other => panic!("another gap: {other}"),
            })
            .collect()
    }

    #[test]
    fn a_library_that_a_move_takes_away_is_named_at_each_place_that_loads_it() {
        let moved = moves(&[("app/templatetags/account.py", "app/tags/account.py")]);
        let template = "{% load i18n account %}\n{% load user_display from account %}\n\
                        {% load account from i18n %}\n{%load account%}\n";
        let files = [
            ("app/templates/a.html", template),
            (
                "app/templates/b.html",
                "{% load i18n %}\n{% url 'account' %}\n",
            ),
            ("app/templatetags/account.py", "# {% load account %}\n"),
            ("docs/a.rst", "{% load account %}\n"),
        ];
        assert_eq!(
            places(&moved, &files),
            vec![("app/templates/a.html".to_owned(), vec![1, 2, 4])]
        );
    }

    #[test]
    fn a_library_that_keeps_its_name_or_has_a_second_owner_is_not_taken_away() {
        for to in ["other/templatetags/account.py", "templatetags/account.py"] {
            assert!(
                taken(&moves(&[("app/templatetags/account.py", to)])).is_empty(),
                "{to}"
            );
        }
        assert!(
            taken(&moves(&[(
                "app/templatetags/__init__.py",
                "app/tags/__init__.py"
            )]))
            .is_empty()
        );
        assert_eq!(
            taken(&moves(&[(
                "app/templatetags/a.py",
                "app/templatetags/b.py"
            )]))
            .len(),
            1
        );
        let moved = moves(&[("app/templatetags/account.py", "app/tags/account.py")]);
        let files = [
            ("t.html", "{% load account %}\n"),
            ("other/templatetags/account.py", ""),
        ];
        assert_eq!(places(&moved, &files), Vec::new());
    }

    const CONFIG: &str = "from django.apps import AppConfig\n\n\nclass MfaConfig(AppConfig):\n    name = \"shop.mfa\"\n";
    const MIGRATION: &str = "from django.db import migrations\n";

    /// The file and the line that the gap of renaming `shop/mfa` names, if there is one.
    fn renamed(to: &str, files: &[(&str, &str)]) -> Option<(String, u32)> {
        let texts: Texts = files
            .iter()
            .map(|(file, text)| (path(file), (*text).to_owned()))
            .collect();
        renamed_app(&path("shop/mfa"), &path(to), &texts).map(|gap| match gap {
            ChangeGap::Search { gap: Gap::NoVerdict { file, at, reason, .. } } => {
                assert!(reason.contains("`label = \"mfa\"`"), "{reason}");
                (file.to_string(), at.first().map_or(0, |at| at.line.get()))
            }
            other => panic!("another gap: {other}"),
        })
    }

    #[test]
    fn renaming_an_app_without_a_label_of_its_own_names_its_config_or_else_its_migrations() {
        let configured = [
            ("shop/mfa/apps.py", CONFIG),
            ("shop/mfa/migrations/0001.py", MIGRATION),
        ];
        assert_eq!(
            renamed("shop/otp", &configured),
            Some(("shop/mfa/apps.py".to_owned(), 4))
        );
        let migrated = [
            ("shop/mfa/migrations/__init__.py", ""),
            ("shop/mfa/migrations/0001.py", MIGRATION),
        ];
        assert_eq!(
            renamed("shop/otp", &migrated),
            Some(("shop/mfa/migrations/__init__.py".to_owned(), 1))
        );
        // A move that keeps the folder's name keeps the label.
        assert_eq!(renamed("other/mfa", &configured), None);
    }

    #[test]
    fn an_app_that_sets_its_label_and_a_folder_that_is_no_app_get_no_gap() {
        let labelled = format!("{CONFIG}    label = \"mfa\"\n");
        let migrations = ("shop/mfa/migrations/__init__.py", "");
        let kept = [
            ("shop/mfa/apps.py", labelled.as_str()),
            migrations,
            ("shop/mfa/migrations/0001.py", MIGRATION),
        ];
        assert_eq!(renamed("shop/otp", &kept), None);
        let other_tools = [
            (
                "shop/mfa/apps.py",
                "class MfaConfig(BaseConfig):\n    pass\n",
            ),
            migrations,
            (
                "shop/mfa/migrations/env.py",
                "from alembic import context\n",
            ),
        ];
        assert_eq!(renamed("shop/otp", &other_tools), None);
    }

    #[test]
    fn an_app_nested_in_the_moved_folder_keeps_its_own_name_and_gets_no_gap() {
        let nested = [
            ("shop/mfa/totp/apps.py", CONFIG),
            ("shop/mfa/totp/migrations/__init__.py", ""),
            ("shop/mfa/totp/migrations/0001.py", MIGRATION),
        ];
        assert_eq!(renamed("shop/otp", &nested), None);
    }
}
