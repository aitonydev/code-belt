//! The process tier of Code Belt: the built executable with the pinned language server, on fixtures
//! and small cases in temporary folders. A push runs it The files are in `tests/process` of the tool.
#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test program states what it expects with a panic; clippy.toml allows that in a test function, and this keeps it for the helpers of the program"
)]
#[path = "process/admission.rs"]
mod admission;
#[path = "process/analysis_cache.rs"]
mod analysis_cache;
#[path = "process/ask.rs"]
mod ask;
#[path = "asking.rs"]
mod asking;
#[path = "process/can_delete_declared_files.rs"]
mod can_delete_declared_files;
#[path = "process/can_delete_files.rs"]
mod can_delete_files;
#[path = "process/can_delete_many.rs"]
mod can_delete_many;
#[path = "process/change.rs"]
mod change;
#[path = "process/commonjs.rs"]
mod commonjs;
#[path = "process/conventions.rs"]
mod conventions;
#[path = "process/format_target_uncertainty.rs"]
mod format_target_uncertainty;
#[path = "process/formats.rs"]
mod formats;
#[path = "process/formats_gaps.rs"]
mod formats_gaps;
#[path = "process/framework_decorators.rs"]
mod framework_decorators;
#[path = "process/generated_fresh.rs"]
mod generated_fresh;
#[path = "process/identity.rs"]
mod identity;
#[path = "process/keep.rs"]
mod keep;
#[path = "process/keys.rs"]
mod keys;
#[path = "process/no_provider.rs"]
mod no_provider;
#[path = "process/pinned.rs"]
mod pinned;
#[path = "process/probe.rs"]
mod probe;
#[path = "process/reading.rs"]
mod reading;
#[path = "process/redaction.rs"]
mod redaction;
#[path = "process/root_scope.rs"]
mod root_scope;
#[path = "process/runtime.rs"]
mod runtime;
#[path = "process/rust_provider.rs"]
mod rust_provider;
#[path = "process/script_outlines.rs"]
mod script_outlines;
#[path = "process/security.rs"]
mod security;
#[path = "process/serve.rs"]
mod serve;
#[path = "process/session_controls.rs"]
mod session_controls;
#[path = "process/setup.rs"]
mod setup;
#[path = "process/show_json.rs"]
mod show_json;
#[path = "process/snippet.rs"]
mod snippet;
#[path = "process/unused.rs"]
mod unused;

#[path = "process/second_method.rs"]
mod second_method;
#[path = "process/templates.rs"]
mod templates;

#[path = "process/package_exports.rs"]
mod package_exports;

#[path = "process/uses.rs"]
mod uses;

#[path = "process/heirs.rs"]
mod heirs;

#[path = "process/implementations.rs"]
mod implementations;

#[path = "process/match_surfaces.rs"]
mod match_surfaces;

#[path = "process/next.rs"]
mod next;

#[path = "process/find_at.rs"]
mod find_at;

#[path = "process/rust_uses.rs"]
mod rust_uses;

#[path = "process/rust_refs.rs"]
mod rust_refs;

#[path = "process/orm_schemas.rs"]
mod orm_schemas;
#[path = "process/sql_tables.rs"]
mod sql_tables;

#[path = "process/stylesheets.rs"]
mod stylesheets;

#[path = "process/tailwind.rs"]
mod tailwind;

#[path = "process/graph.rs"]
mod graph;

#[path = "process/graph_reach_confined.rs"]
mod graph_reach_confined;

#[path = "process/graph_links.rs"]
mod graph_links;

#[path = "process/graph_rust.rs"]
mod graph_rust;

#[path = "process/graph_go.rs"]
mod graph_go;

#[path = "process/graph_reach.rs"]
mod graph_reach;
#[path = "process/graph_reach_declared_modules.rs"]
mod graph_reach_declared_modules;
#[path = "process/graph_reach_full_paths.rs"]
mod graph_reach_full_paths;
#[path = "process/graph_reach_glob_reexports.rs"]
mod graph_reach_glob_reexports;
#[path = "process/graph_reach_impl_methods.rs"]
mod graph_reach_impl_methods;
#[path = "process/graph_reach_macro_names.rs"]
mod graph_reach_macro_names;
#[path = "process/graph_reach_nested.rs"]
mod graph_reach_nested;
#[path = "process/graph_reach_package_store.rs"]
mod graph_reach_package_store;
#[path = "process/graph_reach_packages.rs"]
mod graph_reach_packages;
#[path = "process/graph_reach_refusals.rs"]
mod graph_reach_refusals;
#[path = "process/graph_reach_source_project.rs"]
mod graph_reach_source_project;
#[path = "process/graph_reach_symbol.rs"]
mod graph_reach_symbol;
#[path = "process/hierarchy.rs"]
mod hierarchy;
#[path = "process/reach_reads.rs"]
mod reach_reads;

