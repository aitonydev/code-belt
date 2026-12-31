use std::path::Path;

use super::{REQUEST_BOUND, SCHEMA_CONTENT_LIMIT, Session};

fn session(workspace: &Path) -> Session {
    Session {
        transport: None,
        pending: None,
        ended: None,
        closed: None,
        next_id: 1,
        bound: REQUEST_BOUND,
        workspace: workspace.to_path_buf(),
        schema_content_remaining: SCHEMA_CONTENT_LIMIT,
        leaving: Vec::new(),
        startup: None,
    }
}

fn file_uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

#[test]
fn schema_content_reads_a_local_file_of_the_admitted_workspace() {
    let root = tempfile::tempdir().expect("workspace");
    let schema = root.path().join("schema.json");
    std::fs::write(&schema, r#"{"type":"object"}"#).expect("write the schema");
    let mut owner = session(root.path());
    assert_eq!(
        owner
            .schema_content(&file_uri(&schema))
            .expect("local schema"),
        r#"{"type":"object"}"#
    );
}

/// Writes a schema outside the workspace; its content must never be read.
fn outside_schema(outside: &tempfile::TempDir) -> std::path::PathBuf {
    let schema = outside.path().join("schema.json");
    std::fs::write(&schema, r#"{"secret":"must not be read"}"#).expect("write the schema");
    schema
}

#[test]
fn schema_content_refuses_network_and_outside_workspace_uris() {
    let root = tempfile::tempdir().expect("workspace");
    let outside = tempfile::tempdir().expect("outside folder");
    let schema = outside_schema(&outside);
    let mut owner = session(root.path());
    let remote = owner
        .schema_content("https://schemas.example.invalid/schema.json")
        .expect_err("remote schemas are not admitted");
    let outside = owner
        .schema_content(&file_uri(&schema))
        .expect_err("schemas outside the workspace are not admitted");
    assert!(remote.contains("only file schemas"));
    assert!(outside.contains("outside the admitted workspace"));
    assert!(!outside.contains("must not be read"));
}

#[cfg(unix)]
#[test]
fn schema_content_refuses_a_workspace_symlink_that_leaves_the_root() {
    let root = tempfile::tempdir().expect("workspace");
    let outside = tempfile::tempdir().expect("outside folder");
    let schema = outside_schema(&outside);
    let link = root.path().join("schema.json");
    std::os::unix::fs::symlink(&schema, &link).expect("link the outside schema");
    let mut owner = session(root.path());
    let reason = owner
        .schema_content(&file_uri(&link))
        .expect_err("symlink escapes are refused");
    assert!(reason.contains("outside the admitted workspace"));
    assert!(!reason.contains("must not be read"));
}

#[test]
fn schema_content_has_a_per_file_byte_bound() {
    let root = tempfile::tempdir().expect("workspace");
    let schema = root.path().join("large.json");
    std::fs::write(&schema, vec![b' '; 128 * 1024 + 1]).expect("write the oversized schema");
    let mut owner = session(root.path());
    let reason = owner
        .schema_content(&file_uri(&schema))
        .expect_err("oversized schema content is refused");
    assert!(reason.contains("within the content bound"));
}
