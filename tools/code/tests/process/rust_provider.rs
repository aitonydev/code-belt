//! The Rust provider is the server that the search path names. A rustup proxy whose toolchain has
//! no copy of rust-analyzer must give way to the next server on the path, not be started.

#[cfg(unix)]
#[test]
fn a_rustup_proxy_without_its_copy_gives_way_to_the_next_server_on_the_path() {
    use std::os::unix::fs::symlink;

    let proxies = tempfile::tempdir().expect("the folder of the proxy");
    let servers = tempfile::tempdir().expect("the folder of the server");
    let rustup = proxies.path().join("rustup");
    write_program(
        &rustup,
        "echo 'info: `rust-analyzer` is unavailable for the active toolchain' >&2\nexit 1\n",
    );
    symlink("rustup", proxies.path().join("rust-analyzer")).expect("the link to the proxy");
    assert_eq!(
        rust_analyzers(&[proxies.path()]),
        0,
        "a proxy without its copy is no server"
    );
    write_program(&servers.path().join("rust-analyzer"), "exit 1\n");
    assert_eq!(
        rust_analyzers(&[proxies.path(), servers.path()]),
        1,
        "the next server on the path"
    );
}

/// How many rust-analyzers `describe` names as installed when `folders` are the search path.
#[cfg(unix)]
fn rust_analyzers(folders: &[&std::path::Path]) -> usize {
    let output = crate::asking::command()
        .arg("describe")
        .arg("--json")
        .env(
            "PATH",
            std::env::join_paths(folders).expect("a search path"),
        )
        .output()
        .expect("describe");
    let value = serde_json::from_slice(&output.stdout).expect("the describe outcome");
    rust_analyzer_versions(&value).len()
}

#[test]
fn rust_find_uses_selectable_names_inside_implementation_holders() {
    let root = crate::keys::make_fixture("rust");
    std::fs::write(
        root.path().join("src/lib.rs"),
        "pub trait Matcher { type Error; }\n\
         pub struct Pair<A, B>(A, B);\n\
         impl<A, B> Matcher for Pair<A, B> { type Error = (); }\n\
         impl<T: Matcher> Matcher for &mut T { type Error = T::Error; }\n\
         impl Matcher for (u32, u32) { type Error = (); }\n",
    )
    .expect("Rust declarations");

    let output = crate::asking::code(root.path(), &["find", "Error", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("find outcome");
    let names: Vec<_> = crate::asking::list(&answer["value"]["found"])
        .iter()
        .map(|item| item["name"].clone())
        .collect();
    assert_eq!(
        names,
        [
            serde_json::json!(["Matcher", "Error"]),
            serde_json::json!(["Pair", "Error"]),
            serde_json::json!(["T", "Error"]),
            serde_json::json!(["Error"]),
        ],
        "{answer}"
    );
}

#[cfg(unix)]
fn write_program(path: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;

    std::fs::write(path, format!("#!/bin/sh\n{body}")).expect("a program");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).expect("an executable program");
}

/// Every version that the outcome names for a provider called `rust-analyzer`.
#[cfg(unix)]
fn rust_analyzer_versions(value: &serde_json::Value) -> Vec<String> {
    use serde_json::Value;

    match value {
        Value::Object(map) => {
            let own = (map.get("name") == Some(&Value::from("rust-analyzer")))
                .then(|| {
                    map.get("version")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .flatten();
            own.into_iter()
                .chain(map.values().flat_map(rust_analyzer_versions))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(rust_analyzer_versions).collect(),
        _ => Vec::new(),
    }
}
