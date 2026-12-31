use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use code_contract::{ChangeGap, ChangeRefusal, Edit, Gap, ModuleEdgeKind, Refusal, Span, WorkspacePath};
use tempfile::TempDir;

use super::super::edit_fixtures::{at, edit};
use super::{MovePlan, preview};
use crate::Ending;

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

fn project() -> TempDir {
    let root = tempfile::tempdir().expect("a temporary project");
    let root_path = root.path();
    fs::write(root_path.join("old.ts"), "export const value = 1;\n").expect("a source file");
    fs::write(
        root_path.join("use.ts"),
        "import { value } from './old.js';\nconst same = './old.js';\nexport { value, same };\n",
    )
    .expect("an importing file");
    root
}

/// The plan of a move given the server's edits.
fn moved(root: &Path, from: &str, to: &str, edits: &[Edit]) -> Result<MovePlan, Ending> {
    preview(
        root,
        (&file(from), &file(to)),
        &|_| Ok((edits.to_vec(), BTreeSet::default())),
        &|| false,
    )
}

/// The edit that repairs the import of `use.ts`, as tsrs gives it.
fn repaired_import() -> Vec<Edit> {
    vec![edit("use.ts", (1, 24), (1, 32), "./new.js")]
}

#[test]
fn preview_keys_the_move_and_takes_the_server_edit_of_the_import_literal() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    let from = file("old.ts");
    let to = file("new.ts");
    let Ok(plan) = moved(&root, "old.ts", "new.ts", &repaired_import()) else {
        panic!("expected a move preview");
    };
    assert_eq!((&plan.from, &plan.to), (&from, &to));
    assert_eq!(plan.population, 2);
    assert_eq!(plan.edits, [edit("use.ts", (1, 24), (1, 32), "./new.js")]);
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert_eq!(
        plan.files
            .iter()
            .map(|file| file.file.as_str())
            .collect::<Vec<_>>(),
        ["old.ts", "use.ts"]
    );
    assert_eq!(text(&root, "old.ts"), "export const value = 1;\n");
    assert_eq!(
        text(&root, "use.ts"),
        "import { value } from './old.js';\nconst same = './old.js';\nexport { value, same };\n"
    );
    assert_missing(&root, "new.ts");

    write(&root, "later.ts", "export { value } from \"./old.js\";\n");
    let mut both = vec![edit("later.ts", (1, 24), (1, 32), "./new.js")];
    both.extend(repaired_import());
    let Ok(fresh) = moved(&root, "old.ts", "new.ts", &both) else {
        panic!("expected a fresh move preview");
    };
    assert_ne!(plan.snapshot, fresh.snapshot);
    assert_eq!(fresh.population, 3);
    assert!(fresh.gaps.is_empty(), "{:?}", fresh.gaps);
}

#[test]
fn an_import_through_a_path_alias_resolves_after_the_server_edit() {
    let root = tempfile::tempdir().expect("a temporary project");
    let root = root.path().canonicalize().expect("a canonical root");
    write(
        &root,
        "tsconfig.json",
        r#"{"compilerOptions":{"baseUrl":".","paths":{"@/*":["./*"]}}}"#,
    );
    write(&root, "errors.ts", "export const failure = 1;\n");
    write(
        &root,
        "use.ts",
        "import { failure } from '@/errors';\nexport { failure };\n",
    );
    let given = [edit("use.ts", (1, 26), (1, 34), "@/app-errors")];
    let Ok(plan) = moved(&root, "errors.ts", "app-errors.ts", &given) else {
        panic!("expected a move preview");
    };
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    let Ok(stale) = moved(&root, "errors.ts", "app-errors.ts", &[]) else {
        panic!("expected an incomplete preview");
    };
    assert!(
        stale
            .gaps
            .iter()
            .any(|gap| matches!(gap, ChangeGap::Search { gap } if gap.location() == Some(&file("use.ts")))),
        "{:?}",
        stale.gaps
    );
}