#[test]
fn a_rust_caller_can_read_file_reference_and_reach_evidence() {
    use ait_core::Outcome;
    use code_contract::{ChangeSet, DeclarationChange, FileOutcome, FileTarget, Reach, ReachDepth, ReachOutcome};
    use serde_json::{Value, json};

    let target = json!({"file":"guide.md","kind":"anchor","anchor":"sessions"});
    let from = json!({"file":"main.md","start":{"line":1,"column":4},"end":{"line":1,"column":12}});
    let origin = json!({"source":"syntax","program":{"name":"tree-sitter-md","version":"0.5.3"}});
    let file: FileOutcome = serde_json::from_value(json!({
        "kind":"answered","coverage":{"population":1},
        "value":{"target":target,"moduleEdges":[],"formatReferences":[{"from":from,"to":target,"origin":origin}],
            "limits":[],"snapshot":"example"}
    }))
    .expect("file evidence");
    let Outcome::Answered { value, .. } = file else {
        panic!("file evidence has an answer");
    };
    assert_eq!(value.module_edges, Vec::<code_contract::ModuleEdge>::new());
    assert!(matches!(&value.format_references[0].to, FileTarget::Anchor { anchor, .. } if anchor == "sessions"));

    let request: Reach =
        serde_json::from_value(json!({"change":{"kind":"staged"},"depth":"transitive"})).expect("reach request");
    assert_eq!(request.change, ChangeSet::Staged {});
    assert_eq!(request.depth, ReachDepth::Transitive);
    let symbol: Value = serde_json::from_str(include_str!("fixtures/answer-wire.json")).expect("symbol fixture");
    let edge = json!({
        "from":{"file":"main.test.ts","start":{"line":1,"column":4},"end":{"line":1,"column":12}},
        "to":"guide.ts","kind":"import",
        "origin":{"source":"module_graph","program":{"name":"oxc_resolver","version":"11.25.0"}}
    });
    let reached: ReachOutcome = serde_json::from_value(json!({
        "kind":"answered","coverage":{"population":1},
        "value":{"changed":[{"name":["name"],"declaration":symbol["symbol"]["declarations"][0],"change":{"kind":"selected"},"origin":origin}],
            "reached":[{"via":edge,"depth":1}],"tests":["main.test.ts"],"limits":[],"snapshot":"example"}
    })).expect("reach evidence");
    let Outcome::Answered { value, .. } = reached else {
        panic!("reach evidence has an answer");
    };
    assert_eq!(value.changed[0].change, DeclarationChange::Selected {});
    assert_eq!(value.reached[0].depth.get(), 1);
    assert_eq!(value.tests[0].as_str(), "main.test.ts");
}

#[test]
fn a_reached_place_is_a_reference_and_a_module_edge_is_an_edge() {
    use code_contract::{ModuleEdge, ReachedVia};
    use serde_json::json;

    let span = json!({"file":"main.test.ts","start":{"line":1,"column":4},"end":{"line":1,"column":12}});
    let edge: ModuleEdge = serde_json::from_value(json!({
        "from":span,"to":"guide.ts","kind":"import",
        "origin":{"source":"module_graph","program":{"name":"oxc_resolver","version":"11.25.0"}}
    }))
    .expect("a module edge");
    let by_edge: ReachedVia = serde_json::from_value(json!(edge)).expect("a module edge reaches");
    assert_eq!(by_edge, ReachedVia::Edge(edge.clone()));
    assert_eq!(by_edge.file().as_str(), "main.test.ts");

    let place: ReachedVia = serde_json::from_value(json!({"at": span})).expect("a place");
    assert_eq!(place, ReachedVia::Reference { at: edge.from });
    assert_eq!(place.file().as_str(), "main.test.ts");
}
