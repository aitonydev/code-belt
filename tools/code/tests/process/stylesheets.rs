//! Stylesheets read through the built executable: a Tailwind v4 file is read with its unknown
//! at-rules named as gaps, and its declarations are listed.

use serde_json::{Value, json};

use crate::asking::{list, text};
use crate::show_json::show_json;

const GLOBALS: &str = r#"@import "tailwindcss";
@custom-variant dark (&:is(.dark *));
@theme {
  --color-primary: hsl(var(--primary));
}
:root { --primary: 222 47% 11%; }
.dark { --primary: 210 40% 98%; }
.card { color: var(--color-primary); }
"#;

fn workspace() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a stylesheet workspace");
    std::fs::write(root.path().join("globals.css"), GLOBALS).expect("the stylesheet");
    root
}

fn names(declarations: &Value, found: &mut Vec<(String, String)>) {
    for item in list(declarations) {
        let name = list(&item["name"])
            .iter()
            .map(text)
            .collect::<Vec<_>>()
            .join(".");
        found.push((name, text(&item["declaration"]["kind"]).to_owned()));
        names(&item["members"], found);
    }
}

#[test]
fn a_tailwind_file_lists_its_tokens_and_names_the_statement_it_does_not_read() {
    let root = workspace();
    let shown = show_json(root.path(), "globals.css");
    assert_eq!(shown["kind"], "incomplete", "{shown}");
    let gaps = list(&shown["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{shown}");
    assert_eq!(gaps[0]["at"][0]["line"], 2, "{shown}");
    assert!(
        text(&gaps[0]["reason"]).contains("does not read this CSS statement"),
        "{shown}"
    );
    let mut found = Vec::new();
    names(&shown["value"]["outline"]["declarations"], &mut found);
    let found: Vec<_> = found
        .iter()
        .map(|(name, kind)| (name.as_str(), kind.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("@theme", "namespace"),
            ("@theme.--color-primary", "custom_property"),
            (":root", "selector"),
            (":root.--primary", "custom_property"),
            ("%2Edark", "selector"),
            ("%2Edark.dark", "class"),
            ("%2Edark.--primary", "custom_property"),
            ("%2Ecard", "selector"),
            ("%2Ecard.card", "class"),
        ]
    );
}

/// A workspace of files written as given.
fn files(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a stylesheet workspace");
    for (path, source) in files {
        std::fs::write(root.path().join(path), source).expect("a file of the workspace");
    }
    root
}

const APP_CSS: &str = "@import \"tailwindcss\";\n@custom-variant dark (&:is(.dark *));\n:root { --brand: blue; --spare: 1; }\n.btn { color: var(--brand); animation: spin 1s; }\n.unused { color: red; }\n#main { margin: 0; }\n@keyframes spin { to { opacity: 1; } }\n";
const THEME_CSS: &str = ".card { border-color: var(--brand); }\n";
const PAGE_HTML: &str = "<a class=\"btn card\" id=\"main\">go</a>\n";
const WIDGET_TSX: &str = "export const W = () => <p className={cn(\"btn\", on && \"extra\")} />;\nexport const css = \"background: var(--brand)\";\n";

fn project() -> tempfile::TempDir {
    files(&[
        ("app.css", APP_CSS),
        ("theme.css", THEME_CSS),
        ("page.html", PAGE_HTML),
        ("Widget.tsx", WIDGET_TSX),
    ])
}

/// One call in the folder of the workspace, so that arguments may follow `--`.
pub(super) fn answer(root: &std::path::Path, arguments: &[&str], status: i32) -> Value {
    let output = crate::asking::command()
        .args(arguments)
        .current_dir(root)
        .env("PATH", crate::asking::path_with_tsrs())
        .output()
        .expect("run Code Belt");
    assert_eq!(
        output.status.code(),
        Some(status),
        "{arguments:?}: {output:?}"
    );
    serde_json::from_slice(&output.stdout).expect("one JSON answer")
}

/// Where `needle` stands in `source`, as `file:line:column`, counted from the text itself.
fn at(file: &str, source: &str, needle: &str) -> String {
    let offset = source.find(needle).expect("the needle is in the source");
    let line = source[..offset].matches('\n').count() + 1;
    let column = source[..offset]
        .rsplit('\n')
        .next()
        .map_or(0, |head| head.chars().count())
        + 1;
    format!("{file}:{line}:{column}")
}

pub(super) fn sites(value: &Value) -> Vec<String> {
    list(&value["value"]["formatReferences"])
        .iter()
        .map(|reference| {
            let from = &reference["from"];
            format!(
                "{}:{}:{}",
                text(&from["file"]),
                from["start"]["line"],
                from["start"]["column"]
            )
        })
        .collect()
}

pub(super) fn reasons(value: &Value) -> Vec<String> {
    list(&value["coverage"]["gaps"])
        .iter()
        .map(|gap| {
            text(
                gap.get("gap")
                    .unwrap_or(gap)
                    .get("reason")
                    .expect("a reason"),
            )
            .to_owned()
        })
        .collect()
}

#[test]
fn a_custom_property_is_used_across_stylesheets_and_spelled_in_a_string_of_code() {
    let root = project();
    let found = answer(root.path(), &["refs", "app.css#--brand", "--json"], 2);
    assert_eq!(
        sites(&found),
        [
            at("app.css", APP_CSS, "--brand);"),
            at("theme.css", THEME_CSS, "--brand")
        ],
        "{found}"
    );
    assert_eq!(
        reasons(&found),
        ["this name is spelled in a string that Code Belt does not read as a use of it"]
    );
    assert_eq!(found["value"]["target"]["kind"], "css_custom_property");
}

#[test]
fn a_class_is_used_in_markup_and_code_and_a_dynamic_class_is_a_gap() {
    let root = project();
    std::fs::write(
        root.path().join("Dynamic.tsx"),
        "export const D = ({ variant }) => <p className={variant} />;\n",
    )
    .expect("a component whose class is built at run time");
    let found = answer(root.path(), &["refs", "app.css#btn", "--json"], 2);
    assert_eq!(
        sites(&found),
        [
            at("Widget.tsx", WIDGET_TSX, "btn"),
            at("page.html", PAGE_HTML, "btn")
        ],
        "{found}"
    );
    assert_eq!(
        reasons(&found),
        ["a class or id is built at run time here, and it may be this one"]
    );
    assert_eq!(
        found["value"]["target"],
        json!({"kind": "css_class", "file": "app.css", "name": "btn"})
    );
}

#[test]
fn an_id_and_keyframes_are_used_where_markup_and_declarations_name_them() {
    let root = project();
    let id = answer(root.path(), &["refs", "app.css#main", "--json"], 0);
    assert_eq!(sites(&id), [at("page.html", PAGE_HTML, "main")], "{id}");
    let keyframes = answer(root.path(), &["refs", "app.css#spin", "--json"], 0);
    assert_eq!(
        sites(&keyframes),
        [at("app.css", APP_CSS, "spin 1s")],
        "{keyframes}"
    );
}

#[test]
fn deleting_an_unused_class_is_yes_and_a_used_one_is_no() {
    let root = project();
    let unused = answer(root.path(), &["can-delete", "app.css#unused", "--json"], 0);
    assert_eq!(sites(&unused), Vec::<String>::new(), "{unused}");
    assert_eq!(unused["kind"], "answered");
    let used = answer(root.path(), &["can-delete", "theme.css#card", "--json"], 1);
    assert_eq!(sites(&used), [at("page.html", PAGE_HTML, "card")], "{used}");
    let many = answer(
        root.path(),
        &[
            "can-delete-many",
            "app.css#unused",
            "theme.css#card",
            "--json",
        ],
        0,
    );
    let entries = list(&many["value"]["entries"]);
    assert_eq!(
        entries
            .iter()
            .map(|entry| list(&entry["outcome"]["value"]["formatReferences"]).len())
            .collect::<Vec<_>>(),
        [0, 1],
        "{many}"
    );
}

#[test]
fn a_class_that_code_builds_at_run_time_is_never_a_deletable_yes() {
    let root = project();
    std::fs::write(
        root.path().join("Dynamic.tsx"),
        "export const D = ({ size }) => <p className={`text-${size} on`} />;\n",
    )
    .expect("a prefix that no unused class starts with");
    let found = answer(root.path(), &["can-delete", "app.css#unused", "--json"], 0);
    assert_eq!(
        found["kind"], "answered",
        "a prefix that the class does not start with is no gap: {found}"
    );
    std::fs::write(
        root.path().join("Dynamic.tsx"),
        "export const D = ({ size }) => <p className={`un${size}`} />;\n",
    )
    .expect("a prefix that the class starts with");
    let found = answer(root.path(), &["can-delete", "app.css#unused", "--json"], 2);
    assert_eq!(found["kind"], "incomplete", "{found}");
}

#[test]
fn a_rename_with_a_gap_is_planned_and_never_written() {
    let root = project();
    let planned = answer(
        root.path(),
        &[
            "change",
            "rename",
            "app.css#--brand",
            "--apply",
            "--json",
            "--",
            "--accent",
        ],
        2,
    );
    assert_eq!(planned["kind"], "incomplete", "{planned}");
    assert_eq!(
        list(&planned["value"]["plan"]["edits"]).len(),
        3,
        "{planned}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("app.css")).expect("app.css"),
        APP_CSS
    );
}
#[test]
fn a_rename_writes_every_stylesheet_and_reads_them_again() {
    let root = project();
    std::fs::write(
        root.path().join("Widget.tsx"),
        "export const W = () => <p />;\n",
    )
    .expect("without the string");
    let done = answer(
        root.path(),
        &[
            "change",
            "rename",
            "app.css#--brand",
            "--apply",
            "--json",
            "--",
            "--accent",
        ],
        0,
    );
    assert_eq!(done["kind"], "answered", "{done}");
    assert_eq!(
        done["value"]["done"]["verification"]["by"], "a second reading of each edited stylesheet with tree-sitter-css",
        "{done}"
    );
    let app = std::fs::read_to_string(root.path().join("app.css")).expect("app.css");
    assert!(
        app.contains("--accent: blue") && app.contains("var(--accent)") && !app.contains("--brand"),
        "{app}"
    );
    let theme = std::fs::read_to_string(root.path().join("theme.css")).expect("theme.css");
    assert_eq!(theme, ".card { border-color: var(--accent); }\n");
}

#[test]
fn a_rename_refuses_a_name_that_is_no_property_or_is_taken() {
    let root = project();
    std::fs::write(
        root.path().join("Widget.tsx"),
        "export const W = () => <p />;\n",
    )
    .expect("without the string");
    let bad = answer(
        root.path(),
        &["change", "rename", "app.css#--brand", "accent", "--json"],
        3,
    );
    assert_eq!(bad["refusal"]["why"]["kind"], "not_a_name", "{bad}");
    let taken = answer(
        root.path(),
        &[
            "change",
            "rename",
            "app.css#--spare",
            "--json",
            "--",
            "--brand",
        ],
        3,
    );
    assert_eq!(taken["refusal"]["why"]["kind"], "name_taken", "{taken}");
    let class = answer(
        root.path(),
        &["change", "rename", "app.css#btn", "other", "--json"],
        3,
    );
    assert_eq!(
        class["refusal"]["why"]["kind"], "unsupported_writer",
        "{class}"
    );
}

#[test]
fn a_tailwind_theme_token_is_renamed_only_as_a_plan() {
    let root = files(&[(
        "app.css",
        "@theme { --color-brand: red; }\n.a { color: var(--color-brand); }\n",
    )]);
    let planned = answer(
        root.path(),
        &[
            "change",
            "rename",
            "app.css#--color-brand",
            "--apply",
            "--json",
            "--",
            "--color-accent",
        ],
        2,
    );
    assert_eq!(planned["kind"], "incomplete", "{planned}");
    assert!(
        reasons(&planned)
            .iter()
            .any(|reason| reason.contains("Tailwind @theme token")),
        "{planned}"
    );
    assert!(
        std::fs::read_to_string(root.path().join("app.css"))
            .expect("app.css")
            .contains("--color-brand")
    );
}

fn can_delete(root: &std::path::Path, target: &str, status: i32) -> Value {
    answer(root, &["can-delete", target, "--json"], status)
}

fn assert_incomplete_with(found: &Value, reason: &str) {
    assert_eq!(found["kind"], "incomplete", "{found}");
    assert!(
        reasons(found)
            .iter()
            .any(|spelled| spelled.contains(reason)),
        "{found}"
    );
}

#[test]
fn a_class_family_that_nothing_read_uses_may_be_generated_by_a_library() {
    let sheet = ".hljs-keyword { color: red; }\n.hljs-string { color: blue; }\n.hljs-comment { color: gray; }\n.lonely { color: red; }\n";
    let root = files(&[
        ("code.css", sheet),
        ("page.html", "<p class=\"lonely\">x</p>\n"),
    ]);
    let found = can_delete(root.path(), "code.css#hljs-keyword", 2);
    assert_incomplete_with(&found, "generate or read them at run time");
    let alone = can_delete(root.path(), "code.css#lonely", 1);
    assert_eq!(alone["kind"], "answered", "a used class is a no: {alone}");
    std::fs::write(
        root.path().join("page.html"),
        "<p class=\"hljs-string\">x</p>\n",
    )
    .expect("a use of the family");
    let used = can_delete(root.path(), "code.css#hljs-keyword", 0);
    assert_eq!(
        used["kind"], "answered",
        "a family that the project names is read: {used}"
    );
}

#[test]
fn a_class_spelled_in_an_erb_view_is_used_there_or_a_gap_there() {
    let view = "<div class=\"panel <%= \"shake\" if flash[:alert] %> <%= tone %>\"><p class=\"row\">x</p></div>\n";
    let root = files(&[
        (
            "app.css",
            ".panel { margin: 0 }\n.shake { animation: none }\n.row { margin: 0 }\n.spare { margin: 0 }\n",
        ),
        ("new.html.erb", view),
    ]);
    let row = can_delete(root.path(), "app.css#row", 2);
    assert_eq!(sites(&row), [at("new.html.erb", view, "row\"")], "{row}");
    let shake = can_delete(root.path(), "app.css#shake", 2);
    assert_eq!(
        sites(&shake),
        [at("new.html.erb", view, "shake\" if")],
        "{shake}"
    );
    let spare = can_delete(root.path(), "app.css#spare", 2);
    assert_incomplete_with(&spare, "built at run time");
}

#[test]
fn a_class_spelled_in_a_script_or_a_stylesheet_dialect_is_a_gap() {
    let root = files(&[
        (
            "app.css",
            ".shake { animation: none }\n:root { --brand: 1 }\n",
        ),
        ("helper.rb", "def cls = \"shake\"\n"),
        ("theme.scss", ".a { color: var(--brand) }\n"),
    ]);
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#shake", 2),
        "not read as a use",
    );
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#--brand", 2),
        "not read as a use",
    );
}

