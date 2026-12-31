//! The utilities of a Tailwind v4 project through the built executable. The project's own Tailwind
//! is a stand-in (`tests/fixtures/tailwind-stub`), so these cases hold what Code Belt does with its
//! answer; the real Tailwind is run on real projects.

use super::stylesheets::{answer as ask, reasons, sites};

const NODE: &str = include_str!("../fixtures/tailwind-stub/node.js");
const OXIDE: &str = include_str!("../fixtures/tailwind-stub/oxide.js");

const APP_CSS: &str = "@import \"tailwindcss\";\n@theme {\n  --color-brand: red;\n  --color-unused: blue;\n  --color-gap: green;\n  --shadow-soft: 0 0 3px red;\n}\n";
/// An accented letter and an emoji come before the utilities, so a UTF-16 position is not a byte.
const PAGE: &str = "<p class=\"é🎨 bg-brand\">hover text-brand/50 end</p>\n";

fn project(installed: bool, extra: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a project");
    let write = |name: &str, content: &str| {
        let path = root.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, content).expect("a file");
    };
    write("package.json", "{\"name\":\"app\"}\n");
    write("app.css", APP_CSS);
    write("page.html", PAGE);
    if installed {
        write(
            "node_modules/tailwindcss/package.json",
            "{\"name\":\"tailwindcss\",\"version\":\"4.1.7\"}\n",
        );
        write(
            "node_modules/@tailwindcss/node/package.json",
            "{\"name\":\"@tailwindcss/node\",\"main\":\"index.js\"}\n",
        );
        write("node_modules/@tailwindcss/node/index.js", NODE);
        write(
            "node_modules/@tailwindcss/oxide/package.json",
            "{\"name\":\"@tailwindcss/oxide\",\"main\":\"index.js\"}\n",
        );
        write("node_modules/@tailwindcss/oxide/index.js", OXIDE);
    }
    for (name, content) in extra {
        write(name, content);
    }
    root
}

#[test]
fn the_utilities_that_read_a_theme_token_are_its_uses_at_their_own_columns() {
    let root = project(true, &[]);
    let found = ask(root.path(), &["refs", "app.css#--color-brand", "--json"], 0);
    assert_eq!(found["kind"], "answered", "{found}");
    // Columns count characters, and an emoji is one: `<p class="é🎨 ` is 13 characters, so
    // bg-brand starts at column 14; `bg-brand">hover ` is 16 more, so text-brand/50 starts at 30.
    assert_eq!(sites(&found), ["page.html:1:14", "page.html:1:30"]);
}

#[test]
fn a_used_theme_token_cannot_be_deleted_and_an_unused_one_can() {
    let root = project(true, &[]);
    let used = ask(
        root.path(),
        &["can-delete", "app.css#--color-brand", "--json"],
        1,
    );
    assert_eq!(used["kind"], "answered", "{used}");
    assert_eq!(sites(&used).len(), 2, "{used}");
    let unused = ask(
        root.path(),
        &["can-delete", "app.css#--color-unused", "--json"],
        0,
    );
    assert_eq!(unused["kind"], "answered", "{unused}");
    assert!(sites(&unused).is_empty(), "{unused}");
}

fn asked_of_unused(view: &str, token: &str, status: i32) -> serde_json::Value {
    let root = project(true, &[("view.tsx", view)]);
    ask(
        root.path(),
        &["can-delete", &format!("app.css#{token}"), "--json"],
        status,
    )
}

#[test]
fn a_class_built_from_a_start_that_no_utility_of_the_token_has_is_no_gap() {
    let is_open = "export const a = (x: string) => <i className={`is-${x}`} />\n";
    let found = asked_of_unused(is_open, "--color-unused", 0);
    assert_eq!(found["kind"], "answered", "{found}");
    let variant = "export const a = (x: string) => <i className={`hover:md:is-${x} w-1 ${`z-${x}`}`} />\n";
    let found = asked_of_unused(variant, "--color-unused", 0);
    assert_eq!(found["kind"], "answered", "{found}");
}

