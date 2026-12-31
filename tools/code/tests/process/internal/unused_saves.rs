use std::cell::Cell;
use std::fs;
use std::path::Path;

use crate::{Admission, Code, SessionPolicy};
use ait_core::Outcome;
use code_contract::{Probe, ProbeName, Unused, WorkspacePath};

const TARGET: &str = "api/target.ts";
const CONSUMER: &str = "consumer.ts";
const CALL: &str = "import { target } from './api/target'; target();";

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("workspace");
    fs::create_dir(root.path().join("api")).expect("scope");
    fs::create_dir(root.path().join("node_modules")).expect("local project");
    fs::write(
        root.path().join("tsconfig.json"),
        r#"{"include":["**/*.ts"]}"#,
    )
    .expect("project");
    fs::write(root.path().join(TARGET), "export function target() {}").expect("declaration");
    fs::write(root.path().join(CONSUMER), "export {};").expect("outside file");
    root
}

fn admitted(root: &Path) -> Code {
    Code::open(&Admission { workspace: root.to_owned(), sessions: SessionPolicy::Call }).expect("workspace opens")
}

#[test]
fn repeated_saves_outside_the_scope_leave_a_named_gap_instead_of_refusing() {
    let root = fixture();
    let code = admitted(root.path());
    let scope = WorkspacePath::parse("api").expect("scope");
    let revision = Cell::new(0);
    let save = || {
        revision.set(revision.get() + 1);
        fs::write(
            root.path().join(CONSUMER),
            format!("{CALL} // {}", revision.get()),
        )
        .expect("save");
        false
    };
    let request = Unused { scope: Some(scope.clone()), expect: None };
    let reply = code.unused(&request, save);
    let Outcome::Incomplete { value, coverage } = &reply else {
        panic!("expected a gap, got {reply:?}")
    };
    assert!(value.unused.is_empty() && value.unused_files.is_empty());
    assert!(coverage.gaps().iter().any(|gap| matches!(
        gap, code_contract::Gap::NoVerdict { file, reason, .. }
            if file.as_str() == CONSUMER && reason.contains("changed")
    )));
    let probe = Probe { name: ProbeName::DeadCode, scope: Some(scope), expect: None };
    let reply = code.probe(&probe, save);
    let Outcome::Incomplete { value, coverage } = &reply else {
        panic!("expected a probe gap, got {reply:?}")
    };
    assert_eq!(value.sites, []);
    assert!(coverage.gaps().iter().any(|gap| matches!(
        gap, code_contract::ProbeGap::Source { gap: code_contract::Gap::NoVerdict { file, .. } }
            if file.as_str() == CONSUMER
    )));
}

/// Take the same declaration and file evidence as unused. Make the save at
/// the boundary between a completed listing and the closing observation.
fn listed(
    root: &Path,
    scope: &WorkspacePath,
) -> (
    crate::workspace::View,
    crate::workspace::Sources,
    super::Judging,
) {
    let view = crate::workspace::View::new(root.to_owned());
    let running = || false;
    assert!(view.capture(&running).expect("capture").is_some());
    let sources = view.sources(Some(scope), &running).expect("scoped sources");
    let (files, mut judged) = admitted(root)
        .judge_declarations(
            &view,
            Some(scope),
            super::DeclarationQuestion::Unused,
            &running,
            sources,
        )
        .expect("listed declarations");
    judged
        .file_facts(&view, &files.iter().collect::<Vec<_>>(), &running)
        .expect("file evidence");
    (view, files, judged)
}

#[test]
fn outside_changes_cannot_leave_a_declaration_or_a_file_confirmed_unused() {
    let scope = WorkspacePath::parse("api").expect("scope");
    for (path, new) in [
        (CONSUMER, Some(CALL)),
        (CONSUMER, Some("import './api/target';")),
        (
            CONSUMER,
            Some("export { target as publicName } from './api/target';"),
        ),
        (CONSUMER, None),
        ("new.ts", Some(CALL)),
    ] {
        let root = fixture();
        let (view, files, mut judged) = listed(root.path(), &scope);
        assert!(
            !judged.judged.is_empty(),
            "the fixture must have a declaration to lose"
        );
        assert!(
            !judged.unused_files.is_empty(),
            "the fixture must start without a use"
        );
        let file = root.path().join(path);
        match new {
            Some(text) => fs::write(&file, text).expect("save"),
            None => fs::remove_file(&file).expect("removal"),
        }
        judged
            .finish(view, Some(&scope), super::Attempt::Last, &|| false)
            .expect("stable scope");
        let reply = judged.answer(&files);
        let Outcome::Incomplete { value, coverage } = &reply else {
            panic!("expected a gap, got {reply:?}")
        };
        assert!(
            value.unused.is_empty() && value.unused_files.is_empty(),
            "{reply:?}"
        );
        assert!(
            value
                .undecided
                .iter()
                .any(|item| item.name.to_string() == "target")
        );
        assert!(coverage.gaps().iter().any(|gap| matches!(
            gap, code_contract::Gap::NoVerdict { file, reason, .. }
                if file.as_str() == path && reason.contains("changed")
        )));
    }
}

fn assert_scope_changed(path: &str, save: impl FnOnce(&Path)) {
    let root = fixture();
    let scope = WorkspacePath::parse("api").expect("scope");
    let (view, _, mut judged) = listed(root.path(), &scope);
    save(root.path());
    assert!(matches!(
        judged.finish(view, Some(&scope), super::Attempt::Last, &|| false),
        Err(crate::Ending::Refused(code_contract::Refusal::SnapshotChanged { file })) if file.as_str() == path
    ));
}

#[test]
fn a_save_in_scope_is_strict_even_when_an_outside_path_sorts_first() {
    assert_scope_changed(TARGET, |root| {
        fs::write(root.join("a.ts"), CALL).expect("outside save");
        fs::write(root.join(TARGET), "export const after = 1;").expect("inside save");
    });
}

#[test]
fn additions_in_scope_are_strict_on_the_last_read() {
    assert_scope_changed("api/new.ts", |root| {
        fs::write(root.join("api/new.ts"), "export const fresh = 0;").expect("addition");
    });
}
