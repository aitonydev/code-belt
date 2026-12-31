//! The source-list boundary is the admitted workspace, including through symbolic links.

use super::gap::NOT_REGULAR;
use super::{scan, sources};
use crate::provider::Language;
use code_contract::{Gap, WorkspacePath};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
#[test]
fn a_parent_replaced_after_link_admission_cannot_redirect_the_open() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().expect("a folder");
    let root = temp.path().canonicalize().unwrap().join("workspace");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.ts"), "inside").unwrap();
    std::fs::write(temp.path().join("a.ts"), "outside").unwrap();
    symlink("src", root.join("link")).unwrap();
    let file = WorkspacePath::parse("link/a.ts").unwrap();
    let physical = super::admitted_path(&root, &file).expect("internal link");
    assert!(super::text::open_physical(&physical).is_ok());
    assert_eq!(
        super::snapshot(&root, &[&file])[&file],
        blake3::hash(b"inside")
    );
    #[cfg(not(target_vendor = "apple"))]
    assert!(super::text::open_components(&physical, rustix::fs::OFlags::RDONLY).is_ok());
    std::fs::rename(root.join("src"), root.join("old")).unwrap();
    symlink("..", root.join("src")).unwrap();
    assert!(super::text::open_physical(&physical).is_err());
    assert!(super::snapshot(&root, &[&file]).is_empty());
    #[cfg(not(target_vendor = "apple"))]
    assert!(super::text::open_components(&physical, rustix::fs::OFlags::RDONLY).is_err());
}

#[test]
fn a_file_rewritten_under_its_old_size_and_time_has_a_new_digest() {
    let temp = tempfile::tempdir().expect("a folder");
    let path = temp.path().join("a.rs");
    // A clock far ahead makes each write a settled one, so its digest is kept.
    let digest = || super::digests::digest_at(&std::fs::File::open(&path).unwrap(), 100, || Some(i64::MAX));
    std::fs::write(&path, "old").unwrap();
    let written = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(digest(), Some((blake3::hash(b"old"), 3)));
    assert_eq!(digest(), Some((blake3::hash(b"old"), 3)));

    let mut changed = written;
    // Two writes within one tick of the file system's clock share a time, so write until it moves on.
    while changed == written {
        std::fs::write(&path, "new").unwrap();
        changed = std::fs::metadata(&path).unwrap().modified().unwrap();
    }
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(written)
        .unwrap();
    assert_eq!(digest(), Some((blake3::hash(b"new"), 3)));
    assert_eq!(
        super::digests::digest_at(&std::fs::File::open(&path).unwrap(), 2, || None),
        None
    );
}

#[cfg(unix)]
#[test]
fn named_reads_follow_internal_links_but_refuse_an_escaping_parent_and_nonregular_targets() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().expect("a folder");
    let root = temp
        .path()
        .canonicalize()
        .expect("a physical root")
        .join("workspace");
    std::fs::create_dir_all(root.join("src")).expect("a source folder");
    std::fs::write(root.join("src/a.ts"), "const a = 1;").expect("an input");
    std::fs::write(temp.path().join("a.ts"), "outside").expect("a file outside");
    symlink(root.join("src"), root.join("alias")).expect("internal parent link");
    let name = WorkspacePath::parse("alias/a.ts").expect("ordinary name");
    assert_eq!(
        super::text(&root, &name).expect("internal link"),
        "const a = 1;"
    );
    std::fs::remove_file(root.join("alias")).expect("unlink alias");
    symlink("..", root.join("alias")).expect("outside parent link");
    assert!(
        super::text(&root, &name)
            .expect_err("escape")
            .contains("outside")
    );
    assert!(super::capture(&root, &|| false).is_none());
    let folder = WorkspacePath::parse("src").expect("a folder name");
    assert!(super::text(&root, &folder).is_err());
}

#[cfg(unix)]
#[test]
fn a_retargeted_directory_link_changes_the_snapshot_even_with_equal_contents() {
    let temporary = tempfile::tempdir().expect("a workspace");
    let root = temporary.path().canonicalize().expect("the admitted root");
    for folder in ["first", "second"] {
        std::fs::create_dir(root.join(folder)).expect("a document folder");
        std::fs::write(root.join(folder).join("index.md"), "# Same\n").expect("a document");
    }
    let alias = root.join("alias");
    let key = WorkspacePath::parse("alias").expect("the link's workspace name");
    std::os::unix::fs::symlink("first", &alias).expect("link to the first folder");
    let mut before = super::capture(&root, &|| false).expect("the first snapshot");
    std::fs::remove_file(&alias).expect("remove only the link");
    std::os::unix::fs::symlink("second", &alias).expect("link to the second folder");
    let mut after = super::capture(&root, &|| false).expect("the second snapshot");
    assert_ne!(before.remove(&key), after.remove(&key));
    assert_eq!(
        before, after,
        "each document stayed byte-for-byte identical"
    );
}

