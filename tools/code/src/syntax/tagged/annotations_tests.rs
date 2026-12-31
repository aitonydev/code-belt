use super::super::{Grammar, outline};

/// The names whose declaration the outline marks, each with how many annotations mark it.
fn marked(text: &str) -> Vec<(String, usize)> {
    let outlined = outline(text, Grammar::Java).expect("the text parses");
    outlined
        .walk()
        .into_iter()
        .filter_map(|(name, item)| {
            outlined
                .decorators
                .get(&item.start)
                .map(|marks| (name.join("."), marks.len()))
        })
        .collect()
}

#[test]
fn a_registering_annotation_marks_its_declaration_and_every_member_of_its_type() {
    let text = "@Configuration\nclass Web {\n  @Bean\n  Object resolver() { return null; }\n  void plain() {}\n}\n";
    assert_eq!(
        marked(text),
        [
            ("Web".to_owned(), 1),
            ("Web.resolver".to_owned(), 2),
            ("Web.plain".to_owned(), 1)
        ]
    );
}

#[test]
fn an_override_registers_and_a_marking_annotation_does_not() {
    let text = "class Ext implements Callback {\n  @Override\n  public void beforeEach(Object c) {}\n  @Deprecated @SuppressWarnings(\"x\")\n  void old() {}\n  void plain() {}\n}\n";
    assert_eq!(marked(text), [("Ext.beforeEach".to_owned(), 1)]);
}

#[test]
fn a_functional_interface_annotation_is_checked_by_the_compiler_and_registers_nothing() {
    let text = "@FunctionalInterface\npublic interface Sized {\n  double getSize();\n}\n";
    assert_eq!(marked(text), []);
}
