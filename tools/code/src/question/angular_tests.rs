use code_contract::WorkspacePath;

use super::{called_by_angular, class_decorators};

#[test]
fn angular_calls_its_lifecycle_hooks_and_interface_methods_by_name() {
    for name in [
        "ngOnInit",
        "ngOnDestroy",
        "ngAfterViewInit",
        "transform",
        "writeValue",
    ] {
        assert!(called_by_angular(name), "{name}");
    }
    for name in ["load", "ngx", "getCaptcha", "ng"] {
        assert!(!called_by_angular(name), "{name}");
    }
}

#[test]
fn the_text_of_each_class_decorator_is_read_and_a_member_decorator_is_not() {
    let file = WorkspacePath::parse("a.component.ts").expect("a file");
    let text = "@Component({ selector: 'a', host: { '(click)': 'toggle()' } })\nexport class A {\n  @Input() size = 1;\n  toggle() {}\n}\n";
    let decorators = class_decorators(text, &file);
    assert_eq!(decorators.len(), 1, "{decorators:?}");
    assert!(decorators[0].contains("toggle()"), "{decorators:?}");
}

fn edits(places: &[(&str, u32, &str)]) -> super::Edits {
    let mut edits = super::Edits::new();
    for &(name, line, text) in places {
        let file = WorkspacePath::parse(name).expect("a file");
        let at = |column| code_contract::Position {
            line: std::num::NonZeroU32::new(line).expect("a line from 1"),
            column: std::num::NonZeroU32::new(column).expect("a column from 1"),
        };
        let span = code_contract::EditRange::new(file.clone(), at(3), at(7)).expect("a range");
        edits
            .entry(file)
            .or_default()
            .push(crate::provider::Replacement { span, new_text: text.to_owned() });
    }
    edits
}

#[test]
fn the_angular_edits_are_used_only_when_they_hold_every_typescript_edit() {
    let typescript = edits(&[("a.ts", 2, "fetch")]);
    let more = edits(&[("a.ts", 2, "fetch"), ("a.html", 5, "fetch")]);
    assert!(super::holds_every(&more, &typescript));
    let missing = edits(&[("a.html", 5, "fetch")]);
    assert!(!super::holds_every(&missing, &typescript));
    let other_text = edits(&[("a.ts", 2, "fetchAll"), ("a.html", 5, "fetch")]);
    assert!(!super::holds_every(&other_text, &typescript));
}