#[test]
fn a_broken_package_link_names_the_unresolved_consumer() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    let link = add_linked_package(&root);
    let Ok(connected) = moved(&root, "old.ts", "new.ts", &repaired_import()) else {
        panic!("expected a preview with a valid link");
    };
    assert!(connected.gaps.is_empty(), "{:?}", connected.gaps);
    unlink(&link);
    let Ok(broken) = moved(&root, "old.ts", "new.ts", &repaired_import()) else {
        panic!("expected an incomplete preview");
    };
    assert_eq!(
        broken.gaps,
        [ChangeGap::Search {
            gap: Gap::UnresolvedImport { file: file("linked.ts"), at: vec![at(1, 23)], specifier: "support".to_owned() }
        }]
    );
    assert_missing(&root, "new.ts");
}

fn add_linked_package(root: &Path) -> std::path::PathBuf {
    fs::create_dir(root.join("node_modules")).expect("dependency directory");
    fs::create_dir(root.join("support")).expect("package directory");
    fs::write(
        root.join("support/package.json"),
        r#"{"name":"support","exports":"./entry.ts"}"#,
    )
    .expect("package exports");
    fs::write(root.join("support/entry.ts"), "export const other = 2;\n").expect("dependency source");
    fs::write(root.join("linked.ts"), "export { other } from 'support';\n").expect("a package consumer");
    let link = root.join("node_modules/support");
    symlink("../support", &link).expect("a workspace package link");
    link
}

#[test]
fn a_later_editor_save_changes_the_plan_and_keeps_its_bytes_and_mode() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    let Ok(before) = moved(&root, "old.ts", "new.ts", &repaired_import()) else {
        panic!("expected a move preview");
    };
    let saved = "export const value = 2;\n";
    save_from_editor(&root, saved);
    let Ok(after) = moved(&root, "old.ts", "new.ts", &repaired_import()) else {
        panic!("expected a fresh move preview");
    };
    assert_ne!(before.snapshot, after.snapshot);
    assert_ne!(before.files, after.files);
    assert_eq!(text(&root, "old.ts"), saved);
    assert_eq!(mode(&root, "old.ts"), 0o640);
    assert_missing(&root, "new.ts");
}

#[test]
fn a_dangling_destination_link_is_a_collision() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    symlink("missing.ts", root.join("new.ts")).expect("a dangling destination");
    let result = moved(&root, "old.ts", "new.ts", &[]);
    assert!(
        matches!(result, Err(Ending::Refused(Refusal::ChangeRefused {
        why: ChangeRefusal::UnsafeTarget { file: path, reason },
    })) if path == file("new.ts") && reason == "a file is already there")
    );
    assert_link(&root, "new.ts", "missing.ts");
}

#[test]
fn preview_reports_an_unchanged_import_that_would_resolve_to_the_moved_file() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(&root, "new.js", "export const other = 9;\n");
    write(&root, "unrelated.ts", "import './new';\n");
    let plan = current_plan(&root);
    assert_eq!(
        plan.gaps,
        [ChangeGap::Search {
            gap: Gap::NoVerdict {
                missing_target: None,
                file: file("unrelated.ts"),
                at: vec![at(1, 8)],
                reason: "an import would resolve differently after the move".to_owned(),
            },
        }]
    );
    assert_eq!(text(&root, "new.js"), "export const other = 9;\n");
    assert_missing(&root, "new.ts");
}

#[test]
fn preview_keeps_an_unresolved_import_that_the_destination_would_satisfy() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(&root, "unrelated.ts", "import './new';\n");
    let plan = current_plan(&root);
    assert_eq!(
        plan.gaps,
        [ChangeGap::Search {
            gap: Gap::UnresolvedImport { file: file("unrelated.ts"), at: vec![at(1, 8)], specifier: "./new".to_owned() },
        }]
    );
    assert_missing(&root, "new.ts");
}

