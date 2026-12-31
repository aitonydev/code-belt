//! The wire form of file-level operations in a change plan.

use serde_json::json;

use crate::{FileChange, FileMode, WorkspacePath};

#[test]
fn file_changes_have_typed_variants_and_bounded_modes() {
    let file = WorkspacePath::parse("src/new.ts").expect("a path");
    let create = FileChange::Create {
        file: file.clone(),
        contents: "export {};\n".to_owned(),
        mode: FileMode::new(0o640).expect("permission bits"),
    };
    let wire = json!({
        "kind": "create",
        "file": "src/new.ts",
        "contents": "export {};\n",
        "mode": 0o640,
    });
    assert_eq!(serde_json::to_value(&create).expect("json"), wire);
    assert_eq!(
        serde_json::from_value::<FileChange>(wire).expect("reads back"),
        create
    );
    assert!(FileMode::new(0o100_644).is_none());
    assert!(serde_json::from_value::<FileMode>(json!(0o100_644)).is_err());

    let delete = FileChange::Delete { file: file.clone() };
    assert_eq!(
        serde_json::to_value(&delete).expect("json"),
        json!({ "kind": "delete", "file": "src/new.ts" })
    );
    let rename = FileChange::Rename { from: file, to: WorkspacePath::parse("src/moved.ts").expect("path") };
    assert_eq!(
        serde_json::to_value(&rename).expect("json"),
        json!({ "kind": "rename", "from": "src/new.ts", "to": "src/moved.ts" })
    );
}
