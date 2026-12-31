use code_contract::WorkspacePath;

use super::edited_every_spelling;

fn page() -> WorkspacePath {
    WorkspacePath::parse("src/page.astro").expect("a workspace path")
}

const PAGE: &str =
    "---\nimport { slug } from \"./slug\";\n---\n<ul title=\"slug\">{tags.map(tag => <li>{slug(tag)}</li>)}</ul>\n";

#[test]
fn a_spelling_in_a_string_needs_no_edit() {
    // The import and the call are code; the module specifier and the attribute are strings.
    assert!(edited_every_spelling(&page(), PAGE, "slug", 2));
}

#[test]
fn a_spelling_that_no_edit_reaches_leaves_the_file_unaccounted_for() {
    assert!(!edited_every_spelling(&page(), PAGE, "slug", 1));
}

#[test]
fn a_longer_name_is_not_a_spelling_of_the_name() {
    assert!(edited_every_spelling(
        &page(),
        "const a = slugs + slug_x;\n",
        "slug",
        0
    ));
}

#[test]
fn a_quote_in_prose_hides_a_spelling_but_never_adds_a_gap() {
    assert!(edited_every_spelling(
        &page(),
        "<p>don't {{ slug(1) }}</p>\n",
        "slug",
        1
    ));
}

#[test]
fn a_spelling_in_a_style_needs_no_edit() {
    let styled = "<p>{slug(1)}</p>\n<style>.s { transform: slug(1px); }</style>\n";
    assert!(edited_every_spelling(&page(), styled, "slug", 1));
}