#[test]
fn an_import_type_resolves_after_the_server_edit_of_its_literal_contents() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(&root, "old.ts", "export type Value = number;\n");
    write(
        &root,
        "use.ts",
        "export type Value = import('./old.js').Value;\n",
    );
    let (sources, gaps) = crate::workspace::sources(&root, None).expect("the TypeScript sources");
    let Ok(live) = crate::graph::module_edges(&root, &sources, gaps, &|| false) else {
        panic!("expected a live module graph");
    };
    let [edge] = live.edges.as_slice() else {
        panic!("expected one module edge");
    };
    assert_eq!(edge.kind, ModuleEdgeKind::TypeOnly);
    assert_eq!(edge.to, file("old.ts"));
    assert_eq!(
        edge.from,
        Span::new(file("use.ts"), at(1, 28), at(1, 38)).expect("the quoted literal")
    );
    let Ok(plan) = moved(
        &root,
        "old.ts",
        "new.ts",
        &[edit("use.ts", (1, 29), (1, 37), "./new.js")],
    ) else {
        panic!("expected a move preview");
    };
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert_eq!(
        text(&root, "use.ts"),
        "export type Value = import('./old.js').Value;\n"
    );
    assert_missing(&root, "new.ts");
}

#[test]
fn an_import_that_already_failed_and_names_neither_path_does_not_hold_a_move_back() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(
        &root,
        "config.ts",
        "import './.nuxt/config.mjs';\nimport '~/types';\n",
    );
    assert_eq!(current_plan(&root).gaps, []);
    let wrong = [edit("use.ts", (1, 24), (1, 32), "./nowhere.js")];
    let plan = moved(&root, "old.ts", "new.ts", &wrong).unwrap_or_else(|_| panic!("expected an incomplete preview"));
    assert!(
        plan.gaps.iter().any(|gap| matches!(
            gap,
            ChangeGap::Search { gap: Gap::UnresolvedImport { specifier, .. } } if specifier == "./nowhere.js"
        )),
        "a wrong edit is a gap: {:?}",
        plan.gaps
    );
}

#[test]
fn a_computed_module_name_holds_a_move_back_only_where_its_file_spells_the_moved_file_or_folder() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(
        &root,
        "engine.ts",
        "export const load = (name: string) => import(name);\n",
    );
    let plan = current_plan(&root);
    assert_eq!(plan.gaps, []);
    let [Gap::UnresolvedImport { file: loader, at: places, .. }] = plan.not_followed.as_slice() else {
        panic!("the computed name is reported: {:?}", plan.not_followed);
    };
    assert_eq!(
        (loader, places.as_slice()),
        (&file("engine.ts"), [at(1, 46)].as_slice())
    );
    write(
        &root,
        "engine.ts",
        "export const load = (name = './old') => import(name);\n",
    );
    let plan = current_plan(&root);
    assert_eq!((plan.gaps.len(), plan.not_followed.len()), (1, 0));
}

#[test]
fn preview_names_an_unresolvable_import_type_at_its_literal() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    let content = "export type Value = import('./new.js').Value;\n";
    write(&root, "use.ts", content);
    let plan = moved(&root, "old.ts", "new.ts", &[]).unwrap_or_else(|_| panic!("expected an incomplete preview"));
    assert_eq!(plan.edits.as_slice(), &[]);
    assert_eq!(
        plan.gaps,
        [ChangeGap::Search {
            gap: Gap::UnresolvedImport { file: file("use.ts"), at: vec![at(1, 28)], specifier: "./new.js".to_owned() },
        }]
    );
    assert_eq!(text(&root, "use.ts"), content);
    assert_missing(&root, "new.ts");
}

fn save_from_editor(root: &Path, saved: &str) {
    write(root, "editor.tmp", saved);
    fs::set_permissions(root.join("editor.tmp"), fs::Permissions::from_mode(0o640)).expect("the editor's mode");
    fs::rename(root.join("editor.tmp"), root.join("old.ts")).expect("the editor publishes");
}

