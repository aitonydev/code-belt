//! A shared file can resolve against a different project when another file opens.

use crate::clock::Monotonic;
use crate::provider::{LOAD_BOUND, Language, Provider};
use crate::workspace::occurrence_at;
use code_contract::WorkspacePath;

const SHARED: &str = "import { x } from 'alias';\nexport const y = x;\n";
const MAIN: &str = "import { y } from '../shared'; export const z = y;\n";
const PROJECT: &str = r#"{
    "compilerOptions": {
        "paths": {"alias": ["./impl.ts"]},
        "moduleResolution": "bundler",
        "module": "preserve"
    },
    "files": ["./main.ts", "../shared.ts"]
}"#;

#[test]
fn opening_another_project_can_change_a_definition_in_unchanged_typescript() {
    let root = tempfile::tempdir().expect("workspace");
    for project in ["a", "b"] {
        let dir = root.path().join(project);
        std::fs::create_dir(&dir).expect("project");
        std::fs::write(dir.join("tsconfig.json"), PROJECT).expect("configuration");
        std::fs::write(dir.join("main.ts"), MAIN).expect("entry point");
        std::fs::write(
            dir.join("impl.ts"),
            format!("export const x = '{project}';"),
        )
        .expect("definition");
    }
    std::fs::write(root.path().join("shared.ts"), SHARED).expect("shared source");
    let mut provider = Provider::start(
        root.path(),
        Language::TypeScript.profile(),
        LOAD_BOUND,
        &|| false,
        &Monotonic,
    )
    .unwrap_or_else(|_| panic!("tsrs starts"));
    let shared = WorkspacePath::parse("shared.ts").expect("shared path");
    let start = SHARED.rfind('x').expect("use");
    let at = occurrence_at(SHARED, start, start + 1).expect("use of x");
    let definition = |server: &mut Provider| {
        let found = server
            .definitions(&shared, &at, &|| false)
            .expect("definition");
        assert_eq!(found.len(), 1);
        found[0]
            .0
            .clone()
            .expect("the definition is in the workspace")
    };
    let open = |server: &mut Provider, path, text| {
        let file = WorkspacePath::parse(path).expect("file");
        assert!(server.open(&file, text, &|| false).is_ok());
    };
    open(&mut provider, "b/main.ts", MAIN);
    open(&mut provider, "shared.ts", SHARED);
    assert!(
        provider
            .definitions_ahead(&[(&shared, &at)], &|| false)
            .is_ok()
    );
    assert_eq!(definition(&mut provider).as_str(), "b/impl.ts");
    open(&mut provider, "shared.ts", SHARED);
    assert!(provider.defined.contains_key(&(shared.clone(), at.place())));
    open(&mut provider, "a/main.ts", MAIN);
    assert_eq!(definition(&mut provider).as_str(), "a/impl.ts");
}

const PROJECTS: [(&str, &str); 6] = [
    ("app/src/a.ts", "export const value = 1;\n"),
    (
        "app/src/names.ts",
        "export { value as renamed } from './a';\n",
    ),
    (
        "app/src/use.ts",
        "import { value } from './a';\nvalue.toFixed();\n",
    ),
    // The config governs this folder and leaves it out.
    (
        "app/scripts/left_out.ts",
        "import { value } from '../src/a';\nvalue.toFixed();\n",
    ),
    // It reaches the target only by another name.
    (
        "app/scripts/renamed.ts",
        "import { renamed } from '../src/names';\nrenamed.toFixed();\n",
    ),
    (
        "tools/loose.ts",
        "import { value } from '../app/src/a';\nvalue.toFixed();\n",
    ),
];

fn tsrs(root: &std::path::Path) -> Provider {
    Provider::start(
        root,
        Language::TypeScript.profile(),
        LOAD_BOUND,
        &|| false,
        &Monotonic,
    )
    .unwrap_or_else(|_| panic!("tsrs starts"))
}

type Record = std::collections::BTreeMap<WorkspacePath, Vec<crate::answer::Examined>>;

/// What tsrs says of each place that spells `name`, declared in `file`, and the server that said it.
fn examined(root: &std::path::Path, file: &str, name: &str) -> (Provider, Record) {
    let target = WorkspacePath::parse(file).expect("target");
    let (scan, _) = crate::workspace::scan(root, name, None, Language::TypeScript).expect("scan");
    let mut provider = tsrs(root);
    let question = crate::provider::Question {
        target_file: &target,
        name,
        declarations: &scan.candidates[&target].occurrences,
        candidates: &scan.candidates,
        projection: crate::provider::Projection::References,
        view: None,
        stop: &|| false,
    };
    let record = provider
        .ask(
            question,
            &mut crate::Phases::host(),
            &mut crate::provider::Evidence::default(),
        )
        .unwrap_or_else(|_| panic!("references"));
    (provider, record.examined)
}

