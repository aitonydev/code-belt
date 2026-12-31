//! Which folder of a real checkout Cargo builds a workspace from.

use super::cargo_folder;

#[test]
fn a_workspace_is_built_from_its_own_manifest_or_the_only_one_directly_below() {
    let root = tempfile::tempdir().expect("a folder");
    let hold = |folder: &str| {
        let folder = root.path().join(folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("Cargo.toml"), "").expect("a manifest");
    };
    assert!(cargo_folder(root.path()).is_err());
    hold("src-tauri");
    assert_eq!(cargo_folder(root.path()), Ok(root.path().join("src-tauri")));
    hold("engine");
    let refused = cargo_folder(root.path()).expect_err("two projects");
    assert!(refused.contains("engine, src-tauri"), "{refused}");
    hold(".");
    assert_eq!(cargo_folder(root.path()), Ok(root.path().to_path_buf()));
}
