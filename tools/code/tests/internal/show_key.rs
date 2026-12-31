//! `show` against the sections `read` and `outline` of the key of the TypeScript construct
//! fixture (`tools/code/tests/fixtures/typescript/key.json`). The key was written by hand from
//! the markers of the sources, never by a tool. A unit test: the texts are compiled in, and no
//! file, process or server is touched.
//!
//! Each child module holds one promise of `show`: the lines of a symbol, the outline of a file,
//! the head of a declaration, and the refusals.
use std::num::NonZeroU32;

use code_contract::{Selector, Show, SymbolName, WorkspacePath};
use serde_json::Value;

#[path = "show_key/head.rs"]
mod head;
#[path = "show_key/lines.rs"]
mod lines;
#[path = "show_key/outline.rs"]
mod outline;
#[path = "show_key/refusals.rs"]
mod refusals;

const KEY: &str = include_str!("../fixtures/typescript/key.json");

/// The text of each fixture file that the two sections name.
fn text_of(file: &str) -> &'static str {
    match file {
        "packages/core/src/counter.ts" => {
            include_str!("../fixtures/typescript/packages/core/src/counter.ts")
        }
        "packages/core/src/pipeline.ts" => {
            include_str!("../fixtures/typescript/packages/core/src/pipeline.ts")
        }
        "packages/core/src/merge.ts" => {
            include_str!("../fixtures/typescript/packages/core/src/merge.ts")
        }
        "packages/core/src/parse.ts" => {
            include_str!("../fixtures/typescript/packages/core/src/parse.ts")
        }
        other => panic!("the key names a file that this test does not hold: {other}"),
    }
}

fn request(file: &str, name: Option<&str>, line: Option<u32>) -> Show {
    let file = WorkspacePath::parse(file).expect("a path of the fixture");
    let target = match name {
        Some(name) => Selector::Symbol {
            file,
            name: SymbolName::new(name.split('.').map(str::to_owned).collect()).expect("a name"),
            line: line.and_then(NonZeroU32::new),
        },
        None => Selector::File { file },
    };
    Show { target, text: None, hierarchy: false, budget: None, after_line: None, after_file: None, continuation: None }
}

fn key() -> Value {
    serde_json::from_str(KEY).expect("the key is JSON")
}
