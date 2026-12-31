use code_contract::GeneratedEvidenceReason;

use super::{Inputs, capture};

fn package() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("generator input workspace");
    std::fs::create_dir_all(root.path().join("convex/_generated")).expect("output folder");
    for (path, text) in [
        ("package.json", r#"{"dependencies":{"convex":"1.45.0"}}"#),
        ("convex.json", r#"{"functions":"convex/"}"#),
        ("bun.lock", "lock bytes"),
        ("convex/alpha.ts", "export const alpha = 1;\n"),
        ("convex/_generated/api.d.ts", "module-map bytes\n"),
    ] {
        std::fs::write(root.path().join(path), text).expect("input bytes");
    }
    root
}

fn capture_inventory(root: &std::path::Path, expected: &[&str]) -> Inputs {
    let input = capture(root, std::path::Path::new(""), &|| false).expect("admitted inputs");
    assert_eq!(
        input
            .modules
            .iter()
            .map(code_contract::WorkspacePath::as_str)
            .collect::<Vec<_>>(),
        expected
    );
    input
}

#[test]
fn capture_keeps_the_admitted_module_inventory_output_and_input_digests() {
    let root = package();
    let input = capture_inventory(root.path(), &["convex/alpha.ts"]);
    assert_eq!(input.output, "module-map bytes\n");
    assert_eq!(
        input
            .read
            .keys()
            .map(code_contract::WorkspacePath::as_str)
            .collect::<Vec<_>>(),
        ["bun.lock", "convex.json", "convex/alpha.ts", "package.json"]
    );
}

#[test]
fn capture_refuses_a_package_or_configuration_outside_the_supported_profile() {
    for (path, text) in [
        ("package.json", "{}"),
        ("convex.json", r#"{"functions":"elsewhere"}"#),
    ] {
        let root = package();
        std::fs::write(root.path().join(path), text).expect("a profile mismatch");
        assert_eq!(
            capture(root.path(), std::path::Path::new(""), &|| false).err(),
            Some(GeneratedEvidenceReason::ObservationMismatch)
        );
    }
}

#[test]
fn capture_keeps_only_source_modules_and_sorts_the_inventory() {
    let root = package();
    for folder in ["convex/test_support", "convex/nested"] {
        std::fs::create_dir_all(root.path().join(folder)).expect("an input folder");
    }
    for name in [
        "convex/nested/beta.ts",
        "convex/model.d.ts",
        "convex/model.test.ts",
        "convex/schema.ts",
        "convex/convex.config.ts",
        "convex/auth.config.ts",
        "convex/test_support/helper.ts",
        "convex/_generated/server.ts",
        "convex/notes.txt",
    ] {
        std::fs::write(root.path().join(name), "export const value = 1;\n").expect("a source input");
    }
    capture_inventory(root.path(), &["convex/alpha.ts", "convex/nested/beta.ts"]);
}

#[cfg(unix)]
#[test]
fn capture_refuses_a_link_even_when_its_name_is_not_a_source_module() {
    let root = package();
    let outside = tempfile::NamedTempFile::new().expect("an outside fixture");
    std::os::unix::fs::symlink(outside.path(), root.path().join("convex/linked.txt")).expect("a linked entry");
    assert_eq!(
        capture(root.path(), std::path::Path::new(""), &|| false).err(),
        Some(GeneratedEvidenceReason::ObservationMissing)
    );
}