fn make_folder(root: &Path, folder: &str) {
    fs::create_dir(root.join(folder)).expect("a destination folder");
}

fn write(root: &Path, file: &str, content: &str) {
    fs::write(root.join(file), content).expect("a temporary source");
}

fn text(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).expect("a temporary source")
}

fn mode(root: &Path, file: &str) -> u32 {
    fs::metadata(root.join(file))
        .expect("a temporary source")
        .permissions()
        .mode()
        & 0o777
}

fn unlink(link: &Path) {
    fs::remove_file(link).expect("remove only the package link");
}

fn assert_link(root: &Path, file: &str, target: &str) {
    assert_eq!(
        fs::read_link(root.join(file)).expect("link remains"),
        Path::new(target)
    );
}

fn assert_missing(root: &Path, name: &str) {
    assert_eq!(
        fs::symlink_metadata(root.join(name))
            .expect_err("the file must be absent")
            .kind(),
        std::io::ErrorKind::NotFound
    );
}

fn current_plan(root: &Path) -> MovePlan {
    moved(root, "old.ts", "new.ts", &repaired_import()).unwrap_or_else(|_| panic!("expected an incomplete preview"))
}

#[test]
fn an_unread_file_is_a_gap_of_a_move_only_when_it_spells_the_moved_file() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(&root, "deploy.sh", "#!/bin/sh\nnpm run build\n");
    write(
        &root,
        "View.vue",
        "<script setup lang=\"ts\">\nimport { value } from './old';\n</script>\n",
    );
    let plan = current_plan(&root);
    assert_eq!(
        plan.gaps,
        [ChangeGap::Search { gap: Gap::UnreadLanguage { file: file("View.vue"), language: "vue".to_owned() } }]
    );
}

#[test]
fn a_move_across_folders_takes_the_given_edits_when_every_import_still_resolves() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    make_folder(&root, "sub");
    let given = vec![edit("use.ts", (1, 24), (1, 32), "./sub/new.js")];
    let Ok(plan) = moved(&root, "old.ts", "sub/new.ts", &given) else {
        panic!("expected a move preview");
    };
    assert_eq!(plan.edits, given);
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert_missing(&root, "sub/new.ts");
}

#[test]
fn an_importer_that_the_given_edits_miss_gets_its_own_edit() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    make_folder(&root, "sub");
    let Ok(plan) = moved(&root, "old.ts", "sub/new.ts", &[]) else {
        panic!("expected a move preview");
    };
    assert_eq!(
        plan.edits,
        [edit("use.ts", (1, 24), (1, 32), "./sub/new.js")]
    );
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
}

#[test]
fn a_move_into_a_folder_that_does_not_exist_is_planned_and_writes_nothing() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    let given = [edit("use.ts", (1, 24), (1, 32), "./sub/new.js")];
    let Ok(plan) = moved(&root, "old.ts", "sub/new.ts", &given) else {
        panic!("expected a move preview");
    };
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert!(!root.join("sub").exists());
    assert_eq!(text(&root, "old.ts"), "export const value = 1;\n");
}

#[test]
fn an_unresolved_import_of_an_outside_package_does_not_hold_a_move_and_one_of_a_workspace_package_does() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(
        &root,
        "cache.ts",
        "import 'metro-cache';\nimport '@turbo/gen/x';\nimport 'node:fs';\n",
    );
    assert!(
        current_plan(&root).gaps.is_empty(),
        "{:?}",
        current_plan(&root).gaps
    );
    make_folder(&root, "db");
    write(
        &root,
        "db/package.json",
        r#"{"name":"@acme/db","exports":"./entry.ts"}"#,
    );
    write(
        &root,
        "schema.ts",
        "import '@acme/db/schema';\nimport '@/alias/old';\n",
    );
    assert_eq!(
        current_plan(&root).gaps,
        [
            ChangeGap::Search {
                gap: Gap::UnresolvedImport {
                    file: file("schema.ts"),
                    at: vec![at(1, 8)],
                    specifier: "@acme/db/schema".to_owned()
                }
            },
            ChangeGap::Search {
                gap: Gap::UnresolvedImport { file: file("schema.ts"), at: vec![at(2, 8)], specifier: "@/alias/old".to_owned() }
            },
        ]
    );
}

