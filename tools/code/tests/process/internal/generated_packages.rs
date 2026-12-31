use code_contract::{Gap, GeneratedEvidenceReason, WorkspacePath};

use super::convex_module_maps;

fn project() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("generator workspace");
    std::fs::write(
        root.path().join("package.json"),
        r#"{"workspaces":["apps/*"]}"#,
    )
    .expect("workspace membership");
    for name in ["a", "b"] {
        let package = root.path().join("apps").join(name);
        std::fs::create_dir_all(package.join("convex")).expect("functions directory");
        std::fs::write(
            package.join("package.json"),
            r#"{"dependencies":{"convex":"1.45.0"}}"#,
        )
        .expect("framework owner");
        std::fs::write(package.join("convex.json"), r#"{"functions":"convex"}"#).expect("supported configuration");
        std::fs::write(package.join("other.ts"), "export const other = 1;\n").expect("another source");
    }
    root
}

#[test]
fn generator_discovery_selects_owners_without_losing_unknown_configuration() {
    let root = project();
    for (scope, expected) in [
        (None, vec!["apps/a/package.json", "apps/b/package.json"]),
        (Some("apps/a/convex"), vec!["apps/a/package.json"]),
        (Some("apps/a/package.json"), vec!["apps/a/package.json"]),
        (Some("apps/a/other.ts"), vec![]),
    ] {
        let scope = scope.map(|path| WorkspacePath::parse(path).unwrap());
        let (maps, gaps) = convex_module_maps(root.path(), scope.as_ref(), &|| false);
        assert_eq!(gaps, Vec::<Gap>::new());
        assert_eq!(
            maps.iter()
                .map(|map| map.owner.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(maps.iter().all(|map| map.artifact.is_ok()));
    }
    std::fs::write(
        root.path().join("apps/a/convex.json"),
        r#"{"functions":"elsewhere"}"#,
    )
    .expect("unknown configuration");
    let scope = WorkspacePath::parse("apps/a/other.ts").unwrap();
    let (maps, gaps) = convex_module_maps(root.path(), Some(&scope), &|| false);
    assert_eq!(gaps, Vec::<Gap>::new());
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].owner.as_str(), "apps/a/package.json");
    assert!(
        matches!(&maps[0].artifact, Err(GeneratedEvidenceReason::UnsupportedConfiguration { file }) if file.as_str() == "apps/a/convex.json")
    );
}

#[test]
fn cancelled_generator_discovery_names_the_interrupted_scan() {
    let root = project();
    let (maps, gaps) = convex_module_maps(root.path(), None, &|| true);
    assert_eq!(maps.len(), 0);
    assert!(
        matches!(gaps.as_slice(), [Gap::ScanInterrupted { reason }] if reason == "framework generator admission was cancelled")
    );
}

#[test]
fn generator_discovery_keeps_valid_members_beside_an_unreadable_manifest() {
    let root = project();
    std::fs::write(root.path().join("apps/a/package.json"), "{").expect("an invalid member manifest");
    let (maps, gaps) = convex_module_maps(root.path(), None, &|| false);
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].owner.as_str(), "apps/b/package.json");
    assert!(
        matches!(
            gaps.as_slice(),
            [Gap::EvidenceSourceUnavailable { program, install, .. }]
                if program.starts_with("apps/a/package.json (not valid JSON:")
                    && install == "fix apps/a/package.json"
        ),
        "{gaps:?}"
    );
}
