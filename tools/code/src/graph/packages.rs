//! The links between the files of a Java, Go, Python or Ruby workspace, which their languages make by
//! name: a Java type of the same package needs no import, a Go import names a folder, and a Ruby
//! constant is loaded when it is spelled. Syntax gives the names and each language's own rules
//! give the files that a name can mean, so a name that two files declare links to both. A
//! link made at run time, by reflection or a container, is a limit of the answer.

mod go;
pub(crate) use go::module_path as go_module_path;
mod java;
mod python;
mod ruby;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use code_contract::{EvidenceSource, Gap, LanguageName, Limit, ModuleEdge, ModuleEdgeKind, Origin, WorkspacePath};

use super::Graph;
use super::span::span;
use crate::provider::Language;
use crate::question::Ending;
use crate::shown::Text;
use crate::syntax;
use crate::workspace::Sources;

/// The languages whose files name each other without a path.
const BY_NAME: [Language; 4] = [
    Language::Java,
    Language::Go,
    Language::Python,
    Language::Ruby,
];

type Links<'s> = BTreeMap<&'s WorkspacePath, (Text<'s>, syntax::Links)>;

/// Adds to the graph the links between the files of each of `languages` that is one of these four. The
/// gaps of the graph then name only the files of those languages that do not parse.
pub(super) fn add(
    root: &Path,
    sources: &Sources,
    languages: &BTreeSet<Language>,
    graph: &mut Graph,
    stop: &dyn Fn() -> bool,
) -> Result<(), Ending> {
    for language in languages {
        match language {
            Language::Java => java::add(&parsed(sources, *language, graph, stop)?, graph)?,
            Language::Go => go::add(root, &parsed(sources, *language, graph, stop)?, graph)?,
            Language::Ruby => ruby::add(&parsed(sources, *language, graph, stop)?, graph)?,
            Language::Python => python::add(root, sources, graph, stop)?,
            _ => continue,
        }
        graph.gaps.retain(
            |gap| !matches!(gap, Gap::UnreadLanguage { file, .. } if Language::of(Path::new(file.as_str())) == Some(*language)),
        );
    }
    graph.order_edges();
    Ok(())
}

/// The grammar whose names make the links between the files of a language, for the four that
/// `reach` reads this way.
pub(crate) fn by_name_origin(language: LanguageName) -> Option<Origin> {
    Language::for_name(language).filter(|language| BY_NAME.contains(language))?;
    let program = syntax::syntax_only_origin(language)?.program;
    Some(Origin { source: EvidenceSource::ModuleGraph, program })
}

/// What a link by name cannot show in these languages: a type that a container or reflection loads
/// by its text, and the implementation that a call reaches.
pub(super) fn limits(languages: &BTreeSet<Language>) -> Vec<Limit> {
    if languages.iter().any(|language| BY_NAME.contains(language)) {
        vec![Limit::DynamicDispatch, Limit::NameBuiltFromStrings]
    } else {
        Vec::new()
    }
}

fn parsed<'s>(
    sources: &'s Sources,
    language: Language,
    graph: &mut Graph,
    stop: &dyn Fn() -> bool,
) -> Result<Links<'s>, Ending> {
    let mut links = Links::new();
    for (file, (_, text)) in sources.iter().filter(|(_, (found, _))| *found == language) {
        Ending::check_stop(stop)?;
        match syntax::links_of(text, file) {
            Some(found) => {
                links.insert(file, (Text::new(file, text), found));
            }
            None => graph
                .gaps
                .push(Gap::UnparsedFile { file: file.clone(), origin: syntax::origin_for(file) }),
        }
    }
    Ok(links)
}

/// The files that declare each name.
fn declaring<'l, 's, K: Ord>(
    links: &'l Links<'s>,
    key: impl Fn(&'s WorkspacePath, &'l syntax::Links, &'l str) -> K,
) -> BTreeMap<K, Vec<&'s WorkspacePath>> {
    let mut files = BTreeMap::<K, Vec<&'s WorkspacePath>>::new();
    for (file, (_, found)) in links {
        for name in &found.declares {
            files.entry(key(file, found, name)).or_default().push(file);
        }
    }
    files
}

/// Links a place of a file to each of `targets` except the file itself.
fn link<'t>(
    graph: &mut Graph,
    text: &Text<'_>,
    at: &Range<usize>,
    targets: impl IntoIterator<Item = &'t WorkspacePath>,
) -> Result<(), Ending> {
    for to in targets.into_iter().filter(|to| *to != text.file) {
        graph.edges.push(ModuleEdge {
            from: span(text, at)?,
            to: to.clone(),
            kind: ModuleEdgeKind::Import,
            origin: syntax::origin_for(text.file),
        });
    }
    Ok(())
}

/// Records an import that the workspace should hold and does not.
fn unresolved(graph: &mut Graph, text: &Text<'_>, at: &Range<usize>, specifier: String) -> Result<(), Ending> {
    let at = vec![span(text, at)?.start()];
    graph
        .gaps
        .push(Gap::UnresolvedImport { file: text.file.clone(), at, specifier });
    Ok(())
}
