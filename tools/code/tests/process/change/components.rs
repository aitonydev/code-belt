//! A rename of a TypeScript function whose uses are in a page that no TypeScript compiler reads, on
//! a page of the pinned component server. The page is read as the plugin of its framework reads it,
//! so a rename edits its template, and a page that the server cannot account for in full stays
//! named as unread. These tests need the pinned bundle in `CODE_BELT_COMPONENTS_DIR`.

use serde_json::Value;

use super::{call, edits};
use crate::asking::{list, text};

const SLUG: (&str, &str) = (
    "src/slug.ts",
    "export const slug = (text: string): string => text.trim();\n",
);

/// The page holds the name in its script, in an attribute and in a child expression of its template.
const PAGE: &str = "---\nimport { slug } from \"./slug\";\nconst tags = [\"a\"];\n---\n<ul>\n  {tags.map(tag => <li title={slug(tag)}>{slug(tag)}</li>)}\n</ul>\n";

/// The same page with a client script, which the plugin does not map into the generated code.
const PAGE_WITH_SCRIPT: &str = "---\nimport { slug } from \"./slug\";\nconst tags = [\"a\"];\n---\n<ul>\n  {tags.map(tag => <li title={slug(tag)}>{slug(tag)}</li>)}\n</ul>\n<script>\n  import { slug } from \"./slug\";\n  slug(\"x\");\n</script>\n";

fn plan(page: &str) -> (Option<i32>, Value) {
    let root = crate::keys::workspace(&[SLUG, ("src/page.astro", page)], true);
    let state = tempfile::tempdir().expect("a state folder");
    let output = call(
        root.path(),
        state.path(),
        &["change", "rename", "src/slug.ts#slug", "slugify", "--json"],
        None,
        &[],
    );
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).expect("one line of JSON"),
    )
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_rename_edits_the_uses_in_the_template_of_an_astro_page() {
    let (code, answer) = plan(PAGE);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(
        edits(&answer["value"]["plan"]["edits"]),
        [
            "src/page.astro:2:10-14=slugify",
            "src/page.astro:6:31-35=slugify",
            "src/page.astro:6:43-47=slugify",
            "src/slug.ts:1:14-18=slugify",
        ]
    );
    assert_eq!(answer["kind"], "answered", "{answer}");
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_page_with_a_spelling_that_no_edit_reaches_stays_named_as_unread() {
    let (code, answer) = plan(PAGE_WITH_SCRIPT);
    assert_eq!(code, Some(2), "{answer}");
    let gaps = list(&answer["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{answer}");
    assert_eq!(text(&gaps[0]["gap"]["kind"]), "unread_language", "{answer}");
    assert_eq!(text(&gaps[0]["gap"]["file"]), "src/page.astro", "{answer}");
}

fn moved(page: &str) -> (Option<i32>, Value) {
    let root = crate::keys::workspace(&[SLUG, ("src/page.astro", page)], true);
    let state = tempfile::tempdir().expect("a state folder");
    let arguments = ["change", "move", "src/slug.ts", "src/lib/slug.ts", "--json"];
    let output = call(root.path(), state.path(), &arguments, None, &[]);
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).expect("one line of JSON"),
    )
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_move_repairs_the_import_of_an_astro_page() {
    let (code, answer) = moved(PAGE);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(
        edits(&answer["value"]["plan"]["edits"]),
        ["src/page.astro:2:23-29=./lib/slug"]
    );
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_move_leaves_a_page_that_only_spells_the_name_unedited_and_read() {
    let page = "---\nconst slug = \"unrelated\";\n---\n<p>{slug}</p>\n";
    let (code, answer) = moved(page);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert!(
        list(&answer["value"]["plan"]["edits"]).is_empty(),
        "{answer}"
    );
}
