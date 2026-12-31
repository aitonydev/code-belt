//! A template of HTML that names a function: Django, Jinja, Angular and Go templates call code from
//! expressions that no provider reads, so `refs` of the function is incomplete and names the
//! template. A page of plain HTML that only mentions the name adds no gap.

use serde_json::Value;

use crate::asking::{code, list, text};
use crate::keys::workspace;

const FILES: [(&str, &str); 4] = [
    (
        "src/view.ts",
        "export function formatTitle(title: string): string {\n  return title.trim();\n}\n",
    ),
    (
        "src/main.ts",
        "import { formatTitle } from './view';\nexport const title = formatTitle(' a ');\n",
    ),
    (
        "templates/page.html",
        "<h1>{{ formatTitle(page.title) }}</h1>\n",
    ),
    (
        "docs/plain.html",
        "<p>Call formatTitle to tidy a title.</p>\n",
    ),
];

fn refs() -> Value {
    let root = workspace(&FILES, true);
    let output = code(root.path(), &["refs", "src/view.ts#formatTitle", "--json"]);
    serde_json::from_slice(&output.stdout).expect("one line of JSON")
}

#[test]
fn a_template_that_names_a_function_leaves_its_references_open_and_plain_html_does_not() {
    let answer = refs();
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let unread: Vec<(&str, &str)> = list(&answer["coverage"]["gaps"])
        .iter()
        .filter(|gap| text(&gap["kind"]) == "unread_language")
        .map(|gap| (text(&gap["file"]), text(&gap["language"])))
        .collect();
    assert_eq!(unread, [("templates/page.html", "html")], "{answer}");
}

#[test]
fn a_component_that_spells_the_name_only_in_its_styles_adds_no_gap() {
    let unread = unread_files(
        &[
            (
                "src/motion.ts",
                "export function translate(text: string): string {\n  return text;\n}\n",
            ),
            (
                "src/main.ts",
                "import { translate } from './motion';\nexport const title = translate('a');\n",
            ),
            (
                "src/Star.astro",
                "<div class=\"star\">★</div>\n<style>\n  .star { transform: translate(-50%, 0); }\n</style>\n",
            ),
            (
                "src/Title.astro",
                "---\nimport { translate } from './motion';\n---\n<h1>{translate('a')}</h1>\n<style>.t { transform: translate(1px); }</style>\n",
            ),
        ],
        "src/motion.ts#translate",
    );
    assert_eq!(unread, ["src/Title.astro"]);
}

#[test]
fn an_mdx_page_names_a_function_only_through_its_imports_tags_and_expressions() {
    let unread = unread_files(
        &[
            (
                "src/i18n.ts",
                "export function translate(key: string): string {\n  return key;\n}\n",
            ),
            (
                "src/main.ts",
                "import { translate } from './i18n';\nexport const title = translate('a');\n",
            ),
            (
                "docs/sample.mdx",
                "# Sample\n\nCall translate to read a key, or `translate('a')`.\n\n```tsx\nimport { translate } from '@/i18n';\n```\n",
            ),
            (
                "docs/live.mdx",
                "import { translate } from '../src/i18n';\n\n# {translate('title')}\n",
            ),
        ],
        "src/i18n.ts#translate",
    );
    assert_eq!(unread, ["docs/live.mdx"]);
}

/// The files that the references of `symbol` in a workspace of `files` leave unread.
fn unread_files(files: &[(&str, &str)], symbol: &str) -> Vec<String> {
    let root = workspace(files, true);
    let output = code(root.path(), &["refs", symbol, "--json"]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    list(&answer["coverage"]["gaps"])
        .iter()
        .filter(|gap| text(&gap["kind"]) == "unread_language")
        .map(|gap| text(&gap["file"]).to_owned())
        .collect()
}
