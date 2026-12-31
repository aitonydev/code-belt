use std::collections::BTreeSet;
use std::fs;

use code_contract::{ChangeGap, WorkspacePath};

use super::checks;

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

fn workspace(programs: &[&str]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    fs::create_dir_all(root.path().join("node_modules/.bin")).expect("a bin folder");
    for program in programs {
        fs::write(root.path().join("node_modules/.bin").join(program), "").expect("a checker");
    }
    root
}

#[test]
fn an_installed_astro_checker_runs_once_and_vue_tsc_runs_for_each_project() {
    let root = workspace(&["astro", "vue-tsc"]);
    let bin = root.path().join("node_modules/.bin");
    let (commands, gaps) = checks(
        root.path(),
        &[file("tsconfig.json"), file("tsconfig.app.json")],
        &BTreeSet::new(),
    );
    let astro = bin.join("astro").display().to_string();
    let vue = bin.join("vue-tsc").display().to_string();
    assert_eq!(
        commands,
        [
            vec![astro.as_str(), "check"],
            vec![
                vue.as_str(),
                "-p",
                "./tsconfig.json",
                "--noEmit",
                "--pretty",
                "false"
            ],
            vec![
                vue.as_str(),
                "-p",
                "./tsconfig.app.json",
                "--noEmit",
                "--pretty",
                "false"
            ],
        ]
    );
    assert_eq!(gaps, Vec::<ChangeGap>::new());
}

#[test]
fn an_edited_component_file_with_no_checker_names_its_gap() {
    let root = workspace(&[]);
    let (astro, vue, mdx, ts) = (
        file("src/a.astro"),
        file("src/B.vue"),
        file("docs/c.mdx"),
        file("src/d.ts"),
    );
    let edited = BTreeSet::from([&astro, &vue, &mdx, &ts]);
    let (commands, gaps) = checks(root.path(), &[file("tsconfig.json")], &edited);
    assert_eq!(commands, Vec::<Vec<String>>::new());
    let wanted: Vec<_> = gaps
        .iter()
        .map(|gap| match gap {
            ChangeGap::CheckerFallback { wanted, used, .. } if used == "tsrs" => wanted.as_str(),
            other => panic!("an unexpected gap: {other:?}"),
        })
        .collect();
    assert_eq!(wanted, ["astro", "vue-tsc", "an MDX checker"]);
}

#[test]
fn a_change_of_only_typescript_with_no_checker_adds_nothing() {
    let root = workspace(&[]);
    let ts = file("src/d.ts");
    let (commands, gaps) = checks(
        root.path(),
        &[file("tsconfig.json")],
        &BTreeSet::from([&ts]),
    );
    assert_eq!(commands, Vec::<Vec<String>>::new());
    assert_eq!(gaps, Vec::<ChangeGap>::new());
}
