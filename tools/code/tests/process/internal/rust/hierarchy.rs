//! The type hierarchy of the Rust provider. rust-analyzer does not offer it, so a question about it
//! is unsupported, and the server is not sent the request.

use crate::clock::Monotonic;
use code_contract::WorkspacePath;

use super::rust_fixture;
use crate::LOAD_BOUND;

#[test]
fn rust_analyzer_does_not_offer_the_type_hierarchy_and_the_question_is_unsupported() {
    use crate::provider::hierarchy::HierarchyFailure;
    use crate::provider::{Language, Provider};
    use crate::workspace;

    let root = rust_fixture();
    let workspace_root = std::fs::canonicalize(root.path()).expect("the fixture");
    let file = WorkspacePath::parse("src/shapes.rs").expect("a path");
    let text = workspace::text(&workspace_root, &file).expect("the fixture text");
    let start = text.find("struct Square").expect("the struct") + "struct ".len();
    let at = workspace::occurrence_at(&text, start, start + "Square".len()).expect("an occurrence of the struct name");
    let mut provider = Provider::start(
        &workspace_root,
        Language::Rust.profile(),
        LOAD_BOUND,
        &|| false,
        &Monotonic,
    )
    .unwrap_or_else(|_| panic!("rust-analyzer starts"));
    assert_eq!(
        provider.type_hierarchy(&file, &at, &|| false),
        Err(HierarchyFailure::Unsupported { provider: "rust-analyzer" })
    );
}