fn asked_of_script(file: &str, script: &str, status: i32) -> serde_json::Value {
    let root = project(true, &[(file, script)]);
    ask(
        root.path(),
        &["can-delete", "app.css#--color-unused", "--json"],
        status,
    )
}

#[test]
fn a_script_string_that_starts_no_utility_of_the_token_is_no_gap() {
    for (file, script) in [
        ("state.js", "export const state = (x) => \"is-\" + x\n"),
        ("aria.rb", "def aria(x) = \"data-#{x}\" if x - 1\n"),
    ] {
        let found = asked_of_script(file, script, 0);
        assert_eq!(found["kind"], "answered", "{file}: {found}");
    }
}

#[test]
fn a_project_without_its_tailwind_installed_is_incomplete_and_says_what_to_install() {
    let root = project(false, &[]);
    let found = ask(
        root.path(),
        &["can-delete", "app.css#--color-unused", "--json"],
        2,
    );
    assert_eq!(found["kind"], "incomplete", "{found}");
    assert!(
        reasons(&found)
            .iter()
            .any(|reason| reason.contains("tailwindcss cannot be found") && reason.contains("install")),
        "{found}"
    );
}

#[test]
fn tailwind_v3_is_named_as_not_read() {
    let root = project(
        true,
        &[(
            "node_modules/tailwindcss/package.json",
            "{\"name\":\"tailwindcss\",\"version\":\"3.4.17\"}\n",
        )],
    );
    let found = ask(root.path(), &["refs", "app.css#--color-brand", "--json"], 2);
    assert!(
        reasons(&found)
            .iter()
            .any(|reason| reason.contains("Tailwind 3.4.17") && reason.contains("v3 is not read")),
        "{found}"
    );
}

#[test]
fn a_stylesheet_that_tailwind_cannot_load_is_incomplete_with_tailwinds_own_words() {
    let broken = "module.exports = { async __unstable__loadDesignSystem() { throw new Error('bad @theme block') } }\n";
    let root = project(true, &[("node_modules/@tailwindcss/node/index.js", broken)]);
    let found = ask(root.path(), &["refs", "app.css#--color-brand", "--json"], 2);
    assert!(
        reasons(&found)
            .iter()
            .any(|reason| reason.contains("Tailwind could not read app.css") && reason.contains("bad @theme block")),
        "{found}"
    );
}

#[test]
fn a_theme_value_that_tailwind_reads_without_leaving_a_var_is_still_a_use() {
    let root = project(true, &[("shadow.html", "<p class=\"shadow-soft\">x</p>\n")]);
    let found = ask(
        root.path(),
        &["can-delete", "app.css#--shadow-soft", "--json"],
        1,
    );
    assert_eq!(sites(&found), ["shadow.html:1:11"], "{found}");
}

#[test]
fn a_token_that_only_names_another_variable_is_used_by_the_utility_that_collapses_it() {
    let root = project(
        true,
        &[
            (
                "alias.css",
                "@import \"tailwindcss\";\n@theme inline {\n  --color-alias: var(--base);\n}\n",
            ),
            ("alias.html", "<p class=\"bg-alias\">x</p>\n"),
        ],
    );
    let found = ask(
        root.path(),
        &["can-delete", "alias.css#--color-alias", "--json"],
        1,
    );
    assert_eq!(sites(&found), ["alias.html:1:11"], "{found}");
}

#[test]
fn a_utility_applied_in_a_stylesheet_is_a_use_of_its_theme_token() {
    let root = project(
        true,
        &[(
            "part.css",
            ".z { @apply bg-brand text-brand; }\n.y { @apply !bg-gap; }\n",
        )],
    );
    let brand = ask(root.path(), &["refs", "app.css#--color-brand", "--json"], 0);
    assert_eq!(
        sites(&brand),
        [
            "page.html:1:14",
            "page.html:1:30",
            "part.css:1:13",
            "part.css:1:22"
        ],
        "{brand}"
    );
    let gap = ask(
        root.path(),
        &["can-delete", "app.css#--color-gap", "--json"],
        1,
    );
    assert_eq!(sites(&gap), ["part.css:2:14"], "{gap}");
}