#[test]
fn an_html_style_attribute_may_use_a_custom_property() {
    let root = files(&[
        ("app.css", ":root { --brand: 1; --spare: 2; }\n"),
        ("page.html", "<div style=\"color: var(--brand)\">x</div>\n"),
    ]);
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#--brand", 2),
        "not read as a use",
    );
    let spare = can_delete(root.path(), "app.css#--spare", 0);
    assert_eq!(spare["kind"], "answered", "{spare}");
}

#[test]
fn apply_property_rules_and_tailwind_functions_are_uses() {
    let sheet = "@property --reg { syntax: \"<length>\"; inherits: false; initial-value: 0px; }\n:root { --reg: 1px; --tok: 2px; --anim: pop 1s; }\n.btn { color: red; }\n.card { @apply btn; width: --theme(--tok); animation: var(--anim); }\n@keyframes pop { to { opacity: 1 } }\n";
    let root = files(&[("app.css", sheet)]);
    assert_eq!(
        can_delete(root.path(), "app.css#btn", 1)["kind"],
        "answered"
    );
    assert_eq!(
        can_delete(root.path(), "app.css#--tok", 1)["kind"],
        "answered"
    );
    assert_eq!(
        can_delete(root.path(), "app.css#pop", 1)["kind"],
        "answered"
    );
    let renamed = answer(
        root.path(),
        &[
            "change",
            "rename",
            "app.css#--reg",
            "--apply",
            "--json",
            "--",
            "--registered",
        ],
        0,
    );
    assert_eq!(renamed["kind"], "answered", "{renamed}");
    let app = std::fs::read_to_string(root.path().join("app.css")).expect("app.css");
    assert!(
        app.starts_with("@property --registered {") && !app.contains("--reg:"),
        "{app}"
    );
}

