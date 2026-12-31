//! Tag handlers: an object key that spells a tagged class, beside the function that handles it,
//! as Effect's `catchTags` writes it. The compiler links the key to the class only through the
//! type of the handler's parameter.

use super::*;

const TAGGED: &str =
    "export class NotFound {\n  readonly _tag = \"NotFound\" as const;\n  constructor(readonly reason: string) {}\n}\n";

const HANDLERS: &str = "\
import { NotFound } from './errors';
type Handlers<E extends { _tag: string }> = { [K in E['_tag']]: (error: Extract<E, { _tag: K }>) => string };
declare function catchTags<E extends { _tag: string }>(handlers: Handlers<E>): void;
catchTags<NotFound>({ NotFound: (error) => error.reason });
";

#[test]
fn a_tag_key_whose_handler_takes_the_class_is_a_reference() {
    let root = workspace(
        &[("src/errors.ts", TAGGED), ("src/handle.ts", HANDLERS)],
        false,
    );
    let reply = outcome(root.path(), "refs", "src/errors.ts#NotFound", &[], 0);
    assert!(
        references(&reply["value"]).contains("src/handle.ts:4:23"),
        "the catchTags key is a compiler-confirmed use: {reply}"
    );
}

#[test]
fn a_tag_key_whose_handler_names_no_parameter_stays_open() {
    let unnamed = HANDLERS.replace("(error) => error.reason", "() => 'missing'");
    let root = workspace(
        &[("src/errors.ts", TAGGED), ("src/handle.ts", &unnamed)],
        false,
    );
    let reply = outcome(root.path(), "refs", "src/errors.ts#NotFound", &[], 2);
    assert!(
        list(&reply["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "src/handle.ts" && gap["at"][0]["line"] == 4),
        "a handler without a parameter cannot confirm the key, and must not settle it as another symbol: {reply}"
    );
}