#[test]
fn every_stylesheet_that_imports_tailwind_and_reaches_a_token_is_asked_for_its_uses() {
    let app = "@import \"tailwindcss\";\n@import \"../shared/theme.css\";\n";
    let root = project(
        true,
        &[
            ("shared/theme.css", "@theme {\n  --color-shared: red;\n}\n"),
            ("a/package.json", "{\"name\":\"a\"}\n"),
            ("a/app.css", app),
            ("a/page.html", "<p class=\"bg-shared\">x</p>\n"),
            ("b/package.json", "{\"name\":\"b\"}\n"),
            ("b/app.css", app),
            ("b/page.html", "<p class=\"text-shared\">x</p>\n"),
        ],
    );
    let found = ask(
        root.path(),
        &["can-delete", "shared/theme.css#--color-shared", "--json"],
        1,
    );
    assert_eq!(
        sites(&found),
        ["a/page.html:1:11", "b/page.html:1:11"],
        "{found}"
    );
}

#[test]
fn a_class_built_at_run_time_reads_no_token_that_no_scanned_utility_reads() {
    let view = "export const a = (x: string) => <i className={`bg-${x} ${x}`} />\n";
    let found = asked_of_unused(view, "--color-unused", 0);
    assert_eq!(found["kind"], "answered", "{found}");
}

#[test]
fn an_inline_source_keeps_a_class_built_from_a_start_of_the_token_a_gap() {
    let listed = format!("{APP_CSS}@source inline(\"bg-unused\");\n");
    for built in ["bg-${x}", "hover:bg-${x}", "!text-u${x}", "bg-[${x}]"] {
        let view = format!("export const a = (x: string) => <i className={{`{built}`}} />\n");
        let root = project(true, &[("view.tsx", &view), ("app.css", &listed)]);
        let found = ask(
            root.path(),
            &["can-delete", "app.css#--color-unused", "--json"],
            2,
        );
        assert!(
            reasons(&found)
                .iter()
                .any(|reason| reason.contains("built at run time")),
            "{built}: {found}"
        );
    }
}

#[test]
fn a_legacy_configuration_keeps_a_class_with_no_known_start_a_gap() {
    let configured = format!("{APP_CSS}@config \"./tailwind.config.js\";\n");
    for built in ["${x}", "hover:${x}"] {
        let view = format!("export const a = (x: string) => <i className={{`{built}`}} />\n");
        let root = project(true, &[("view.tsx", &view), ("app.css", &configured)]);
        let found = ask(
            root.path(),
            &["can-delete", "app.css#--color-unused", "--json"],
            2,
        );
        assert_eq!(found["kind"], "incomplete", "{built}: {found}");
    }
}

#[test]
fn a_class_built_at_run_time_beside_a_scanned_utility_of_the_token_is_a_gap() {
    let view = "export const a = (x: string) => <i className={`text-${x} bg-unused`} />\n";
    let found = asked_of_unused(view, "--color-unused", 2);
    assert!(
        reasons(&found)
            .iter()
            .any(|reason| reason.contains("built at run time")),
        "{found}"
    );
    assert!(!sites(&found).is_empty(), "{found}");
}

#[test]
fn a_script_string_that_starts_a_utility_of_the_token_is_no_gap_while_tailwind_writes_none() {
    for (file, script) in [
        ("tone.js", "export const tone = (x) => \"bg-\" + x\n"),
        (
            "tone.ts",
            "export const tone = (x: string) => `hover:text-${x}`\n",
        ),
        ("tone.rb", "def tone(x) = \"bg-#{x}\"\n"),
    ] {
        let found = asked_of_script(file, script, 0);
        assert_eq!(found["kind"], "answered", "{file}: {found}");
    }
}