#[cfg(unix)]
#[test]
fn listing_sources_never_reads_a_link_outside_the_workspace() {
    let root = tempfile::tempdir().expect("a workspace");
    let outside = tempfile::tempdir().expect("a file outside admission");
    std::fs::create_dir(root.path().join("src")).expect("a source folder");
    std::fs::write(outside.path().join("held.ts"), "export const held = 1;\n").expect("a source");
    std::os::unix::fs::symlink(
        outside.path().join("held.ts"),
        root.path().join("src/linked.ts"),
    )
    .expect("a link");
    let scope = WorkspacePath::parse("src").expect("a scope");
    let (files, gaps) = sources(root.path(), &scope).expect("the source list");
    assert!(files.is_empty(), "source listing read outside admission");
    assert!(
        matches!(gaps.as_slice(), [Gap::UnreadableFile { file, reason }] if file.as_str() == "src/linked.ts" && reason == "the symbolic link leads outside the workspace")
    );
}

#[test]
fn the_root_source_scope_keeps_the_same_ignore_and_hidden_file_rules() {
    let root = tempfile::tempdir().expect("a workspace");
    for folder in ["src", "ignored", "node_modules", ".git"] {
        std::fs::create_dir(root.path().join(folder)).expect("a folder");
    }
    for file in [
        "root.ts",
        "src/nested.ts",
        ".hidden.ts",
        "ignored/held.ts",
        "node_modules/held.ts",
        ".git/held.ts",
    ] {
        std::fs::write(root.path().join(file), "export const held = 1;\n").expect("a source");
    }
    std::fs::write(root.path().join(".gitignore"), "ignored/\n").expect("an ignore rule");
    let root_path = std::fs::canonicalize(root.path()).expect("the admitted root");
    let (files, gaps) = sources(&root_path, None).expect("the root source list");
    let names: Vec<_> = files.keys().map(WorkspacePath::as_str).collect();
    assert_eq!(names, [".hidden.ts", "root.ts", "src/nested.ts"]);
    assert_eq!(gaps, Vec::<Gap>::new());
}

#[cfg(unix)]
#[test]
fn a_fifo_named_as_a_source_is_a_gap_and_no_walk_waits_for_a_writer() {
    let root = tempfile::tempdir().expect("a workspace");
    let pipe = root.path().join("pipe.ts");
    make_fifo(&pipe);
    std::os::unix::fs::symlink(&pipe, root.path().join("linked.ts")).expect("a link");
    let (candidates, gaps) = scan_without_a_writer(root.path().to_path_buf());
    assert_eq!(candidates, 0);
    let mut refused: Vec<&str> = gaps
        .iter()
        .filter_map(|gap| match gap {
            Gap::UnreadableFile { file, reason } if reason == NOT_REGULAR => Some(file.as_str()),
            _ => None,
        })
        .collect();
    refused.sort_unstable();
    assert_eq!(refused, ["linked.ts", "pipe.ts"]);
    let (files, listed) = sources(root.path(), None::<&WorkspacePath>).expect("the source list");
    assert!(files.is_empty(), "the source list read a FIFO");
    assert_eq!(listed.len(), 2);
}

/// Makes a FIFO at `path` with the `mkfifo` program.
#[cfg(unix)]
fn make_fifo(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo did not make the FIFO");
}

/// The scan of `folder` for `greet` in TypeScript, on its own thread. A read of a FIFO would wait
/// for a writer that never comes, so the scan then times out here instead of hanging the test.
#[cfg(unix)]
fn scan_without_a_writer(folder: PathBuf) -> (usize, Vec<Gap>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = scan(&folder, "greet", None, Language::TypeScript).map(|(found, _)| (found.candidates.len(), found.gaps));
        let _ = sender.send(answer);
    });
    let answer = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("the scan ended without a writer of the FIFO");
    answer.expect("the scan of the workspace")
}

