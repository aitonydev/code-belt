#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test program states what it expects with a panic; clippy.toml allows that in a test function, and this keeps it for the helpers of the program"
)]
#[path = "../asking.rs"]
mod asking;
mod real_repository;

#[test]
fn describe_scopes_missing_programs_to_the_affected_language() {
    for (present, missing, expected) in [
        (
            "rust-analyzer",
            "tsrs",
            "TypeScript requires the tsrs TypeScript language server",
        ),
        (
            "tsrs",
            "rust-analyzer",
            "Rust requires the rust-analyzer Rust language server",
        ),
    ] {
        let path = tempfile::tempdir().expect("PATH fixture");
        for program in [present, "tsc", "cargo"] {
            std::fs::write(path.path().join(program), "").expect("fixture program");
        }
        let output = asking::command()
            .arg("describe")
            .env("PATH", path.path())
            .output()
            .expect("run describe");
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).expect("UTF-8 output");
        let refs = text
            .split("  code-belt refs")
            .nth(1)
            .expect("refs")
            .split("  code ")
            .next()
            .expect("refs section, up to the next command");
        assert!(refs.contains(expected), "{missing}: {refs}");
        assert_eq!(refs.matches("lacks:").count(), 1, "{refs}");
    }
}
