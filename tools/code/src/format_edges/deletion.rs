//! Document references across physical paths, including aliases of the selected file.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{FileTarget, FormatReference, Gap, Selector, WorkspacePath};

use super::{Catalog, Domain};
use crate::graph::physical_file;
use crate::shown::Text;
use crate::syntax::formats::link::{DocumentTarget, document_target};
use crate::syntax::formats::{Destination, Format, Link};
use crate::{Ending, workspace};

pub(crate) struct DocumentLinks {
    pub(crate) target: FileTarget,
    pub(crate) references: Vec<FormatReference>,
    pub(crate) read: workspace::Digests,
    pub(crate) gaps: Vec<Gap>,
}

pub(crate) struct DocumentUses {
    pub(crate) files: BTreeSet<WorkspacePath>,
    pub(crate) read: workspace::Digests,
    pub(crate) gaps: Vec<Gap>,
}

pub(crate) fn used_files(root: &Path, stop: &dyn Fn() -> bool) -> Result<DocumentUses, Ending> {
    let mut catalog = Catalog::new(root);
    catalog.read_domains(&[Domain::Document], None, stop)?;
    let mut files = BTreeSet::new();
    for (source, document, link) in catalog.ready.iter().flat_map(|(source, document)| {
        document
            .links(None)
            .map(move |link| (source, document, link))
    }) {
        Ending::check_stop(stop)?;
        let Destination::Link(raw) = &link.target else {
            continue;
        };
        match document_target(source, raw) {
            DocumentTarget::Local { file, .. } => {
                files.extend(
                    physical_file(root, &file)
                        .ok()
                        .filter(|file| file != source),
                );
            }
            DocumentTarget::Unresolved => catalog.gaps.push(crate::answer::no_verdict(
                source.clone(),
                Text::new(source, &document.source)
                    .position(link.at.start)
                    .ok()
                    .into_iter()
                    .collect(),
                "the document link has no admitted path inside the workspace".to_owned(),
            )),
            DocumentTarget::External => {}
        }
    }
    catalog.snapshot()?;
    Ok(DocumentUses { files, read: catalog.read, gaps: catalog.gaps })
}

/// Reads static document links whose destination is the selected file or anchor.
pub(crate) fn document_links(
    root: &Path,
    file: &WorkspacePath,
    selector: &Selector,
    stop: &dyn Fn() -> bool,
) -> Result<DocumentLinks, Ending> {
    let mut catalog = Catalog::new(root);
    if let Some(format) = Format::of(Path::new(file.as_str())) {
        catalog.parse_file(file, format);
        catalog.note_gaps(file);
    }
    let target = match selector {
        Selector::Anchor { .. } => catalog.select(file, selector)?.0,
        _ => FileTarget::File { file: file.clone() },
    };
    let anchor = match selector {
        Selector::Anchor { anchor, .. } => Some(anchor.as_str()),
        _ => None,
    };
    // A link to a whole file spells at least the stem of its name.
    catalog.wanted = match &target {
        FileTarget::File { file } => Path::new(file.as_str())
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_owned),
        _ => None,
    };
    catalog.read_domains(&[Domain::Document], Some(file), stop)?;
    let references = incoming(&mut catalog, (file, anchor), &target, stop)?;
    Ok(DocumentLinks { target, references, read: catalog.read, gaps: catalog.gaps })
}

fn incoming(
    catalog: &mut Catalog<'_>,
    (file, anchor): (&WorkspacePath, Option<&str>),
    target: &FileTarget,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<FormatReference>, Ending> {
    let mut references = Vec::new();
    for (source, document) in &catalog.ready {
        Ending::check_stop(stop)?;
        if anchor.is_none() && source == file {
            continue;
        }
        let text = Text::new(source, &document.source);
        let wanted = catalog.wanted.as_deref();
        references.extend(document.links(None).filter_map(|link| {
            evidence(catalog.root, &text, link, (file, anchor, wanted), target)
                .map_err(|gap| catalog.gaps.push(gap))
                .ok()
                .flatten()
        }));
    }
    Ok(references)
}

fn evidence(
    root: &Path,
    text: &Text<'_>,
    link: &Link,
    (file, anchor, wanted): (&WorkspacePath, Option<&str>, Option<&str>),
    target: &FileTarget,
) -> Result<Option<FormatReference>, Gap> {
    let Destination::Link(raw) = &link.target else {
        return Ok(None);
    };
    let gap = |reason| {
        crate::answer::no_verdict(
            text.file.clone(),
            text.position(link.at.start).ok().into_iter().collect(),
            reason,
        )
    };
    if !names(root, text.file, raw, (file, anchor, wanted)).map_err(|reason| gap(reason.to_owned()))? {
        return Ok(None);
    }
    let from = text.span(link.at.start, link.at.end).map_err(gap)?;
    Ok(Some(FormatReference {
        from,
        to: target.clone(),
        origin: link.format.meaning_origin(),
    }))
}

/// Whether the link names the file, or the anchor in it. A link that Code Belt cannot place names it
/// only if its text could spell the name that every link to the file spells.
fn names(
    root: &Path,
    source: &WorkspacePath,
    link: &str,
    (file, anchor, wanted): (&WorkspacePath, Option<&str>, Option<&str>),
) -> Result<bool, &'static str> {
    match document_target(source, link) {
        DocumentTarget::External => Ok(false),
        DocumentTarget::Unresolved => wanted
            .is_some_and(|name| !crate::format_queries::spells(link, name))
            .then_some(false)
            .ok_or("the document link has no admitted path inside the workspace"),
        DocumentTarget::Local { file: path, anchor: found } => Ok(anchor.is_none_or(|name| found.as_deref() == Some(name))
            && physical_file(root, &path).is_ok_and(|destination| destination == *file)),
    }
}