#[test]
fn a_string_that_starts_a_class_or_a_property_name_may_build_the_rest() {
    let root = files(&[
        (
            "app.css",
            ".is-open { color: red }\n.lonely { color: red }\n:root { --brand-main: 1; }\n",
        ),
        (
            "page.js",
            "el.classList.add('is-' + state); const v = `--brand-${x}`; run(\" -- \");\n",
        ),
    ]);
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#is-open", 2),
        "spells the start of this name",
    );
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#--brand-main", 2),
        "spells the start of this name",
    );
    let lonely = can_delete(root.path(), "app.css#lonely", 0);
    assert_eq!(lonely["kind"], "answered", "{lonely}");
}

#[test]
fn a_string_that_goes_on_past_the_start_of_a_name_builds_nothing_of_it() {
    let root = files(&[
        ("app.css", ".align-self-start { align-self: start }\n"),
        (
            "page.js",
            "image(width, { class: \"align--middle\" }); const c = 'align-self-' + side;\n",
        ),
    ]);
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#align-self-start", 2),
        "spells the start of this name",
    );
    std::fs::write(
        root.path().join("page.js"),
        "image(width, { class: \"align--middle\" });\n",
    )
    .expect("the script");
    let unused = can_delete(root.path(), "app.css#align-self-start", 0);
    assert_eq!(unused["kind"], "answered", "{unused}");
}

