//! Independent file relationships for the probe, through the real CLI and module resolver.

use serde_json::json;

use crate::asking::{code, list, text};
use crate::graph::answer;
use crate::keys::workspace;

const COUPLING: &[&str] = &["probe", "coupling", "--scope", "src", "--json"];

fn coupled_project() -> tempfile::TempDir {
    workspace(
        &[
            (
                "src/a.ts",
                "import './b';\nimport { b } from './b';\nimport './leaf';\nexport const a = () => b;",
            ),
            ("src/b.ts", "import './a';\nexport const b = 1;"),
            ("src/leaf.ts", "export const leaf = 1;"),
            ("src/island.ts", "export const island = 1;"),
            ("src/self.ts", "import './self';\nexport const self = 1;"),
            ("app/main.ts", "import '../src/a';"),
        ],
        false,
    )
}

#[test]
fn coupling_counts_distinct_neighbors_and_reports_the_mutual_cycle() {
    let project = coupled_project();
    let found = answer(project.path(), COUPLING, 0);
    assert_eq!(
        found["value"]["examined"],
        json!([
            "src/a.ts",
            "src/b.ts",
            "src/island.ts",
            "src/leaf.ts",
            "src/self.ts"
        ])
    );
    let actual: Vec<_> = list(&found["value"]["sites"])
        .iter()
        .map(|site| (text(&site["file"]), &site["class"]))
        .collect();
    assert_eq!(
        actual,
        [
            (
                "src/a.ts",
                &json!({"kind":"coupling","incoming":["app/main.ts","src/b.ts"],"outgoing":["src/b.ts","src/leaf.ts"],"cycleMembers":["src/a.ts","src/b.ts"]})
            ),
            (
                "src/b.ts",
                &json!({"kind":"coupling","incoming":["src/a.ts"],"outgoing":["src/a.ts"],"cycleMembers":["src/a.ts","src/b.ts"]})
            ),
            (
                "src/island.ts",
                &json!({"kind":"coupling","incoming":[],"outgoing":[],"cycleMembers":[]})
            ),
            (
                "src/leaf.ts",
                &json!({"kind":"coupling","incoming":["src/a.ts"],"outgoing":[],"cycleMembers":[]})
            ),
            (
                "src/self.ts",
                &json!({"kind":"coupling","incoming":[],"outgoing":[],"cycleMembers":["src/self.ts"]})
            ),
        ]
    );
}

#[test]
fn the_text_of_coupling_reports_instability_for_connected_and_isolated_modules() {
    let project = coupled_project();
    let text = code(project.path(), &["probe", "coupling", "--scope", "src"]);
    assert_eq!(text.status.code(), Some(0), "{text:?}");
    let text = String::from_utf8(text.stdout).expect("text output");
    assert_eq!(text.matches("[src/a.ts, src/b.ts]").count(), 1, "{text}");
    assert!(
        text.contains("src/b.ts  fan-in 1, fan-out 1, instability 1/2, same cycle as src/a.ts"),
        "{text}"
    );
    let only_b = code(
        project.path(),
        &["probe", "coupling", "--scope", "src/b.ts"],
    );
    assert_eq!(only_b.status.code(), Some(0));
    let one = String::from_utf8(only_b.stdout).expect("single file");
    assert!(one.contains("cycle members [src/a.ts, src/b.ts]"), "{one}");
    assert!(
        text.lines()
            .any(|line| { line == "  src/a.ts  fan-in 2, fan-out 2, instability 2/4, cycle members [src/a.ts, src/b.ts]" })
    );
    assert!(
        text.lines()
            .any(|line| { line == "  src/island.ts  fan-in 0, fan-out 0, instability undefined, cycle members []" })
    );
}

#[test]
fn coupling_preserves_the_rust_module_edge_and_its_reverse_neighbor() {
    let project = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"coupling-case\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub mod api;\n"),
            ("src/api.rs", "pub fn serve() {}\n"),
        ],
        false,
    );
    let found = answer(project.path(), COUPLING, 0);
    let sites = list(&found["value"]["sites"]);
    assert_eq!(
        sites
            .iter()
            .map(|site| text(&site["file"]))
            .collect::<Vec<_>>(),
        ["src/api.rs", "src/lib.rs"]
    );
    assert_eq!(sites[0]["class"]["incoming"], json!(["src/lib.rs"]));
    assert_eq!(sites[1]["class"]["outgoing"], json!(["src/api.rs"]));
    assert_eq!(sites[1]["class"]["cycleMembers"], json!([]));
}

#[test]
fn a_parse_gap_keeps_the_observed_edges_and_does_not_classify_the_unread_file() {
    let project = workspace(
        &[
            ("src/a.ts", "import './b';"),
            ("src/b.ts", "export const b = 1;"),
            ("src/broken.ts", "export function broken( {"),
        ],
        false,
    );
    let found = answer(project.path(), COUPLING, 2);
    let examined: Vec<&str> = list(&found["value"]["sites"])
        .iter()
        .map(|site| text(&site["file"]))
        .collect();
    assert_eq!(examined, ["src/a.ts", "src/b.ts"]);
    assert_eq!(
        found["value"]["sites"][0]["class"]["outgoing"],
        json!(["src/b.ts"])
    );
    let gap = &found["coverage"]["gaps"][0]["gap"];
    assert_eq!(gap["kind"], "unparsed_file");
    assert_eq!(gap["file"], "src/broken.ts");
}
