use std::path::Path;

use super::{is_build_output, outside, path_of, uri_of};

#[test]
fn a_path_becomes_a_uri_and_comes_back_whatever_its_characters() {
    for path in [
        "/work/app/src/main.ts",
        "/work/app/[id]/(group)/@slot/with space/caf\u{e9} #1%.ts",
    ] {
        let uri = uri_of(Path::new(path)).expect("a path of text has a URI");
        assert!(uri.as_str().starts_with("file:///work/app/"));
        assert!(uri.as_str().is_ascii(), "{}", uri.as_str());
        assert_eq!(path_of(&uri).as_deref(), Some(Path::new(path)));
    }
    // A server may write a character as it is where Code Belt writes %XX. Both name one path.
    let from_a_server = "file:///work/app/%5Bid%5D/(group)/@slot/x.ts"
        .parse()
        .expect("a URI");
    assert_eq!(
        path_of(&from_a_server).as_deref(),
        Some(Path::new("/work/app/[id]/(group)/@slot/x.ts"))
    );
}

#[test]
fn only_what_a_cargo_build_script_wrote_is_build_output() {
    let is_output = |text: &str| is_build_output(&text.parse().expect("a URI"));
    assert!(is_output("file:///c/debug/build/app-1f/out/table.rs"));
    assert!(is_output("file:///c/debug/build/app/1f/out/proto/table.rs"));
    assert!(!is_output(
        "file:///c/registry/src/index/serde-1.0.0/src/lib.rs"
    ));
    assert!(!is_output("file:///c/debug/build/out/table.rs"));
}

#[test]
fn a_file_outside_the_workspace_is_outside_and_a_uri_of_no_file_is_not() {
    let root = Path::new("/work/app");
    let uri = |text: &str| text.parse().expect("a URI");
    assert!(outside(
        root,
        &uri("file:///opt/bp/typeshed-fallback/stdlib/urllib/request.pyi")
    ));
    assert!(outside(root, &uri("file:///work/application/main.py")));
    assert!(!outside(root, &uri("file:///work/app/src/main.py")));
    assert!(outside(
        root,
        &uri("jdt://contents/rt.jar/java.lang/String.class")
    ));
    assert!(!outside(root, &uri("untitled:Untitled-1")));
}