#[test]
fn a_custom_property_inside_the_arbitrary_value_of_a_class_is_a_use() {
    let page = "<p class=\"w-(--gap) [&>div]:shadow-[var(--ring)] p-2\">x</p>\n";
    let root = files(&[
        (
            "app.css",
            ":root { --gap: 1px; --ring: 2px; --spare: 3px; }\n",
        ),
        ("page.html", page),
    ]);
    let gap = can_delete(root.path(), "app.css#--gap", 1);
    assert_eq!(sites(&gap), [at("page.html", page, "--gap")], "{gap}");
    let ring = can_delete(root.path(), "app.css#--ring", 1);
    assert_eq!(sites(&ring), [at("page.html", page, "--ring")], "{ring}");
    let spare = can_delete(root.path(), "app.css#--spare", 0);
    assert_eq!(spare["kind"], "answered", "{spare}");
}

#[test]
fn a_custom_property_family_that_nothing_read_uses_may_be_read_outside_the_workspace() {
    let sheet = ":root { --lib-ink: 1; --lib-gap: 2; --lib-size: 3; --own: 4; --own-a: 5; }\n.a { margin: var(--own-a); }\n";
    let root = files(&[("app.css", sheet)]);
    assert_incomplete_with(
        &can_delete(root.path(), "app.css#--lib-ink", 2),
        "generate or read them at run time",
    );
    let plain = can_delete(root.path(), "app.css#--own", 0);
    assert_eq!(
        plain["kind"], "answered",
        "a family of two is no family: {plain}"
    );
}

