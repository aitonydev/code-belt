use tree_sitter::Parser;
use tree_sitter_bash::LANGUAGE as BASH;
use tree_sitter_css::LANGUAGE as CSS;
use tree_sitter_html::LANGUAGE as HTML;
use tree_sitter_javascript::LANGUAGE as JAVASCRIPT;
use tree_sitter_json::LANGUAGE as JSON;
use tree_sitter_md::{INLINE_LANGUAGE as MARKDOWN_INLINE, LANGUAGE as MARKDOWN};
use tree_sitter_python::LANGUAGE as PYTHON;
use tree_sitter_rust::LANGUAGE as RUST;
use tree_sitter_sequel::LANGUAGE as SQL;
use tree_sitter_typescript::{LANGUAGE_TSX as TSX, LANGUAGE_TYPESCRIPT as TYPESCRIPT};
use tree_sitter_yaml::LANGUAGE as YAML;

#[test]
fn the_workspace_parser_loads_every_pinned_grammar() {
    let grammars = [
        ("Bash", BASH, "printf '%s\\n' hello", "program"),
        ("CSS", CSS, ".item { color: red; }", "stylesheet"),
        ("HTML", HTML, "<p>Hello</p>", "document"),
        ("JavaScript", JAVASCRIPT, "const count = 1;", "program"),
        ("JSON", JSON, r#"{"count": 1}"#, "document"),
        ("Markdown", MARKDOWN, "# Notes\n", "document"),
        (
            "Markdown inline",
            MARKDOWN_INLINE,
            "[Guide](guide.md)",
            "inline",
        ),
        ("Python", PYTHON, "def run():\n    pass\n", "module"),
        ("Rust", RUST, "fn main() {}", "source_file"),
        ("SQL", SQL, "SELECT id FROM items;", "program"),
        ("TypeScript", TYPESCRIPT, "let n: number = 1;", "program"),
        ("TSX", TSX, "const item = <p>Hello</p>;", "program"),
        ("YAML", YAML, "count: 1\n", "stream"),
    ];
    let mut parser = Parser::new();
    for (name, grammar, source, expected_root) in grammars {
        assert_eq!(parser.set_language(&grammar.into()), Ok(()), "{name}");
        let tree = parser.parse(source, None).expect("a complete parse");
        let root = tree.root_node();
        assert_eq!(root.kind(), expected_root, "{name}");
        assert!(!root.has_error(), "{name}: {}", root.to_sexp());
    }
}
