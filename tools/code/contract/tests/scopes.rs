use code_contract::{Probe, Unused, WorkspacePath};
use serde_json::json;

#[test]
fn whole_workspace_scope_uses_omission_or_null_and_relative_paths_stay_bounded() {
    for value in [json!({}), json!({"scope":null})] {
        assert_eq!(
            serde_json::from_value::<Unused>(value.clone())
                .unwrap()
                .scope,
            None
        );
        let mut probe = value;
        probe["name"] = json!("type-safety");
        assert_eq!(serde_json::from_value::<Probe>(probe).unwrap().scope, None);
    }
    let src = WorkspacePath::parse("src").unwrap();
    assert_eq!(
        serde_json::from_value::<Unused>(json!({"scope":"src"}))
            .unwrap()
            .scope,
        Some(src)
    );
    for text in [".", "..", "../outside", "/outside", ""] {
        assert!(serde_json::from_value::<Unused>(json!({"scope":text})).is_err());
        assert!(serde_json::from_value::<Probe>(json!({"name":"type-safety","scope":text})).is_err());
    }
}
