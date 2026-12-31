//! What `show` does with a folder and its index. The files of a folder rank by role, then by the
//! number of declarations, then by path. A continuation resumes after the file that was cut. A
//! file deleted from the folder leaves the index, and an index refreshed by edits holds the rows of
//! a rebuild.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{Gap, ShowAnswer, WorkspacePath};

use super::fixture::{answered, budgeted, canonical, code, delete, request, workspace, write};
use crate::index::{Reader, database_for};

fn reader(home: &Path, root: &Path) -> Reader {
    Reader::open(
        &database_for(home, root),
        root.to_str().expect("a UTF-8 folder"),
    )
    .expect("the index opens")
    .expect("the index exists")
}

#[test]
fn a_folder_indexes_all_supported_outlines_and_names_missing_evidence() {
    let workspace = workspace(&[
        ("src/build.py", "def build():\n    return 1\n"),
        ("src/deploy.sh", "deploy() { printf ready; }\n"),
        (
            "src/state.rs",
            "pub struct State<'a> { pub name: &'a str }\n",
        ),
        ("src/settings.json", "{\"endpoint\":1}\n"),
        ("src/query.sql", "CREATE TABLE t (id INTEGER);\n"),
        ("src/panel.vue", "<template>Hello</template>\n"),
    ]);
    let root = canonical(&workspace);
    let home = tempfile::tempdir().expect("a home");
    let outcome = code(&root, home.path()).show(&request("src"));
    let Outcome::Incomplete { value: ShowAnswer::Folder { entries, .. }, coverage } = outcome else {
        panic!("expected a folder with named gaps");
    };
    assert_eq!(coverage.population(), 5);
    let gaps = coverage.gaps();
    assert_eq!(gaps.len(), 2, "{gaps:?}");
    assert!(
        gaps.iter()
            .any(|gap| matches!(gap, Gap::UnreadLanguage { file, .. } if file.as_str() == "src/panel.vue"))
    );
    assert!(
        gaps.iter()
            .any(|gap| matches!(gap, Gap::UnknownSqlDialect { file, .. } if file.as_str() == "src/query.sql"))
    );
    let mut stored = reader(home.path(), &root);
    for (path, name) in [
        ("src/build.py", "build"),
        ("src/deploy.sh", "deploy"),
        ("src/state.rs", "State"),
        ("src/settings.json", "endpoint"),
    ] {
        let file = WorkspacePath::parse(path).expect("a path");
        let result = entries
            .iter()
            .find(|entry| entry.file == file)
            .expect("folder entry");
        let row = stored
            .file(&file)
            .expect("read from reopened index")
            .expect("indexed file");
        let declarations = row.outline.expect("parsed outline").declarations;
        assert_eq!(result.declarations, declarations);
        assert_eq!(
            declarations
                .iter()
                .map(|item| item.name.to_string())
                .collect::<Vec<_>>(),
            [name]
        );
    }
}

#[test]
fn a_folder_ranks_its_files_and_a_continuation_resumes_after_the_file_that_was_cut() {
    let folder = workspace(&[
        ("src/a.ts", "export const one = 1;\n"),
        (
            "src/b.ts",
            "export const two = 2;\nexport const three = 3;\n",
        ),
        ("src/c.test.ts", "export const four = 4;\n"),
    ]);
    let home = tempfile::tempdir().expect("a home");
    let session = code(&canonical(&folder), home.path());
    let mut next = Some(budgeted("src"));
    let mut order: Vec<String> = Vec::new();
    while let Some(page) = next.take() {
        assert!(order.len() < 3, "a continuation must progress: {order:?}");
        let ShowAnswer::Folder { entries, next: rest, .. } = answered(session.show(&page)) else {
            panic!("a folder answer was expected");
        };
        assert_eq!(
            entries.len(),
            1,
            "a budget of one character gives one file a page"
        );
        order.push(entries[0].file.as_str().to_owned());
        next = rest.map(|rest| {
            assert!(
                rest.request.continuation.is_some(),
                "a saved cursor needs its snapshot"
            );
            rest.request
        });
    }
    assert_eq!(order, ["src/b.ts", "src/a.ts", "src/c.test.ts"]);
}

#[test]
fn a_file_deleted_from_a_folder_leaves_the_index_at_the_next_refresh() {
    let folder = workspace(&[
        ("src/a.ts", "export const one = 1;\n"),
        ("src/b.ts", "export const two = 2;\n"),
    ]);
    let root = canonical(&folder);
    let home = tempfile::tempdir().expect("a home");
    answered(code(&root, home.path()).show(&request("src")));
    delete(&root, "src/a.ts");
    answered(code(&root, home.path()).show(&request("src")));

    let mut stored = reader(home.path(), &root);
    let deleted = WorkspacePath::parse("src/a.ts").expect("a path");
    let kept = WorkspacePath::parse("src/b.ts").expect("a path");
    assert!(stored.file(&deleted).expect("a read").is_none());
    assert!(stored.file(&kept).expect("a read").is_some());
}

#[test]
fn an_index_refreshed_by_edits_holds_the_rows_of_a_rebuild() {
    let folder = workspace(&[
        ("src/a.ts", "export const one = 1;\n"),
        ("src/b.ts", "export const two = 2;\n"),
        ("src/c.ts", "export const three = 3;\n"),
    ]);
    let root = canonical(&folder);
    let incremental = tempfile::tempdir().expect("a home");
    let rebuilt = tempfile::tempdir().expect("a home");
    answered(code(&root, incremental.path()).show(&request("src")));

    // An edit, a deletion and an addition under the folder, then the refresh of the folder.
    write(&root, "src/a.ts", "export const one = 11;\n");
    delete(&root, "src/c.ts");

    write(&root, "src/d.ts", "export const four = 4;\n");
    answered(code(&root, incremental.path()).show(&request("src")));
    answered(code(&root, rebuilt.path()).show(&request("src")));

    let kept = reader(incremental.path(), &root).dump().expect("the rows");
    let fresh = reader(rebuilt.path(), &root).dump().expect("the rows");
    assert_eq!(kept, fresh);
    assert_eq!(kept.lines().count(), 3, "{kept}");
}