#[test]
fn a_class_of_a_css_module_is_read_from_the_object_that_its_importer_holds() {
    let root = files(&[
        (
            "x.module.css",
            ".mod { color: red }\n.card-body { color: red }\n.spare { color: red }\n.base { color: red }\n.top { composes: base; }\n",
        ),
        (
            "ui.tsx",
            "import styles from \"./x.module.css\";\nexport const a = styles.mod;\nconst { cardBody } = styles;\n",
        ),
        ("other.tsx", "export const b = 'mod spare';\n"),
    ]);
    assert_incomplete_with(
        &can_delete(root.path(), "x.module.css#mod", 2),
        "reads from the module's object",
    );
    assert_incomplete_with(
        &can_delete(root.path(), "x.module.css#card-body", 2),
        "reads from the module's object",
    );
    let composed = can_delete(root.path(), "x.module.css#base", 1);
    assert_eq!(
        composed["kind"], "answered",
        "composes is a use: {composed}"
    );
}

#[test]
fn a_class_held_by_a_constant_of_the_component_is_used_where_the_constant_is_declared() {
    let view = "const wide = \"wide\";\nexport const A = () => <p className={wide} />;\n";
    let root = files(&[
        ("app.css", ".wide { width: 100% }\n.unused { color: red }\n"),
        ("view.tsx", view),
    ]);
    let used = answer(root.path(), &["refs", "app.css#wide", "--json"], 0);
    assert_eq!(sites(&used), [at("view.tsx", view, "wide\";")], "{used}");
    let unused = can_delete(root.path(), "app.css#unused", 0);
    assert_eq!(unused["kind"], "answered", "{unused}");
}

/// The names that `unused` lists for the file, after it ends with `status`.
fn unused_names(root: &std::path::Path, file: &str, status: i32) -> Vec<String> {
    let found = answer(root, &["unused", file, "--json"], status);
    list(&found["value"]["unused"])
        .iter()
        .map(|unused| {
            list(&unused["name"])
                .iter()
                .map(|part| text(part).to_owned())
                .collect::<Vec<_>>()
                .join(".")
        })
        .collect()
}

#[test]
fn unused_lists_the_rules_of_a_stylesheet_that_nothing_uses_and_leaves_out_a_used_one() {
    let root = files(&[
        (
            "app.css",
            ".panel { margin: 0 }\n.spare { margin: 0 }\n:root { --brand: 1; --idle: 2 }\n.card { color: var(--brand) }\n",
        ),
        ("index.html", "<div class=\"panel card\"></div>\n"),
    ]);
    assert_eq!(unused_names(root.path(), "app.css", 0), ["spare", "--idle"]);
    std::fs::write(
        root.path().join("view.html.erb"),
        "<p class=\"<%= tone %>\"></p>\n",
    )
    .expect("a view");
    assert_eq!(
        unused_names(root.path(), "app.css", 2),
        ["--idle"],
        "a class built at run time may be spare, never a property"
    );
}
