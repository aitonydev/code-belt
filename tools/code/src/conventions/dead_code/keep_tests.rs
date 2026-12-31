use crate::conventions::report::EntryPoint;
use code_contract::Provider;

#[test]
fn entry_paths_share_one_workspace_identity_and_cannot_escape() {
    let provider = Provider { name: "fallow".to_owned(), version: "test".to_owned() };
    let file = |path: &str| EntryPoint { source: "package.json exports".to_owned(), path: path.to_owned() }.file(&provider);
    for path in [
        "packages/core/./src/index.ts",
        "packages/web/../core/src/index.ts",
        "packages/core/src/index.ts",
    ] {
        assert_eq!(
            file(path).expect("a workspace path").as_str(),
            "packages/core/src/index.ts"
        );
    }
    for path in [
        "/src/index.ts",
        "packages/../../escape.ts",
        "../outside.ts",
        ".",
    ] {
        assert!(file(path).is_err(), "{path}");
    }
}