#[test]
fn a_server_edit_in_a_generated_file_that_the_scan_ignores_is_planned() {
    let root = project();
    let root = root.path().canonicalize().expect("a canonical root");
    make_folder(&root, ".git");
    make_folder(&root, ".nuxt");
    write(&root, ".gitignore", ".nuxt\n");
    write(
        &root,
        ".nuxt/imports.d.ts",
        "export { value } from '../old.js';\n",
    );
    let mut given = repaired_import();
    given.insert(0, edit(".nuxt/imports.d.ts", (1, 24), (1, 33), "../new.js"));
    let Ok(plan) = moved(&root, "old.ts", "new.ts", &given) else {
        panic!("a server edit in an ignored generated file refused the move");
    };
    assert_eq!(plan.edits, given);
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert!(
        plan.files
            .iter()
            .any(|planned| planned.file.as_str() == ".nuxt/imports.d.ts")
    );
}

/// A stylesheet imported by relative paths from two folders and named by its workspace path in a
/// JSON configuration.
fn stylesheet_project() -> TempDir {
    let root = tempfile::tempdir().expect("a temporary project");
    for folder in ["app", "src", "theme"] {
        make_folder(root.path(), folder);
    }
    write(root.path(), "app/styles.css", "body { color: red; }\n");
    write(root.path(), "app/page.ts", "import './styles.css';\n");
    write(root.path(), "src/other.ts", "import '../app/styles.css';\n");
    write(
        root.path(),
        "components.json",
        "{ \"css\": \"app/styles.css\" }\n",
    );
    root
}

#[test]
fn a_moved_stylesheet_has_each_path_that_resolves_to_it_written_again() {
    let root = stylesheet_project();
    let root = root.path().canonicalize().expect("a canonical root");
    let Ok(plan) = moved(&root, "app/styles.css", "theme/main.css", &[]) else {
        panic!("expected a move preview");
    };
    assert!(plan.gaps.is_empty(), "{:?}", plan.gaps);
    assert_eq!(
        plan.edits,
        [
            edit("app/page.ts", (1, 9), (1, 21), "../theme/main.css"),
            edit("components.json", (1, 11), (1, 25), "theme/main.css"),
            edit("src/other.ts", (1, 9), (1, 26), "../theme/main.css"),
        ]
    );
}

#[test]
fn a_moved_stylesheet_named_through_an_alias_or_naming_a_relative_path_is_a_gap() {
    let root = stylesheet_project();
    let root = root.path().canonicalize().expect("a canonical root");
    write(&root, "app/alias.ts", "import '@/app/styles.css';\n");
    write(&root, "app/styles.css", "@import \"./base.css\";\n");
    let Ok(plan) = moved(&root, "app/styles.css", "theme/main.css", &[]) else {
        panic!("expected a move preview");
    };
    let gap = |file_name: &str, column, reason: &str| ChangeGap::Search {
        gap: Gap::NoVerdict { missing_target: None, file: file(file_name), at: vec![at(1, column)], reason: reason.to_owned() },
    };
    let mut gaps = plan.gaps;
    gaps.sort_by_key(|gap| format!("{gap:?}"));
    assert_eq!(
        gaps,
        [
            gap(
                "app/alias.ts",
                9,
                "\"@/app/styles.css\" may name the moved stylesheet through a path that Code Belt does not resolve"
            ),
            gap(
                "app/styles.css",
                9,
                "the moved stylesheet names a relative path that the move does not write again"
            ),
        ]
    );
}
