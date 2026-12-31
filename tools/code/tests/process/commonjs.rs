//! A `CommonJS` export through the built executable and TypeScript 7: it is selected by its name,
//! the places that read it through `require` are its references, and a rename that the provider
//! leaves short of those places gives the new name to each place that reads it as a property.

use crate::asking::{list, place, text};
use crate::keys::{ask_json, workspace};

const UTILS: &str = "exports.setCharset = function setCharset(type) {\n  return type + '; charset=utf-8';\n};\n\nexports.unused = function () {\n  return 1;\n};\n";
const RESPONSE: &str =
    "var setCharset = require('./utils').setCharset;\n\nexports.send = function () {\n  return setCharset('text/html');\n};\n";
const TEST: &str = "var utils = require('../lib/utils');\n\nutils.setCharset('text/plain');\n";

fn project() -> tempfile::TempDir {
    let root = workspace(
        &[
            ("lib/utils.js", UTILS),
            ("lib/response.js", RESPONSE),
            ("test/utils.js", TEST),
        ],
        false,
    );
    let options = r#"{"compilerOptions":{"allowJs":true,"checkJs":true,"module":"commonjs","target":"es2022","noEmit":true},"include":["lib","test"]}"#;
    std::fs::write(root.path().join("tsconfig.json"), options).expect("project options");
    root
}

#[test]
fn a_commonjs_export_is_read_through_require_and_its_rename_reaches_each_property_read() {
    let root = project();
    let (status, refs) = ask_json(root.path(), &["refs", "lib/utils.js#setCharset"]);
    assert_eq!(status, Some(0), "{refs}");
    let mut places: Vec<String> = list(&refs["value"]["references"])
        .iter()
        .map(|reference| place(&reference["span"]))
        .collect();
    places.sort();
    assert_eq!(
        places,
        [
            "lib/response.js:1:37",
            "lib/response.js:4:10",
            "test/utils.js:3:7"
        ],
        "{refs}"
    );

    let (status, deletable) = ask_json(root.path(), &["can-delete", "lib/utils.js#unused"]);
    assert_eq!(status, Some(0), "{deletable}");

    let (status, renamed) = ask_json(
        root.path(),
        &[
            "change",
            "rename",
            "lib/utils.js#setCharset",
            "withCharset",
            "--apply",
        ],
    );
    assert_eq!(status, Some(0), "{renamed}");
    assert_eq!(text(&renamed["value"]["effected"]), "applied", "{renamed}");
    // The local binding of `lib/response.js` keeps its name; the property it reads is renamed.
    for (file, before, (old, new)) in [
        (
            "lib/utils.js",
            UTILS,
            ("exports.setCharset =", "exports.withCharset ="),
        ),
        (
            "lib/response.js",
            RESPONSE,
            (").setCharset;", ").withCharset;"),
        ),
        (
            "test/utils.js",
            TEST,
            ("utils.setCharset(", "utils.withCharset("),
        ),
    ] {
        let written = std::fs::read_to_string(root.path().join(file)).expect("a file");
        assert_eq!(written, before.replacen(old, new, 1), "{file}");
    }
}

#[test]
fn a_shorthand_export_that_is_read_and_never_called_lists_its_readers_and_no_other_object() {
    let root = project();
    for (file, source) in [
        (
            "lib/validation.js",
            "const tokenChars = [0, 1];\n\nmodule.exports = { tokenChars };\n",
        ),
        (
            "lib/use.js",
            "const { tokenChars } = require('./validation');\n\nmodule.exports = (code) => tokenChars[code] === 1;\n",
        ),
        (
            "lib/other.js",
            "const tokenChars = [2];\nconst table = { tokenChars };\n\nmodule.exports = () => table.tokenChars;\n",
        ),
    ] {
        std::fs::write(root.path().join(file), source).expect("a source file");
    }
    let (status, refs) = ask_json(root.path(), &["refs", "lib/validation.js#tokenChars"]);
    assert_eq!(status, Some(0), "{refs}");
    let places: Vec<String> = list(&refs["value"]["references"])
        .iter()
        .map(|reference| place(&reference["span"]))
        .collect();
    assert!(places.contains(&"lib/use.js:3:28".to_owned()), "{refs}");
    assert!(
        places.iter().all(|at| !at.starts_with("lib/other.js")),
        "{refs}"
    );
}

