use std::path::Path;

use code_contract::LanguageName;

use super::{of, of_extension};

#[test]
fn each_extension_names_its_one_language_and_case_does_not_matter() {
    let expected = [
        ("src/app.tsx", LanguageName::TypeScript),
        ("src/app.MJS", LanguageName::JavaScript),
        ("src/lib.rs", LanguageName::Rust),
        ("scripts/run.pyi", LanguageName::Python),
        ("scripts/deploy.bash", LanguageName::Bash),
        ("site/index.htm", LanguageName::Html),
        ("site/site.css", LanguageName::Css),
        ("db/schema.sql", LanguageName::Sql),
        ("config/settings.json", LanguageName::Json),
        ("ci/pipeline.yml", LanguageName::Yaml),
        ("docs/guide.markdown", LanguageName::Markdown),
    ];
    for (path, language) in expected {
        assert_eq!(of(Path::new(path)), Some(language), "{path}");
    }
}

#[test]
fn a_fence_label_names_a_language_by_its_extension() {
    assert_eq!(of_extension("yml"), Some(LanguageName::Yaml));
    assert_eq!(of_extension("ts"), Some(LanguageName::TypeScript));
}

#[test]
fn a_file_without_a_known_extension_has_no_language() {
    assert_eq!(of(Path::new("Makefile")), None);
    assert_eq!(of(Path::new("notes.txt")), None);
    assert_eq!(of_extension("markdown_inline"), None);
}
