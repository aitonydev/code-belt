use std::path::Path;

use super::may_spell;

fn spells(path: &str, text: &str) -> bool {
    may_spell(Path::new(path), text, ["finalizeIssue"].into_iter())
}

#[test]
fn a_file_that_never_spells_the_name_cannot_refer_to_it() {
    assert!(!spells(
        "docs/guide.mdx",
        "# Errors\n\nUse `z.string()` &amp; friends ✅\n"
    ));
    assert!(!spells(
        "views/page.hbs",
        "{{finalizeIssues}} {{#each issue}}\n"
    ));
    assert!(!spells("views/page.ejs", "<%= myfinalizeIssue %>\n"));
}

#[test]
fn a_file_that_spells_the_name_literally_or_by_escape_stays_a_candidate() {
    assert!(spells(
        "docs/guide.mdx",
        "import { finalizeIssue } from 'zod/v4/core'\n"
    ));
    assert!(spells("views/page.ejs", "<%= util.finalizeIssue(x) %>\n"));
    assert!(spells("docs/guide.mdx", "{util['\\u0066inalizeIssue']}\n"));
    assert!(spells("docs/guide.mdx", "{util['\\u{66}inalizeIssue']}\n"));
    assert!(spells(
        "views/page.hbs",
        "&#102;inalizeIssue and &#x66;inalizeIssue\n"
    ));
}

#[test]
fn a_shell_script_keeps_its_own_rule() {
    assert!(!spells("scripts/build.sh", "# finalizeIssue\necho done\n"));
    assert!(spells("scripts/build.sh", "node -e 'finalizeIssue()'\n"));
}

#[test]
fn an_mdx_file_names_code_only_in_its_statements_tags_and_expressions() {
    let prose = "import Code from './code.astro';\n\nWe finalizeIssue in prose and `finalizeIssue()` in a span.\n\n```ts\nimport { finalizeIssue } from 'zod';\n```\n";
    assert!(!spells("docs/guide.mdx", prose));
    assert!(spells(
        "docs/guide.mdx",
        "import {\n  finalizeIssue,\n} from 'zod';\n"
    ));
    assert!(spells("docs/guide.mdx", "Text {finalizeIssue(1)} more.\n"));
    assert!(spells(
        "docs/guide.mdx",
        "<Code\n  file=\"src/finalizeIssue.ts\"\n/>\n"
    ));
    assert!(spells(
        "docs/guide.mdx",
        "{list.map((item) => <Row key={item}>{finalizeIssue(item)}</Row>)}\n"
    ));
}

#[test]
fn the_code_of_an_mdx_file_keeps_its_offsets() {
    let text = "Prose é finalizeIssue.\n<Tag a=\"x > y\" b={z} />\n";
    let code = super::code_of(Path::new("a.mdx"), text);
    assert_eq!(code.len(), text.len());
    assert_eq!(code.find("<Tag"), text.find("<Tag"));
    assert!(code.ends_with("<Tag a=\"x > y\" b={z} />\n"));
    assert!(!code.contains("finalizeIssue"));
}
