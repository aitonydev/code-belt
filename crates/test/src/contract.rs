//! Contract-file support used only by generator examples and tests.
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Fails with the name of the file and the first line that differs.
#[expect(
    clippy::panic,
    reason = "an assertion of this test kit fails a test by panicking, as assert! does"
)]
fn assert_file(folder: &Path, name: &str, made: &str) {
    let path = home(folder, name);
    let committed = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("generated/{name} cannot be read ({error}); run cargo run --locked -p ait-test"));
    if committed == made {
        return;
    }
    let line = committed
        .lines()
        .zip(made.lines())
        .position(|(committed, made)| committed != made)
        .map_or_else(
            || committed.lines().count().min(made.lines().count()) + 1,
            |index| index + 1,
        );
    panic!(
        "generated/{name} differs from what the Rust types make, first at line {line}; run cargo run --locked -p ait-test and commit the result"
    );
}

/// The schema of a generated contract, read as JSON from the text that its types make.
#[expect(
    clippy::expect_used,
    reason = "a malformed generated schema must fail its regression test"
)]
pub fn read_schema(text: &str) -> Value {
    serde_json::from_str(text).expect("the schema is JSON")
}

#[expect(
    clippy::expect_used,
    reason = "a failed contract projection must fail its regression test"
)]
pub fn assert_committed(folder: &Path, contract: &ait_core::ContractBuilder) {
    for (name, made) in contract.files().expect("contract projections") {
        assert_file(folder, name, &made);
    }
}

use serde_json::Value;

/// Resolves a named definition's structural body for layout assertions. This follows local
/// aliases and the first allOf conjunct only; it does not judge refinements or validate data.
/// Process tests use independent JSON Schema and Effect Schema validators for those properties.
#[expect(
    clippy::expect_used,
    reason = "a malformed generated schema must fail its regression test"
)]
pub fn schema_shape<'a>(document: &'a Value, name: &str) -> &'a Value {
    let definitions = document["$defs"].as_object().expect("schema definitions");
    let mut schema = definitions.get(name).expect("a named schema definition");
    let mut visited = std::collections::BTreeSet::new();
    loop {
        if let Some(first) = schema
            .get("allOf")
            .and_then(Value::as_array)
            .and_then(|v| v.first())
        {
            schema = first;
            continue;
        }
        let Some(target) = schema
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/$defs/"))
        else {
            return schema;
        };
        assert!(visited.insert(target), "cyclic schema alias {target}");
        schema = definitions
            .get(target)
            .expect("the alias names a definition");
    }
}

#[expect(
    clippy::expect_used,
    reason = "an assertion of this test kit fails a test by panicking, as assert! does"
)]
pub fn assert_types(schema: &Value, expected: &[&str]) {
    let names: Vec<&str> = schema
        .get("x-rust-types")
        .and_then(Value::as_array)
        .expect("the catalog names exactly its Rust declarations, excluding exporter phase helpers")
        .iter()
        .map(|name| name.as_str().expect("a Rust type name"))
        .collect();
    assert_eq!(names, expected);
}

#[expect(
    clippy::expect_used,
    reason = "an assertion of this test kit fails a test by panicking, as assert! does"
)]
pub fn assert_operations(schema: &Value, operations_json: &str, commands: &[&str]) {
    fn text<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
        value.get(key).and_then(Value::as_str)
    }
    let list: Value = serde_json::from_str(operations_json).expect("the operation list is JSON");
    let operations = list
        .get("operations")
        .and_then(Value::as_array)
        .expect("a list of operations");
    assert_eq!(
        operations
            .iter()
            .map(|operation| text(operation, "command").expect("a command"))
            .collect::<Vec<_>>(),
        commands
    );
    let holds = |table: &str, name: &str| {
        schema
            .get(table)
            .and_then(|types| types.get(name))
            .is_some_and(Value::is_object)
    };
    for operation in operations {
        for part in ["request", "outcome", "reply"] {
            let name = text(operation, part).expect("a type name");
            assert!(holds("$defs", name), "the schema holds no type {name}");
        }
        let key = text(operation, "key").expect("a key");
        assert!(
            holds("properties", key),
            "the schema holds no operation {key}"
        );
    }
}

/// Writes generated contract files into the caller-selected folder.
pub fn write_generated(folder: &Path, contract: &ait_core::ContractBuilder) -> std::io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let check = arguments == ["--check"];
    if !check && !arguments.is_empty() {
        return Err(std::io::Error::other("expected --check or no arguments"));
    }
    fs::create_dir_all(folder)?;
    for (name, contents) in contract.files().map_err(std::io::Error::other)? {
        let path = home(folder, name);
        if check {
            (fs::read_to_string(&path).ok().as_deref() == Some(contents.as_str()))
                .then_some(())
                .ok_or_else(|| {
                    std::io::Error::other(format!(
                        "{}: differs from Rust/Serde/Specta; run cargo run --locked -p ait-test",
                        path.display()
                    ))
                })?;
            continue;
        }
        fs::create_dir_all(path.parent().unwrap_or(folder))?;
        fs::write(path, contents)?;
    }
    println!(
        "wrote schema.json and operations.json in {}",
        folder.display()
    );
    Ok(())
}

/// Where a generated file of a contract lives. JSON stays beside its tool in `generated/`;
/// TypeScript and Python are written once, into the SDK, `sdk/generated/<tool>/`.
fn home(folder: &Path, name: &str) -> PathBuf {
    if Path::new(name)
        .extension()
        .is_some_and(|extension| extension == "ts" || extension == "py")
    {
        sdk_folder(folder)
    } else {
        folder.to_path_buf()
    }
    .join(name)
}

/// The folder of a contract's TypeScript in `@ait/sdk`: `sdk/generated/<tool>`, found from the
/// contract's own `generated/` folder (`tools/<tool>/generated` or `tools/<tool>/contract/generated`).
#[expect(
    clippy::expect_used,
    reason = "a generated folder outside a workspace with an sdk package is a mistake of the caller, and a test or generator must stop on it"
)]
pub fn sdk_folder(generated: &Path) -> PathBuf {
    let tool_folder = generated.parent().expect("a generated folder has a parent");
    let tool_folder = if tool_folder
        .file_name()
        .is_some_and(|name| name == "contract")
    {
        tool_folder
            .parent()
            .expect("a contract folder has a parent")
    } else {
        tool_folder
    };
    let tool = tool_folder.file_name().expect("a tool folder has a name");
    let root = generated
        .ancestors()
        .find(|folder| folder.join("sdk/package.json").is_file())
        .expect("a workspace with the package sdk/package.json above the generated folder");
    root.join("sdk/generated").join(tool)
}

/// Finds this Cargo invocation's generated folder at run time.
#[expect(
    clippy::expect_used,
    reason = "Cargo sets CARGO_MANIFEST_DIR for each example and test that it runs, and only they call this"
)]
pub fn generated_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo runs this caller")).join("generated")
}
