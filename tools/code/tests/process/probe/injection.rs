//! String-token injection through imported decorators and near misses in the same scope.

use serde_json::json;

use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

const PROBE: &[&str] = &["probe", "injection", "--scope", "src", "--json"];

#[test]
fn the_probe_reports_nest_aliases_and_leaves_a_local_lookalike_out() {
    let root = workspace(
        &[
            (
                "src/actual.ts",
                r#"import { Inject as Bind } from "@nestjs/common";
import * as Nest from "@nestjs/common";
export class Service {
    constructor(@Bind("DATABASE") data: unknown, @Nest.Inject(`PAYMENTS`) queue: unknown) {}
}
"#,
            ),
            (
                "src/local.ts",
                r#"function Inject(token: string) { return () => token; }
class Local {
    constructor(@Inject("LOCAL") data: unknown) {}
}
"#,
            ),
        ],
        false,
    );
    let result = answer(root.path(), PROBE, 0);
    assert_eq!(
        result["value"]["examined"],
        json!(["src/actual.ts", "src/local.ts"])
    );
    let sites = list(&result["value"]["sites"]);
    let actual: Vec<_> = sites
        .iter()
        .map(|site| {
            json!({
                "file": site["file"], "token": site["class"]["token"],
                "start": site["place"]["span"]["start"], "end": site["place"]["span"]["end"]
            })
        })
        .collect();
    assert_eq!(
        actual,
        [
            json!({"file":"src/actual.ts","token":"DATABASE","start":{"line":4,"column":17},"end":{"line":4,"column":34}}),
            json!({"file":"src/actual.ts","token":"PAYMENTS","start":{"line":4,"column":50},"end":{"line":4,"column":74}}),
        ]
    );
    assert_eq!(result["value"]["limits"], json!(["other_injection_styles"]));
}

#[test]
fn a_dynamic_token_and_a_shadowed_import_are_not_given_string_verdicts() {
    let root = workspace(
        &[
            (
                "src/dynamic.ts",
                r#"import { Inject } from "@nestjs/common";
const token = process.env.DATABASE_TOKEN;
class Remote { constructor(@Inject(token) data: unknown) {} }
"#,
            ),
            (
                "src/shadowed.ts",
                r#"import { Inject } from "@nestjs/common";
function wrap() {
    const Inject = (value: string) => () => value;
    class Local { constructor(@Inject("LOCAL") data: unknown) {} }
    return Local;
}
"#,
            ),
        ],
        false,
    );
    let result = answer(root.path(), PROBE, 2);
    assert_eq!(result["value"]["sites"], json!([]));
    let gaps = list(&result["coverage"]["gaps"]);
    let actual: Vec<_> = gaps
        .iter()
        .map(|gap| (&gap["file"], &gap["reason"]))
        .collect();
    assert_eq!(
        actual,
        [
            (
                &json!("src/dynamic.ts"),
                &json!("the decorator's token is not a string literal")
            ),
            (
                &json!("src/shadowed.ts"),
                &json!("the imported decorator name has another binding in this file")
            ),
        ]
    );
}