#[cfg(unix)]
#[test]
fn an_embedding_entry_that_is_no_regular_file_or_leads_outside_is_a_named_gap() {
    let root = tempfile::tempdir().expect("a workspace");
    let root_path = std::fs::canonicalize(root.path()).expect("the admitted root");
    let outside = tempfile::tempdir().expect("a file outside admission");
    std::fs::write(
        outside.path().join("held.vue"),
        "<template>greet</template>\n",
    )
    .expect("a template");
    std::os::unix::fs::symlink(
        outside.path().join("held.vue"),
        root_path.join("outside.vue"),
    )
    .expect("a link");
    make_fifo(&root_path.join("pipe.vue"));
    make_fifo(&root_path.join("target.fifo"));
    std::os::unix::fs::symlink(root_path.join("target.fifo"), root_path.join("inside.vue")).expect("a link");
    let (candidates, gaps) = scan_without_a_writer(root_path);
    assert_eq!(candidates, 0);
    assert_eq!(gaps.len(), 3, "{gaps:?}");
    let mut named: Vec<(String, String)> = gaps
        .iter()
        .filter_map(|gap| match gap {
            Gap::UnreadableFile { file, reason } => Some((file.as_str().to_owned(), reason.clone())),
            _ => None,
        })
        .collect();
    named.sort();
    assert_eq!(
        named,
        [
            ("inside.vue".to_owned(), NOT_REGULAR.to_owned()),
            (
                "outside.vue".to_owned(),
                "the symbolic link leads outside the workspace".to_owned()
            ),
            ("pipe.vue".to_owned(), NOT_REGULAR.to_owned()),
        ]
    );
}

/// The files that hold `helper`, in a workspace of these files.
fn holders_of_helper(files: &[(&str, &str)], language: Language) -> Vec<String> {
    let temp = tempfile::tempdir().expect("a folder");
    for (file, text) in files {
        let path = temp.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let (found, _) = scan(temp.path(), "helper", None, language).unwrap();
    found
        .candidates
        .keys()
        .map(|file| file.as_str().to_owned())
        .collect()
}

#[test]
fn an_ignored_python_file_is_read_when_the_project_imports_it() {
    let use_of_helper = "from app.core import helper\n";
    let found = holders_of_helper(
        &[
            (".gitignore", "*_pb2.py\nclone/\nbuild/\n.venv/\n"),
            ("app/core.py", "def helper(): ...\n"),
            ("app/main.py", "from app import first_pb2\n"),
            ("app/first_pb2.py", "from app import second_pb2\n"),
            ("app/second_pb2.py", use_of_helper),
            ("clone/unrelated.py", use_of_helper),
            ("build/lib/app/main.py", use_of_helper),
            (".venv/lib/main.py", use_of_helper),
        ],
        Language::Python,
    );
    assert_eq!(found, ["app/core.py", "app/second_pb2.py"]);
}

#[test]
fn a_java_file_that_a_build_generated_is_read_and_other_build_output_is_not() {
    let use_of_helper = "class Made { int made() { return Core.helper(); } }\n";
    let found = holders_of_helper(
        &[
            (".gitignore", "target\nbuild\n"),
            (
                "src/Core.java",
                "class Core { static int helper() { return 1; } }\n",
            ),
            ("target/generated-sources/protobuf/Made.java", use_of_helper),
            ("api/build/generated/source/Made.java", use_of_helper),
            ("target/delombok/Made.java", use_of_helper),
        ],
        Language::Java,
    );
    assert_eq!(
        found,
        [
            "api/build/generated/source/Made.java",
            "src/Core.java",
            "target/generated-sources/protobuf/Made.java"
        ]
    );
}

#[test]
fn a_change_to_lossy_template_bytes_invalidates_the_reference_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let file = WorkspacePath::parse("view.html").unwrap();
    let path = root.path().join(file.as_str());
    std::fs::write(&path, b"{{ score }}\xff").unwrap();
    let corpus = super::Corpus::read(root.path(), Language::Rust).unwrap();
    let scan = corpus.scan("score").unwrap();
    assert!(
        scan.gaps
            .iter()
            .any(|gap| matches!(gap, Gap::UnreadLanguage { .. }))
    );
    let inputs = corpus.source_digests().unwrap();
    assert!(crate::question::unchanged(root.path(), &inputs).is_ok());
    std::fs::write(&path, b"{{ score }}\xfe").unwrap();
    assert!(matches!(
        crate::question::unchanged(root.path(), &inputs),
        Err(crate::Ending::Refused(code_contract::Refusal::SnapshotChanged { file: changed })) if changed == file
    ));
}