/// tsrs takes 20 ms to be given a file: 37 s for those that spell a common name of VS Code, which it
/// lists in 7 from the disk. Only the files that it does not find by itself are worth that.
#[test]
fn a_question_gives_tsrs_only_the_files_that_no_project_shows_it() {
    use crate::matching_process::write;

    let root = tempfile::tempdir().expect("workspace");
    let root = root.path();
    write(root, "app/tsconfig.json", r#"{ "include": ["src"] }"#);
    for (file, text) in PROJECTS {
        write(root, file, text);
    }
    let (provider, examined) = examined(root, "app/src/a.ts", "value");
    let mut opened: Vec<_> = provider.opened.keys().map(WorkspacePath::as_str).collect();
    opened.sort_unstable();
    assert_eq!(
        opened,
        [
            "app/scripts/left_out.ts",
            "app/scripts/renamed.ts",
            "app/src/a.ts",
            "tools/loose.ts"
        ]
    );
    for file in [
        "app/src/use.ts",
        "app/scripts/left_out.ts",
        "tools/loose.ts",
    ] {
        let sites = &examined[&WorkspacePath::parse(file).expect("file")];
        let is_known = |site: &crate::answer::Examined| match &site.said {
            crate::answer::Said::Listed => true,
            crate::answer::Said::Defined(found) => !found.is_empty(),
            _ => false,
        };
        assert!(sites.len() == 2 && sites.iter().all(is_known), "{file}");
    }
}

/// A server that is lost at the last request takes back nothing that it said before.
#[cfg(target_os = "linux")]
#[test]
fn a_server_that_ends_before_it_names_the_implementations_leaves_a_gap() {
    use crate::matching_process::write;
    use crate::provider::{Projection, Question};
    use ait_process::ChildCommand;
    use code_contract::Gap;

    let root = tempfile::tempdir().expect("workspace");
    let root = root.path();
    write(root, "tsconfig.json", "{}");
    write(root, "shape.ts", "export interface Shape {}\n");
    let target = WorkspacePath::parse("shape.ts").expect("target");
    let (scan, _) = crate::workspace::scan(root, "Shape", None, Language::TypeScript).expect("scan");
    let mut provider = tsrs(root);
    provider.session = crate::session::Session::of_child(ChildCommand {
        program: "/bin/true".into(),
        args: Vec::new(),
        cwd: root.to_path_buf(),
        environment: std::collections::BTreeMap::new(),
    })
    .expect("a server that ends");
    let question = Question {
        target_file: &target,
        name: "Shape",
        declarations: &scan.candidates[&target].occurrences,
        candidates: &scan.candidates,
        projection: Projection::References,
        view: None,
        stop: &|| false,
    };
    let (found, gaps) = provider
        .implementations_in(&question, &mut std::collections::BTreeMap::new())
        .unwrap_or_else(|_| panic!("the references stay"));
    assert_eq!(found, Vec::new());
    assert!(matches!(&gaps[..], [Gap::NoVerdict { file, at, .. }] if *file == target && at.len() == 1));
}

/// For a file that is not open tsrs names the origin of the alias, `greet`, as if `salute` had no use.
#[test]
fn a_use_of_an_exported_alias_in_another_project_or_outside_its_config_is_listed() {
    use crate::matching_process::write;

    const USE: &str = "import { salute } from '../a/src/index';\nsalute();\n";
    let root = tempfile::tempdir().expect("workspace");
    let root = root.path();
    let uses = ["a/left_out.ts", "b/one.ts", "b/two.ts"];
    for (file, text) in [
        ("a/tsconfig.json", r#"{ "include": ["src"] }"#),
        ("a/src/named.ts", "export function greet() {}\n"),
        (
            "a/src/index.ts",
            "export { greet as salute } from './named';\n",
        ),
        ("b/tsconfig.json", "{}"),
    ]
    .into_iter()
    .chain(uses.map(|file| (file, USE)))
    {
        write(root, file, text);
    }
    let (_, examined) = examined(root, "a/src/index.ts", "salute");
    for file in uses.map(|file| WorkspacePath::parse(file).expect("file")) {
        let sites = &examined[&file];
        assert!(
            sites.len() == 2
                && sites
                    .iter()
                    .all(|site| matches!(site.said, crate::answer::Said::Listed)),
            "{file}"
        );
    }
}
