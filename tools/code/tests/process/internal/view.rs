use super::*;

fn assert_changed(view: View, expected: &str) {
    let Err(Ending::Refused(Refusal::SnapshotChanged { file })) = view.close(&|| false) else {
        panic!("a changed source must invalidate the snapshot");
    };
    assert_eq!(file.as_str(), expected);
}

#[test]
fn a_pinned_source_does_not_hide_an_edit_on_close() {
    let root = tempfile::tempdir().expect("workspace");
    let path = root.path().join("lib.rs");
    let file = WorkspacePath::parse("lib.rs").expect("path");
    std::fs::write(&path, "fn before() {}").expect("source");
    let view = View::new(root.path().to_owned());
    let before = view
        .source(&file, &|| false)
        .unwrap_or_else(|_| panic!("initial read"));
    std::fs::write(&path, "fn after() {}").expect("edit");
    let held = view
        .source(&file, &|| false)
        .unwrap_or_else(|_| panic!("pinned read"));
    assert!(Arc::ptr_eq(&before, &held));
    assert_eq!(held.text.as_ref(), "fn before() {}");
    assert_changed(view, file.as_str());
}

#[test]
fn a_failed_read_cannot_hide_a_file_that_becomes_readable() {
    let root = tempfile::tempdir().expect("workspace");
    let file = WorkspacePath::parse("lib.rs").expect("path");
    let path = root.path().join(file.as_str());
    std::fs::write(&path, [0xff]).expect("invalid source");
    let view = View::new(root.path().to_owned());
    assert!(view.read(&file).is_err());
    std::fs::write(&path, "fn used() {}").expect("repaired source");
    assert_changed(view, file.as_str());
}

#[test]
fn a_new_consumer_invalidates_the_population_even_without_a_basis() {
    let root = tempfile::tempdir().expect("workspace");
    let view = View::new(root.path().to_owned());
    let names = BTreeSet::from(["call".to_owned(), "caller".to_owned()]);
    std::fs::write(root.path().join("lib.rs"), "fn call() {}").expect("source");
    let hits = view
        .spelling(Language::Rust, &names, &|| false)
        .unwrap_or_else(|_| panic!("spelling"));
    let one = hits.scan("call").expect("target");
    assert_eq!(one.candidates.len(), 1);
    assert!(hits.scan("caller").expect("absent").candidates.is_empty());
    std::fs::write(root.path().join("main.rs"), "fn caller(){ call(); }").expect("addition");
    assert_changed(view, "main.rs");
}

/// Four agents that wrote in one worktree had 17 of 20 questions refused, each for a file of another.
#[test]
fn what_others_write_ends_a_question_about_a_name_only_when_they_spell_it() {
    let write = |root: &Path, file: &str, text: &str| std::fs::write(root.join(file), text).expect(file);
    let closed = |file: &str, text: Option<&str>| {
        let root = tempfile::tempdir().expect("workspace");
        write(root.path(), "lib.rs", "pub fn call() {}");
        write(root.path(), "other.rs", "fn other() {}");
        write(root.path(), "caller.rs", "fn caller() { call(); }");
        let view = View::new(root.path().to_owned());
        let names = BTreeSet::from(["call".to_owned()]);
        view.spelling(Language::Rust, &names, &|| false)
            .unwrap_or_else(|_| panic!("spelling"));
        view.capture(&|| false)
            .unwrap_or_else(|_| panic!("capture"));
        view.searched(Language::Rust, names, Digests::new());
        match text {
            Some(text) => write(root.path(), file, text),
            None => std::fs::remove_file(root.path().join(file)).expect("removal"),
        }
        view.close(&|| false).map(|seen| seen.basis.is_some())
    };
    for (file, text) in [
        ("new.rs", Some("fn unrelated() {}")),
        ("other.rs", Some("fn edited() {}")),
        ("other.rs", None),
        ("notes.txt", Some("call")),
    ] {
        let kept = closed(file, text).unwrap_or_else(|_| panic!("{file} does not concern the question"));
        assert!(
            !kept,
            "{file}: a workspace that changed is no basis for a later answer"
        );
    }
    for (file, text) in [
        ("new.rs", Some("fn new() { call(); }")),
        ("other.rs", Some("fn other() { call(); }")),
        ("caller.rs", Some("fn caller() {}")),
        ("caller.rs", None),
    ] {
        assert!(
            matches!(closed(file, text), Err(Ending::Refused(Refusal::SnapshotChanged { file: named })) if named.as_str() == file),
            "{file}: a use came or went"
        );
    }
}

#[test]
fn spelling_keeps_decoded_names_whole_words_and_star_exports() {
    let root = tempfile::tempdir().expect("workspace");
    for (file, text) in [
        ("a.ts", "export const value = 1; export const λ = 2;"),
        ("b.ts", r"export const \u0076alue = 3;"),
        ("c.ts", "export * from './a';"),
        ("d.ts", "export const $value = 4; export const λ2 = 5;"),
    ] {
        std::fs::write(root.path().join(file), text).expect("source");
    }
    let view = View::new(root.path().to_owned());
    let names = ["value", "λ", "$value", "absent"].map(str::to_owned).into();
    let hits = view
        .spelling(Language::TypeScript, &names, &|| false)
        .unwrap_or_else(|_| panic!("file spellings"));
    let files = |name| {
        let scan = hits.scan(name).expect("spelling");
        assert!(scan.gaps.is_empty(), "{name}");
        scan.candidates
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(files("value"), ["a.ts", "b.ts", "c.ts"]);
    assert_eq!(files("λ"), ["a.ts", "c.ts"]);
    assert_eq!(files("$value"), ["c.ts", "d.ts"]);
    assert_eq!(files("absent"), ["c.ts"]);
}

#[test]
fn a_shell_expansion_may_spell_both_the_plain_name_and_a_dollar_identifier() {
    let root = tempfile::tempdir().expect("workspace");
    std::fs::write(root.path().join("tool.sh"), "echo \"$value\"\n").expect("shell source");
    let view = View::new(root.path().to_owned());
    let names = ["value", "$value", "$values"].map(str::to_owned).into();
    let hits = view
        .spelling(Language::TypeScript, &names, &|| false)
        .unwrap_or_else(|_| panic!("spelling"));
    for name in ["value", "$value"] {
        assert!(matches!(hits.scan(name).expect("name").gaps.as_slice(),
            [code_contract::Gap::UnreadLanguage {file,..}] if file.as_str()=="tool.sh"));
    }
    assert_eq!(hits.scan("$values").expect("absent").gaps, []);
}

#[test]
fn closure_checks_negative_lookups_and_never_accepts_conflicting_reads() {
    let root = tempfile::tempdir().expect("workspace");
    let file = WorkspacePath::parse("build.rs").expect("file");
    let view = View::new(root.path().to_owned());
    assert!(
        view.observe(Inputs { absent: BTreeSet::from([file.clone()]), ..Inputs::default() })
            .is_ok()
    );
    std::fs::write(root.path().join(file.as_str()), "fn main() {}").expect("file");
    assert_changed(view, file.as_str());
    let view = View::new(root.path().to_owned());
    let inputs = |bytes: &[u8]| Digests::from([(file.clone(), blake3::hash(bytes))]).into();
    assert!(view.observe(inputs(b"first")).is_ok());
    assert!(matches!(
        view.observe(inputs(b"second")),
        Err(Ending::Refused(Refusal::SnapshotChanged { .. }))
    ));
    assert!(matches!(view.close(&|| true), Err(Ending::Cancelled)));
}