/// Each place that spells the name has its own verdict, so missing packages are named only where
/// nothing uses the symbol and a framework might.
#[test]
fn packages_that_are_not_installed_leave_the_uses_of_a_symbol_complete() {
    let root = project();
    std::fs::remove_dir(root.path().join("node_modules")).expect("no installed packages");
    let declares = r#"{"dependencies":{"left-pad":"1.0.0"}}"#;
    std::fs::write(root.path().join("package.json"), declares).expect("a package that is not installed");
    let (status, used) = ask_json(root.path(), &["refs", "lib/utils.js#setCharset"]);
    assert_eq!(status, Some(0), "{used}");
    let limits = &used["coverage"]["limits"];
    assert!(
        used.to_string().contains("framework_conventions_not_read"),
        "the answer says what it did not read: {limits}"
    );
    let (status, unused) = ask_json(root.path(), &["refs", "lib/utils.js#unused"]);
    assert_eq!(status, Some(2), "{unused}");
}

#[test]
fn a_project_that_declares_no_package_has_none_to_install_before_a_deletion() {
    let root = project();
    // The helper makes the folder of the packages; a project that declares none never gets one.
    std::fs::remove_dir(root.path().join("node_modules")).expect("no installed packages");
    let (status, deletable) = ask_json(root.path(), &["can-delete", "lib/utils.js#unused"]);
    assert_eq!(status, Some(0), "{deletable}");

    let declares = r#"{"dependencies":{"left-pad":"1.0.0"}}"#;
    std::fs::write(root.path().join("package.json"), declares).expect("a package that is not installed");
    let (status, blocked) = ask_json(root.path(), &["can-delete", "lib/utils.js#unused"]);
    assert_eq!(status, Some(2), "{blocked}");
    assert!(
        blocked.to_string().contains("npm install"),
        "the answer names the install: {blocked}"
    );
}

/// The last place that a search left open.
fn open_place(answer: &serde_json::Value) -> &serde_json::Value {
    let gaps = answer["coverage"]["gaps"].as_array().expect("gaps");
    let open = gaps.iter().rfind(|gap| gap["kind"] == "search");
    &open.expect("a search gap")["gap"]
}

/// A value that JavaScript or Python does not type may hold the renamed member, and no check of the
/// project would show the call that breaks: the rename names those places and writes nothing.
#[test]
fn javascript_member_rename_preserves_the_open_receiver_gap() {
    let script = "class Socket {\n  shut() {\n    return 1;\n  }\n}\n\nfunction end() {\n  return this.owner.shut();\n}\n\nnew Socket().shut();\nmodule.exports = { Socket, end };\n";
    check_open_receiver("src/socket.js", script, (8, 21));
}

#[test]
fn python_member_rename_preserves_the_open_receiver_gap() {
    let python = "class Socket:\n    def shut(self) -> int:\n        return 1\n\n\ndef end(value):\n    return value.shut()\n\n\nSocket().shut()\n";
    check_open_receiver("src/socket.py", python, (7, 18));
}

fn check_open_receiver(path: &str, source: &str, open: (u32, u32)) {
    for name in ["Socket.shut", "shut"] {
        let target = format!("{path}#{name}");
        let root = workspace(&[(path, source)], false);
        let read = || std::fs::read_to_string(root.path().join(path)).expect("the source");
        let rename = |more: &[&str], effected: &str| {
            let words = [
                &["change", "rename", target.as_str(), "finish", "--apply"],
                more,
            ]
            .concat();
            let (status, renamed) = ask_json(root.path(), &words);
            assert_eq!(status, Some(2), "{renamed}");
            assert_eq!(text(&renamed["value"]["effected"]), effected, "{renamed}");
            let place = serde_json::json!([{"line": open.0, "column": open.1}]);
            assert_eq!(open_place(&renamed)["at"], place, "{renamed}");
        };
        rename(&[], "planned");
        assert_eq!(read(), source);
        rename(&["--accept-gaps"], "applied");
        let renamed = source
            .replacen("shut(", "finish(", 1)
            .replace("Socket().shut", "Socket().finish");
        assert_eq!(read(), renamed);
    }
}

/// A module name computed when the program runs could be the file's: a deletion names it and stops,
/// and one that accepts it deletes the file and still names it.
#[test]
fn a_deletion_beside_a_computed_module_name_needs_the_gap_accepted() {
    let root = workspace(
        &[
            ("src/unused.js", "module.exports = 1;\n"),
            (
                "src/load.js",
                "module.exports = require(process.argv[2]);\n",
            ),
        ],
        false,
    );
    let file = root.path().join("src/unused.js");
    let delete = ["change", "delete", "src/unused.js", "--apply"];
    let (status, refused) = ask_json(root.path(), &delete);
    assert_eq!(status, Some(3), "{refused}");
    assert!(file.exists());
    let (status, deleted) = ask_json(root.path(), &[&delete[..], &["--accept-gaps"]].concat());
    assert_eq!(status, Some(2), "{deleted}");
    assert_eq!(text(&deleted["value"]["effected"]), "applied", "{deleted}");
    assert_eq!(open_place(&deleted)["file"], "src/load.js", "{deleted}");
    assert!(!file.exists());
}
