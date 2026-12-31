//! Process-tier proof of the actual Rust contract's directional projections.
use std::{fs, path::Path, process::Command};

/// Writes the real catalog's projections to a temporary fixture it owns, typechecks them with
/// the workspace compiler, then runs the caller's independent acceptance cases in Effect Schema and
/// JSON Schema. The caller supplies a folder in its workspace and independent expected values;
/// this helper locates the declared compiler above that folder and cleans up its fixtures.
pub fn check_projections(
    source: &Path,
    contract: &ait_core::ContractBuilder,
    checks: &str,
    fixtures: &serde_json::Value,
) -> Result<(), String> {
    let root = source
        .ancestors()
        .find(|folder| folder.join("node_modules/.bin/tsc").is_file())
        .ok_or("no workspace TypeScript compiler above the caller's source folder")?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let folder = scratch.path();
    for (path, contents) in contract.projections()? {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().ok_or("a projection has no parent")?)
            .and_then(|()| fs::write(&path, contents))
            .map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink(root.join("node_modules"), folder.join("node_modules")).map_err(|e| e.to_string())?;
    fs::write(folder.join("check.ts"), format!("{ORACLE}\n{checks}"))
        .and_then(|()| fs::write(folder.join("fixtures.json"), fixtures.to_string()))
        .map_err(|e| e.to_string())?;
    let compiler = root.join("node_modules/.bin/tsc");
    for (program, args) in [
        (compiler.as_os_str(), STRICT_TYPESCRIPT),
        (std::ffi::OsStr::new("bun"), &["run", "check.ts"]),
    ] {
        let ran = Command::new(program)
            .current_dir(folder)
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if !ran.status.success() {
            return Err(format!(
                "{}: {}\n{}",
                ran.status,
                String::from_utf8_lossy(&ran.stdout),
                String::from_utf8_lossy(&ran.stderr)
            ));
        }
    }
    Ok(())
}

const STRICT_TYPESCRIPT: &[&str] = &[
    "--noEmit",
    "--strict",
    "--exactOptionalPropertyTypes",
    "--noUncheckedIndexedAccess",
    "--skipLibCheck",
    "--types",
    "bun",
    "--target",
    "esnext",
    "--module",
    "esnext",
    "--moduleResolution",
    "bundler",
    "--allowImportingTsExtensions",
    "check.ts",
];

const ORACLE: &str = r#"import { Exit, Schema } from "effect";
import Ajv from "ajv/dist/2020.js";
import { readFileSync } from "node:fs";
const fixtures = JSON.parse(readFileSync("fixtures.json", "utf8"));
const accepts = <T,>(schema: Schema.Decoder<T>, input: unknown): boolean => Exit.isSuccess(Schema.decodeUnknownExit(schema)(input, { onExcessProperty: "error" }));
function check<T>(name: string, schema: Schema.Decoder<T>, direction: "input" | "output", type: string, input: unknown, expected: boolean) {
    const document = JSON.parse(readFileSync(`${direction}/schema.json`, "utf8"));
    const validate = new Ajv({ strict: false, validateFormats: false }).compile({ ...document, $ref: `#/$defs/${type}` });
    const results = [accepts(schema, input), validate(input)];
    if (results.some(result => result !== expected)) throw new Error(`${name}: expected ${expected}, Effect/JSON Schema ${JSON.stringify(results)}; ${JSON.stringify(validate.errors)}`);
}
"#;
