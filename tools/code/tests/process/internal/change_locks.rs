use std::path::Path;

use super::Locks;
use crate::provider::Language;

fn never() -> bool {
    false
}

fn held(path: &Path) -> String {
    std::fs::read_to_string(path).expect("a file")
}

#[test]
fn what_a_go_run_rewrites_removes_or_creates_is_put_back() {
    let root = tempfile::tempdir().expect("a folder");
    let [rewritten, removed, created, linked, target] =
        ["rewritten", "removed", "created", "linked", "target"].map(|name| root.path().join(name));
    for file in [&rewritten, &removed, &target] {
        std::fs::write(file, "before").expect("write a file");
    }
    std::os::unix::fs::symlink(&target, &linked).expect("a link");
    let paths = [&rewritten, &removed, &created, &linked].map(Clone::clone);
    let before = Locks::Restored(paths.to_vec())
        .hold(root.path(), &never)
        .expect("read");

    std::fs::write(&rewritten, "after").expect("rewrite");
    std::fs::remove_file(&removed).expect("remove");
    std::fs::write(&created, "new").expect("create");
    std::fs::write(&linked, "after").expect("write through the link");
    before.put_back().expect("put back");

    for file in [&rewritten, &removed, &target] {
        assert_eq!(held(file), "before", "{}", file.display());
    }
    assert!(!created.exists());
    assert!(linked.symlink_metadata().expect("the link").is_symlink());
}

/// `go.mod` is put back only where Go may rewrite it: anywhere else, a changed one is the work of
/// somebody else.
#[test]
fn go_mod_is_put_back_only_under_the_flag_that_lets_go_rewrite_it() {
    let root = tempfile::tempdir().expect("a folder");
    let manifest = root.path().join("go.mod");
    for (flags, after) in [
        ("", "saved by another"),
        ("-tags=x", "saved by another"),
        ("-tags=x -mod=mod\n", "before"),
    ] {
        std::fs::write(&manifest, "before").expect("a manifest");
        let locks = Locks::of(root.path(), Language::Go, || flags.to_owned());
        let before = locks.hold(root.path(), &never).expect("read");
        std::fs::write(&manifest, "saved by another").expect("a save");
        before.put_back().expect("put back");
        assert_eq!(held(&manifest), after, "{flags}");
    }
}

#[test]
fn a_cargo_run_reads_a_private_copy_and_a_lock_saved_during_it_stays() {
    let root = tempfile::tempdir().expect("a folder");
    let (manifest, lock) = (
        root.path().join("Cargo.toml"),
        root.path().join("Cargo.lock"),
    );
    std::fs::write(&manifest, "[package]\nname = \"a\"\nversion = \"0.0.0\"\n").expect("a manifest");
    std::fs::create_dir(root.path().join("src")).expect("a folder");
    std::fs::write(root.path().join("src/lib.rs"), "").expect("a source");
    std::fs::write(&lock, "version = 4\n").expect("a lock");

    let before = Locks::of(root.path(), Language::Rust, String::new)
        .hold(root.path(), &never)
        .expect("a copy");
    let (_, private) = before.variable().expect("the path of the copy");
    assert_eq!(held(Path::new(&private)), "version = 4\n");
    assert!(!Path::new(&private).starts_with(root.path()));

    std::fs::write(&lock, "saved by another").expect("a save");
    before.put_back().expect("put back");
    assert_eq!(held(&lock), "saved by another");
}

#[test]
fn a_language_whose_check_writes_no_lock_holds_none() {
    let root = tempfile::tempdir().expect("a folder");
    let locks = Locks::of(root.path(), Language::TypeScript, String::new);
    assert!(matches!(locks, Locks::Unwritten));
}
