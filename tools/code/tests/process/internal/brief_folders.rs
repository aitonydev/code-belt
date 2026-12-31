use code_contract::WorkspacePath;

use super::BriefPlaces;

#[test]
fn the_missing_folders_of_a_file_exist_for_a_while_and_a_folder_that_was_there_or_is_used_stays() {
    let root = tempfile::tempdir().expect("a workspace");
    let at = |path: &str| root.path().join(path);
    std::fs::create_dir(at("src")).expect("the source folder");
    let file = WorkspacePath::parse("src/new/deep/A.java").expect("a path");
    {
        let _folders = BriefPlaces::folders_for(root.path(), &file).unwrap_or_else(|refusal| panic!("{refusal:?}"));
        assert!(at("src/new/deep").is_dir());
    }
    assert!(at("src").is_dir());
    assert!(!at("src/new").exists());
    {
        let _folders = BriefPlaces::folders_for(root.path(), &file).unwrap_or_else(|refusal| panic!("{refusal:?}"));
        std::fs::write(at("src/new/kept.txt"), "").expect("someone else's file");
    }
    assert!(at("src/new/kept.txt").is_file());
    assert!(!at("src/new/deep").exists());
}

#[test]
fn an_empty_file_holds_each_new_place_for_a_while_and_a_file_with_bytes_stays() {
    let root = tempfile::tempdir().expect("a workspace");
    let at = |path: &str| root.path().join(path);
    std::fs::write(at("there.py"), "value = 1\n").expect("a file that is there");
    let files = ["new/deep/a.py", "new/deep/b.py", "new/c.py", "there.py"];
    let files = files.map(|file| WorkspacePath::parse(file).expect("a path"));
    {
        let _places = BriefPlaces::files_at(root.path(), &files).unwrap_or_else(|refusal| panic!("{refusal:?}"));
        assert!(
            ["new/deep/a.py", "new/deep/b.py", "new/c.py"]
                .iter()
                .all(|file| at(file).is_file())
        );
        std::fs::write(at("new/c.py"), "kept = 1\n").expect("someone's work");
    }
    assert!(!at("new/deep").exists());
    assert_eq!(
        std::fs::read_to_string(at("new/c.py")).expect("the file with bytes"),
        "kept = 1\n"
    );
    assert_eq!(
        std::fs::read_to_string(at("there.py")).expect("the file that was there"),
        "value = 1\n"
    );
}
