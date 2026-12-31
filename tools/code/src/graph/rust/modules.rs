//! Module declarations: a `mod` item names the file that holds its module, and the edge from the
//! declaring file to that file is a module edge.

use std::path::Path;

use code_contract::{Gap, ModuleEdge, ModuleEdgeKind, Origin, Span};

use super::syntax::Module;
use super::{Instance, Parsed};
use crate::graph::Graph;

pub(super) fn module_edge(
    graph: &mut Graph,
    origin: &Origin,
    from: Span,
    child: Option<Instance>,
    name: &str,
) -> Option<Instance> {
    let Some(child) = child else {
        graph.gaps.push(Gap::UnresolvedImport {
            file: from.file().clone(),
            at: vec![from.start()],
            specifier: name.to_owned(),
        });
        return None;
    };
    graph
        .edges
        .push(ModuleEdge { from, to: child.file.clone(), kind: ModuleEdgeKind::Import, origin: origin.clone() });
    Some(child)
}

pub(super) fn next_module(
    parsed: &Parsed<'_>,
    parent: &Instance,
    module: &Module,
    name: &[String],
    directory: &Path,
) -> Option<Instance> {
    let candidates = match &module.explicit_path {
        Some(path) => {
            let base = if name == parent.logical.as_slice() {
                Path::new(parent.file.as_str()).parent()?
            } else {
                directory
            };
            vec![base.join(path)]
        }
        None => vec![
            directory.join(format!("{}.rs", module.name)),
            directory.join(&module.name).join("mod.rs"),
        ],
    };
    let mut files = candidates
        .iter()
        .filter_map(|path| crate::workspace::reported_path(path))
        .filter(|file| parsed.contains_key(file));
    let file = files.next()?;
    if files.next().is_some() || file == parent.file || parent.ancestors.contains(&file) {
        return None;
    }
    let mut ancestors = parent.ancestors.clone();
    ancestors.push(parent.file.clone());
    let logical = name.iter().cloned().chain([module.name.clone()]).collect();
    Some(Instance {
        file: file.clone(),
        logical,
        directory: if module.explicit_path.is_some() {
            Path::new(file.as_str()).parent()?.to_path_buf()
        } else {
            directory.join(&module.name)
        },
        ancestors,
    })
}
