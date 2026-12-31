use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use code_contract::{Gap, WorkspacePath};

use super::Resolver;
use crate::graph::Graph;

fn configless_resolver(files: &[(&str, &[u8])]) -> Resolver {
    let mut files: BTreeMap<_, _> = files
        .iter()
        .map(|(name, contents)| {
            (
                WorkspacePath::parse(name).expect("a workspace path"),
                Some(contents.to_vec()),
            )
        })
        .collect();
    for config in ["tsconfig.json", "jsconfig.json"] {
        files.insert(WorkspacePath::parse(config).expect("a config path"), None);
    }
    Resolver::before(Path::new("/workspace"), Arc::new(files))
}

#[test]
fn a_configless_javascript_extension_alias_resolves_before_admission() {
    let root = Path::new("/workspace");
    let resolver = configless_resolver(&[
        ("old.ts", b"export const n = 1;\n"),
        ("use.ts", b"export { n } from './old.js';\n"),
    ]);
    let found = resolver
        .imports
        .resolve_file(root.join("use.ts"), "./old.js")
        .expect("the resolver should map a JavaScript extension to TypeScript without a config");
    assert_eq!(
        resolver
            .files
            .module_path(found.path())
            .expect("admission should accept a workspace module"),
        Some(WorkspacePath::parse("old.ts").expect("a workspace path"))
    );
}

#[test]
fn configless_javascript_require_resolves_and_a_missing_request_stays_a_gap() {
    let resolver = configless_resolver(&[
        ("old.js", b"exports.n = 1;\n"),
        (
            "use.js",
            b"const old = require('./old');\nconst missing = require('./missing');\n",
        ),
    ]);
    let importer = WorkspacePath::parse("use.js").expect("an importer path");
    let mut graph = Graph::default();
    assert!(
        resolver
            .edges(
                &importer,
                "const old = require('./old');\nconst missing = require('./missing');\n",
                &mut graph,
            )
            .is_ok(),
        "the JavaScript file parses"
    );
    resolver.finish(&mut graph);
    assert!(
        graph.edges.iter().any(|edge| edge.to.as_str() == "old.js"),
        "{:?}",
        graph.edges
    );
    assert!(
        graph
            .gaps
            .iter()
            .any(|gap| matches!(gap, Gap::UnresolvedImport { specifier, .. } if specifier == "./missing")),
        "{:?}",
        graph.gaps
    );
}
