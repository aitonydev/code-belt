//! The classes and interfaces that `refs` names for a TypeScript class or interface, against a
//! workspace whose heirs are marked by hand.

use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::graph::answer;
use crate::implementations::assert_implementations;

const FILES: [(&str, &str); 8] = [
    (
        "tsconfig.json",
        r#"{"compilerOptions": {"module": "preserve", "strict": true}, "include": ["src"]}"#,
    ),
    (
        "src/shape.ts",
        "export interface Shape { area(): number }\nexport interface Solid extends Shape { volume(): number }\n",
    ),
    (
        "src/square.ts",
        "import type { Shape as Flat } from './shape';\nexport class Square implements Flat { area() { return 1; } }\n",
    ),
    (
        "src/cube.ts",
        "import type * as shapes from './shape';\nexport default class Cube implements shapes.Solid { area() { return 6; } volume() { return 1; } }\n",
    ),
    (
        "src/die.ts",
        "import Base from './cube';\nexport class Die extends Base {}\n",
    ),
    (
        "src/index.ts",
        "export { Square as Tile } from './square';\n",
    ),
    (
        "src/mosaic.ts",
        "import { Tile } from './index';\nexport class Mosaic extends Tile {}\n",
    ),
    (
        "src/other.ts",
        "import type { Shape } from './shape';\ninterface Solid { sides: number }\nexport class Brick implements Solid { sides = 6; }\nexport class Pile extends Array<Shape> {}\n",
    ),
];

const HEIRS: [&str; 5] = [
    "src/cube.ts:2:22",
    "src/die.ts:2:14",
    "src/mosaic.ts:2:14",
    "src/shape.ts:2:18",
    "src/square.ts:2:14",
];

fn workspace(more: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().expect("workspace");
    std::fs::create_dir(root.path().join("src")).expect("source folder");
    for (file, text) in FILES.iter().chain(more) {
        std::fs::write(root.path().join(file), text).expect("source file");
    }
    root
}

fn implementers(root: &Path, exit: i32) -> Value {
    answer(root, &["refs", "src/shape.ts#Shape", "--json"], exit)
}

#[test]
fn refs_names_the_heirs_of_an_interface_at_any_distance_and_under_another_name() {
    let root = workspace(&[]);
    let found = implementers(root.path(), 0);
    assert_implementations("Shape", &found, &HEIRS);
}

#[test]
fn a_file_that_does_not_parse_is_a_gap_only_where_it_may_extend_an_heir() {
    let root = workspace(&[
        (
            "src/broken.ts",
            "import type { Solid } from './shape';\nexport class Slab implements Solid { area( }\n",
        ),
        (
            "src/unrelated.ts",
            "import type { Solid } from './shape';\nexport class Slab extends Array<number> { solid( }\nconst Solid = ;\n",
        ),
    ]);
    let found = implementers(root.path(), 2);
    assert_implementations("Shape", &found, &HEIRS);
    let gaps = found["coverage"]["gaps"].as_array().expect("gaps");
    let files: Vec<_> = gaps
        .iter()
        .map(|gap| (&gap["kind"], &gap["file"]))
        .collect();
    assert_eq!(
        files,
        [(&json!("unparsed_file"), &json!("src/broken.ts"))],
        "{found}"
    );
}

#[test]
fn refs_names_the_heirs_of_a_default_export_that_other_files_call_by_their_own_names() {
    let root = workspace(&[]);
    let found = answer(root.path(), &["refs", "src/cube.ts#Cube", "--json"], 0);
    assert_implementations("Cube", &found, &["src/die.ts:2:14"]);
}
