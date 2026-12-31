//! A method of an `impl` block is a declaration of the change, named by the self type of its block,
//! so that an edit of its body reports that method and not only the file it is in.

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::graph_reach::stage;
use crate::keys::make_fixture;

/// The result of `reach --staged` after one text of the fixture's source is changed and staged.
fn staged_edit(from: &str, to: &str) -> Value {
    let root = make_fixture("rust-impl-methods");
    let text = std::fs::read_to_string(root.path().join("src/lib.rs")).expect("the fixture source");
    assert!(text.contains(from), "the fixture holds `{from}`");
    stage(root.path(), "src/lib.rs", &text.replacen(from, to, 1));
    answer(root.path(), &["reach", "--staged", "--json"], 0)
}

#[test]
fn a_method_whose_body_changed_is_named_by_its_self_type() {
    let result = staged_edit("self.0 + days", "self.0 + days + 1");
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1, "{result}");
    assert_eq!(changed[0]["name"], json!(["Stamp", "later"]));
    assert_eq!(changed[0]["change"]["kind"], "body_changed");
}

#[test]
fn a_trait_method_is_named_by_the_type_that_implements_it() {
    let result = staged_edit(r#""{}", self.0"#, r#""<{}>", self.0"#);
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1, "{result}");
    assert_eq!(changed[0]["name"], json!(["Stamp", "fmt"]));
    assert_eq!(changed[0]["change"]["kind"], "body_changed");
}

#[test]
fn a_method_of_a_generic_impl_in_a_module_is_named_by_the_module_and_the_type() {
    let result = staged_edit(
        "            self.0\n",
        "            let value = self.0;\n            value\n",
    );
    // The inline module `wrap` is itself reported when anything in it changes; the method is one
    // of the changed declarations beside it.
    let changed = list(&result["value"]["changed"]);
    assert!(
        changed
            .iter()
            .any(|item| item["name"] == json!(["wrap", "Wrapper", "get"]) && item["change"]["kind"] == "body_changed"),
        "{result}"
    );
}

#[test]
fn a_method_of_an_impl_for_a_slice_is_named_by_the_type_text_and_still_answers() {
    let result = staged_edit("self.len() as u8", "self.len() as u8 + 1");
    assert_eq!(result["kind"], "answered", "{result}");
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1, "{result}");
    assert_eq!(changed[0]["name"], json!(["[u8]", "digest"]));
    assert_eq!(changed[0]["change"]["kind"], "body_changed");
}
