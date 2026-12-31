//! Resolve candidate imported calls against the module graph and live definition provider.

use std::collections::BTreeMap;

use code_contract::{
    CrossingSource, Definition, Found, Gap, Origin, Position, ProbeClass, ProbeGap, ProbeSite, SitePlace, Span, SymbolKind,
    WorkspacePath,
};

use crate::probe::json_readers;
use crate::provider::{LOAD_BOUND, Language, Provider};
use crate::{Code, graph, shown, workspace};

use super::{Cast, Ending, Judged};
use crate::question::snapshot::combine;

enum DefinitionTarget {
    Caller,
    Imported,
    BeyondImport,
}

struct ImportedBinding {
    source: String,
    found: Found,
    origin: Origin,
    target: DefinitionTarget,
}

impl Code {
    pub(super) fn judge_imported(
        &self,
        judged: &mut Judged,
        sources: &workspace::Sources,
        mut casts: BTreeMap<WorkspacePath, Vec<Cast>>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let root = self.workspace();
        let resolved = graph::module_edges(root, sources, Vec::new(), stop)?;
        combine(&mut judged.read, resolved.read)?;
        let edges: BTreeMap<_, _> = resolved
            .edges
            .iter()
            .map(|edge| ((edge.from.file(), edge.from.start()), &edge.to))
            .collect();
        judged.gaps.extend(
            resolved
                .gaps
                .into_iter()
                .filter(|gap| concerns_cast(gap, &casts))
                .map(|gap| ProbeGap::Source { gap }),
        );
        let mut provider = None;
        for (file, text, candidate) in sources.iter().flat_map(|(file, (_, text))| {
            casts
                .remove(file)
                .into_iter()
                .flatten()
                .map(move |candidate| (file, text.as_str(), candidate))
        }) {
            let Some(target) = edges.get(&(file, candidate.import)) else {
                no_edge(judged, &candidate.span, candidate.import);
                continue;
            };
            let server = match &mut provider {
                Some(server) => server,
                slot @ None => slot.insert(self.lease(Language::TypeScript, LOAD_BOUND, stop)?),
            };
            judge_binding(root, judged, server, text, candidate, target, stop)?;
        }
        if let Some(server) = provider {
            server.give_back(true);
        }
        Ok(())
    }
}

fn judge_binding(
    root: &std::path::Path,
    judged: &mut Judged,
    server: &mut Provider,
    text: &str,
    cast: Cast,
    target: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<(), Ending> {
    let span = &cast.span;
    let file = span.file().clone();
    let Some(binding) = resolve_binding(root, judged, server, text, &cast, target, stop)? else {
        return Ok(());
    };
    match binding.target {
        DefinitionTarget::Caller => return Ok(()),
        DefinitionTarget::Imported => {}
        DefinitionTarget::BeyondImport => {
            gap_at(
                judged,
                span,
                "the definition lies beyond the resolved import",
            );
            return Ok(());
        }
    }
    let site = Some(&binding.found.declaration)
        .filter(|declaration| {
            matches!(
                (&declaration.kind, declaration.exported),
                (&SymbolKind::Function, true)
            )
        })
        .filter(|declaration| reads_json(judged, target, &binding.source, declaration.span.start()))
        .map(|_| ProbeSite {
            file,
            place: SitePlace::Expression { span: cast.span, line_text: cast.line_text },
            class: ProbeClass::Asserted { source: CrossingSource::JsonParse },
            origin: binding.origin,
        });
    judged.sites.extend(site);
    Ok(())
}

fn resolve_binding(
    root: &std::path::Path,
    judged: &mut Judged,
    server: &mut Provider,
    text: &str,
    cast: &Cast,
    target: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<Option<ImportedBinding>, Ending> {
    let source = workspace::text(root, target).map_or_else(
        |reason| {
            judged
                .gaps
                .push(ProbeGap::Source { gap: Gap::UnreadableFile { file: target.clone(), reason } });
            None
        },
        Some,
    );
    let Some(source) = source else {
        return Ok(None);
    };
    let read = BTreeMap::from([(target.clone(), blake3::hash(source.as_bytes()))]);
    let definition = combine(&mut judged.read, read).and_then(|()| definition(judged, server, text, &cast.span, stop))?;
    let Some(Definition::Workspace { found, origin }) = definition else {
        return Ok(None);
    };
    Ok(Some(ImportedBinding {
        source,
        target: definition_target(found.declaration.span.file(), cast.span.file(), target),
        found,
        origin,
    }))
}

fn definition_target(declaration: &WorkspacePath, caller: &WorkspacePath, imported: &WorkspacePath) -> DefinitionTarget {
    match (declaration == imported, declaration == caller) {
        (true, _) => DefinitionTarget::Imported,
        (false, true) => DefinitionTarget::Caller,
        (false, false) => DefinitionTarget::BeyondImport,
    }
}

fn definition(
    judged: &mut Judged,
    server: &mut Provider,
    text: &str,
    span: &Span,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Definition>, Ending> {
    let file = span.file();
    let at = span.start();
    if let Some(reason) = server.not_ready() {
        gap_at(judged, span, reason);
        return Ok(None);
    }
    let Some(occurrence) = workspace::code_identifier_at(text, file, at).ok().flatten() else {
        gap_at(
            judged,
            span,
            "the imported call has no identifier at its start",
        );
        return Ok(None);
    };
    let (mut definitions, gaps) = server.definitions_at(file, text, &occurrence, stop)?;
    if !gaps.is_empty() {
        judged
            .gaps
            .extend(gaps.into_iter().map(|gap| ProbeGap::Source { gap }));
        return Ok(None);
    }
    match definitions.as_slice() {
        [Definition::Workspace { .. }] => return Ok(definitions.pop()),
        [Definition::WorkspaceTarget { .. }] => {
            gap_at(
                judged,
                span,
                "the native target has no named declaration to inspect for a JSON reader",
            );
            return Ok(None);
        }
        _ => {}
    }
    gap_at(
        judged,
        span,
        "the imported call has no single workspace definition",
    );
    Ok(None)
}

fn concerns_cast(gap: &Gap, casts: &BTreeMap<WorkspacePath, Vec<Cast>>) -> bool {
    let Gap::UnresolvedImport { file, at, .. } = gap else {
        return true;
    };
    casts
        .get(file)
        .is_some_and(|sites| sites.iter().any(|site| at.contains(&site.import)))
}

fn reads_json(judged: &mut Judged, file: &WorkspacePath, text: &str, at: Position) -> bool {
    let Some(readers) = json_readers(file, text) else {
        judged.unparsed(file);
        return false;
    };
    let shown = shown::Text::new(file, text);
    readers
        .iter()
        .filter_map(|reader| usize::try_from(reader.start).ok())
        .any(|start| shown.position(start) == Ok(at))
}

fn no_edge(judged: &mut Judged, call: &Span, at: Position) {
    if !judged.gaps.iter().any(|gap| {
        matches!(gap, ProbeGap::Source {
        gap: Gap::UnresolvedImport { file, at: positions, .. },
    } if file == call.file() && positions.contains(&at))
    }) {
        gap_at(
            judged,
            call,
            "no module edge was resolved for the imported call",
        );
    }
}

fn gap_at(judged: &mut Judged, span: &Span, reason: &str) {
    judged
        .gaps
        .push(ProbeGap::Unclassified { file: span.file().clone(), at: vec![span.start()], reason: reason.to_owned() });
}
