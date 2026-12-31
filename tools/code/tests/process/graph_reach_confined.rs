//! `reach --symbol --depth direct` for a binding that never leaves its module: no other file can
//! use it directly, so gaps in other files do not hold the answer open.

use crate::graph::answer;
use crate::keys::workspace;

const OPEN_ELSEWHERE: [(&str, &str); 2] = [
    ("barrel.ts", "export * from './missing';\n"),
    (
        "consumer.ts",
        "import { helper } from './missing';\nhelper();\n",
    ),
];

fn gap_files(declaring: (&str, &str), exit: i32) -> Vec<String> {
    let root = workspace(&[declaring, OPEN_ELSEWHERE[0], OPEN_ELSEWHERE[1]], false);
    let symbol = format!("{}#helper", declaring.0);
    let found = answer(
        root.path(),
        &["reach", "--symbol", &symbol, "--depth", "direct", "--json"],
        exit,
    );
    found["coverage"]["gaps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|gap| gap["file"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_binding_that_its_module_only_calls_or_passes_has_no_gap_in_another_file() {
    let module = "function helper() {}\nexport function run() { helper(); return [1].map(helper); }\n";
    assert_eq!(gap_files(("src/base.ts", module), 0), Vec::<String>::new());
    let own_import = "import { other } from './gone';\nfunction helper() {}\nexport function run() { other(); helper(); }\n";
    assert_eq!(
        gap_files(("src/base.ts", own_import), 0),
        Vec::<String>::new()
    );
    let commonjs = "function helper() {}\nexports.run = function () { return helper(); };\n";
    assert_eq!(
        gap_files(("lib/base.js", commonjs), 0),
        Vec::<String>::new()
    );
}

#[test]
fn a_binding_that_leaves_its_module_keeps_the_gaps_of_other_files() {
    let cases = [
        ("src/base.ts", "export function helper() {}\n"),
        (
            "src/base.ts",
            "function helper() {}\nexport const table = { helper };\n",
        ),
        (
            "lib/base.js",
            "function helper() {}\nmodule.exports.alias = cond ? helper : null;\n",
        ),
        ("lib/base.js", "function helper() {}\nhelper();\n"),
    ];
    for declaring in cases {
        let files = gap_files(declaring, 2);
        assert!(
            files.iter().any(|file| file == "consumer.ts"),
            "{declaring:?}: {files:?}"
        );
    }
}
