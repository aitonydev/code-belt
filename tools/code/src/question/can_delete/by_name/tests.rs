use code_contract::WorkspacePath;

use super::{code_of, qualified_name, spells};

#[test]
fn a_type_is_loaded_by_its_package_and_its_name() {
    let text = "/* licence */\npackage org.example.preprocess;\n\nimport java.util.List;\n\nclass Filter {}\n";
    assert_eq!(
        qualified_name(text, "Filter"),
        "org.example.preprocess.Filter"
    );
}

#[test]
fn a_type_of_the_default_package_is_loaded_by_its_name_alone() {
    assert_eq!(qualified_name("class Filter {}\n", "Filter"), "Filter");
}

#[test]
fn a_ruby_comment_calls_no_method_and_a_symbol_or_a_string_still_does() {
    let file = WorkspacePath::parse("sorbet/rbi/gems/spoom.rbi").expect("a workspace path");
    assert!(!spells(
        &code_of(&file, "# Is the option true?\nclass Spoom; end\n"),
        "true?"
    ));
    assert!(spells(&code_of(&file, "send(:true?) # why\n"), "true?"));
    assert!(spells(&code_of(&file, "x = \"#true?\"\n"), "true?"));
    let other = WorkspacePath::parse("config/rules.yml").expect("a workspace path");
    assert!(spells(&code_of(&other, "# true?\n"), "true?"));
}
