use code_contract::WorkspacePath;

use crate::change::target::Root;

#[test]
fn a_folder_that_holds_only_compiled_modules_goes_and_any_other_file_keeps_it() {
    let root = tempfile::tempdir().expect("a workspace");
    let at = |path: &str| root.path().join(path);
    let files = [
        "gone/__pycache__/a.cpython-314.pyc",
        "gone/deep/__pycache__/b.pyc",
        "notes/__pycache__/a.pyc",
        "notes/__pycache__/todo.txt",
        "kept/__pycache__/a.pyc",
        "kept/a.py",
    ];
    for file in files {
        std::fs::create_dir_all(at(file).parent().expect("a folder")).expect("the folder");
        std::fs::write(at(file), "x").expect("a file");
    }
    let open = Root::open(root.path()).unwrap_or_else(|fault| panic!("{}", fault.reason()));
    for folder in ["gone", "notes", "kept"] {
        open.remove_empty_tree(&WorkspacePath::parse(folder).expect("a path"));
    }
    assert!(!at("gone").exists());
    for file in &files[2..] {
        assert!(at(file).is_file(), "{file}");
    }
}
