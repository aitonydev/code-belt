//! Text for the module edges of a file: one line for each edge, with its origin.

use code_contract::{ModuleEdge, ModuleEdgeKind};

/// One module edge as a line: where it starts, what it names, and which program found it.
pub(crate) fn edge_line(edge: &ModuleEdge) -> String {
    format!(
        "{} {} {} [{}]",
        edge.from,
        edge_words(edge.kind),
        edge.to,
        edge.origin
    )
}

pub(crate) const fn edge_words(kind: ModuleEdgeKind) -> &'static str {
    match kind {
        ModuleEdgeKind::Import => "imports",
        ModuleEdgeKind::ReExport => "re-exports",
        ModuleEdgeKind::DynamicImport => "dynamically imports",
        ModuleEdgeKind::TypeOnly => "imports only types from",
        ModuleEdgeKind::Launch => "starts the program of",
    }
}
