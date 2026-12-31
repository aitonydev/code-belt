//! A replacement of a target that a save changed after the plan read it: the save stays, nothing is
//! replaced, and the staging file is removed. The digest that the plan read is computed by the hash
//! library from the text the plan read, not by the code under test.

use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;

use super::super::Replace;
use super::{Root, Target};

const BEFORE: &str = "fn before() {}\n";
const SAVED: &str = "fn saved() {}\n";
const STAGING: &str = ".stage.tmp";

fn write_text(path: &Path, text: &str) {
    std::fs::write(path, text).expect("the file");
}

fn save_by_rename(file: &Path, saved: &str) {
    let pending = file.with_extension("saving");
    write_text(&pending, saved);
    std::fs::rename(&pending, file).expect("publish the editor's save");
}

struct Fixture {
    dir: tempfile::TempDir,
    file: PathBuf,
    target: Target,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary workspace");
        let file = dir.path().join("lib.rs");
        write_text(&file, BEFORE);
        let root = Root::open(dir.path()).expect("the workspace");
        let name = WorkspacePath::parse("lib.rs").expect("a workspace path");
        let target = Target::open(&root, &name).expect("the target is read");
        Self { dir, file, target }
    }

    fn assert_save_survives(&self, before_publish: &dyn Fn()) {
        let plan = blake3::hash(BEFORE.as_bytes());
        let result = self
            .target
            .replace(b"fn after() {}\n", STAGING, &plan, before_publish);
        assert_eq!(
            std::fs::read_to_string(&self.file).expect("the file"),
            SAVED
        );
        assert_eq!(result, Err(Replace::Changed));
        assert!(!self.dir.path().join(STAGING).exists());
    }
}

#[test]
fn a_target_saved_after_the_plan_read_it_is_not_replaced() {
    let fixture = Fixture::new();
    write_text(&fixture.file, SAVED);
    fixture.assert_save_survives(&|| {});
}

#[test]
fn an_editor_rename_after_the_final_digest_read_survives_apply() {
    let fixture = Fixture::new();
    fixture.assert_save_survives(&|| save_by_rename(&fixture.file, SAVED));
}

#[test]
fn an_in_place_save_after_the_final_digest_read_survives_apply() {
    let fixture = Fixture::new();
    fixture.assert_save_survives(&|| write_text(&fixture.file, SAVED));
}
