use std::fs;

use super::Formatter;

const BLACK: (&str, &str) = (".venv/bin/black", "");
const RUFF: (&str, &str) = (".venv/bin/ruff", "");

/// Which formatter lays out the Python of a project that holds `files`.
fn chosen(files: &[(&str, &str)]) -> &'static str {
    let root = tempfile::tempdir().expect("a temporary project");
    for (name, text) in files {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folders");
        fs::write(path, text).expect("a file of the project");
    }
    match Formatter::of_python(root.path()) {
        Some(Formatter::Ruff(_)) => "ruff",
        Some(Formatter::Black(_)) => "black",
        Some(Formatter::Maven(_)) => "maven",
        None => "none",
    }
}

#[test]
fn a_project_that_asks_for_ruff_format_in_any_of_its_places_takes_ruff() {
    let signs = [
        ("pyproject.toml", "[tool.ruff.format]\n"),
        ("ruff.toml", "[format]\n"),
        (".ruff.toml", "[format]\n"),
        (
            ".pre-commit-config.yaml",
            "    hooks:\n      - id: ruff-format\n",
        ),
    ];
    assert_eq!(signs.map(|sign| chosen(&[BLACK, RUFF, sign])), ["ruff"; 4]);
}

#[test]
fn a_project_that_does_not_ask_takes_its_black_and_else_the_ruff_of_a_ruff_toml() {
    let lint_only = ("ruff.toml", "[lint]\n");
    assert_eq!(chosen(&[BLACK, RUFF]), "black");
    assert_eq!(chosen(&[BLACK, RUFF, lint_only]), "black");
    assert_eq!(chosen(&[RUFF, lint_only]), "ruff");
    assert_eq!(chosen(&[RUFF]), "none");
}

#[test]
fn a_project_that_asks_for_ruff_format_and_has_no_ruff_has_no_formatter() {
    let asks = ("pyproject.toml", "[tool.ruff.format]\n");
    assert_eq!(chosen(&[BLACK, asks]), "none");
}
