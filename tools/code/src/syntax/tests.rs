use code_contract::WorkspacePath;

use super::{Symbol, declarations};

#[test]
fn oxc_origin_names_the_linked_version() {
    let lock = include_str!("../../../../Cargo.lock");
    let pinned = format!(
        "name = \"oxc\"\nversion = \"{}\"",
        super::origin().program.version
    );
    assert!(lock.contains(&pinned), "missing lock entry {pinned}");
}

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a path inside the workspace")
}

/// The line of each declaration of `name` in `text`, with a number for its symbol: places
/// with one number declare one symbol. The numbers start at 0 in the order of position.
fn declared(text: &str, name: &str) -> Vec<(usize, usize)> {
    let parts: Vec<String> = name.split('.').map(str::to_owned).collect();
    let found = declarations(text, &file("src/case.ts"), &parts).expect("the text parses");
    let mut symbols: Vec<Symbol> = Vec::new();
    found
        .iter()
        .map(|declared| {
            let line = text[..declared.start].matches('\n').count() + 1;
            let symbol = symbols
                .iter()
                .position(|seen| *seen == declared.symbol)
                .unwrap_or_else(|| {
                    symbols.push(declared.symbol);
                    symbols.len() - 1
                });
            (line, symbol)
        })
        .collect()
}

#[test]
fn a_javascript_file_of_any_extension_may_hold_jsx_and_a_typescript_file_may_not() {
    let component = "function App() {\n  return <Router />;\n}\n";
    let parsed = |name: &str| declarations(component, &file(name), &["App".to_owned()]).is_some();
    for name in ["src/App.js", "src/App.jsx", "src/App.mjs", "src/App.cjs"] {
        assert!(parsed(name), "{name}");
    }
    assert!(!parsed("src/App.ts"));
}

mod declarations;
mod names;
