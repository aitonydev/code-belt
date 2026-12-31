//! The declarations of one stylesheet or SQL file that nothing uses. The workspace is read once,
//! and each declaration is judged by the evidence that can-delete gives for it: one with no
//! reference and no gap is unused, one with a gap and no reference keeps its gaps, and one that is
//! used is left out. A gap of the read itself confirms none.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    Declaration, FileTarget, Gap, LanguageName, Limit, SymbolName, Unused, UnusedAnswer, UnusedDeclaration, UnusedOutcome,
    WorkspacePath,
};

use crate::shown::Text;
use crate::syntax::formats::Format;
use crate::{Code, Ending, settled, workspace};

use super::catalog::Catalog;
use super::domain::Domain;
use super::resolve::declared_target;
use super::{consumers, style};

impl Code {
    /// The unused declarations of a stylesheet or a SQL file, or `None` for a scope that is neither.
    pub(crate) fn format_unused(&self, request: &Unused, stop: impl Fn() -> bool) -> Option<UnusedOutcome> {
        let file = request.scope.as_ref()?;
        let format = Format::of(Path::new(file.as_str())).filter(|format| {
            matches!(
                format.language_name(),
                LanguageName::Css | LanguageName::Sql
            )
        })?;
        Some(settled(unused(&self.workspace, file, format, &stop)))
    }
}

fn unused(root: &Path, file: &WorkspacePath, format: Format, stop: &dyn Fn() -> bool) -> Result<UnusedOutcome, Ending> {
    let mut catalog = Catalog::new(root);
    catalog.parse_file(file, format);
    let declared = declarations(&catalog, file)?;
    // A theme token is a custom property: one Tailwind scan is asked about them all.
    catalog.tokens = declared
        .iter()
        .filter_map(|(target, _)| style::named(target))
        .filter(|(kind, _)| kind.is_none())
        .map(|(_, name)| name.to_owned())
        .collect();
    let domain = if format.is_sql() {
        Domain::Sql
    } else {
        Domain::Css
    };
    catalog.read_domains(&[domain], Some(file), stop)?;
    let (found, mut gaps) = judged_all(&mut catalog, declared, domain, stop)?;
    let answer = UnusedAnswer {
        unused: found,
        undecided: Vec::new(),
        unused_files: Vec::new(),
        framework_uses: Vec::new(),
        compiler_registrations: Vec::new(),
        runnables: Vec::new(),
        limits: vec![
            Limit::FileIgnoredByGit,
            Limit::OtherLanguage,
            Limit::ConsumerOutsideTheWorkspace,
        ],
        snapshot: catalog.snapshot()?,
        providers: vec![format.meaning_origin().program],
    };
    let mut seen = HashSet::new();
    gaps.retain(|gap| seen.insert(gap.clone()));
    Ok(Outcome::settle(answer, catalog.population, gaps))
}

/// The declarations that nothing uses, and the gaps of the read and of each declaration that has
/// no reference. A region that a file read leaves unread matters only if it spells the name judged,
/// so those gaps are taken again for each declaration; the gaps of the walk itself hold for all,
/// and while there is one no declaration is confirmed unused.
fn judged_all(
    catalog: &mut Catalog<'_>,
    declared: Vec<(FileTarget, UnusedDeclaration)>,
    domain: Domain,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<UnusedDeclaration>, Vec<Gap>), Ending> {
    let mut gaps = std::mem::take(&mut catalog.gaps);
    gaps.retain(|gap| !matches!(gap, Gap::NoVerdict { file, .. } if catalog.ready.contains_key(file)));
    let confirmed = gaps.is_empty();
    let mut found = Vec::new();
    for (target, unused) in declared {
        let Some(left) = judged(catalog, &target, domain, stop)? else {
            continue;
        };
        if left.is_empty() {
            found.push(unused);
        }
        gaps.extend(left);
    }
    if !confirmed {
        found.clear();
    }
    Ok((found, gaps))
}

/// The gaps of a declaration that nothing that Code Belt reads uses, or `None` when something does.
fn judged(
    catalog: &mut Catalog<'_>,
    target: &FileTarget,
    domain: Domain,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Vec<Gap>>, Ending> {
    catalog.wanted = style::wanted(target);
    let read: Vec<WorkspacePath> = catalog.ready.keys().cloned().collect();
    for path in &read {
        catalog.note_gaps(path);
    }
    let (references, mut gaps) = catalog.incoming(target, domain, stop)?;
    let consumers = consumers::consumers(catalog.root, target, stop)?;
    gaps.extend(consumers.gaps);
    gaps.extend(catalog.residual_gaps(target));
    gaps.append(&mut catalog.gaps);
    Ok((references.is_empty() && consumers.references.is_empty()).then_some(gaps))
}

/// Each name that the file declares, once, with its first declaration.
fn declarations(catalog: &Catalog<'_>, file: &WorkspacePath) -> Result<Vec<(FileTarget, UnusedDeclaration)>, Ending> {
    let Some(held) = catalog.file(file) else {
        return Ok(Vec::new());
    };
    let text = Text::new(file, &held.source);
    let mut seen = BTreeSet::new();
    let mut declared = Vec::new();
    for (_, item) in held.document.declarations() {
        let Some(target) = declared_target(file, item).filter(|target| seen.insert(format!("{target:?}"))) else {
            continue;
        };
        let unread = |reason: String| super::target_not_read(file, reason);
        let span = text.span(item.at.start, item.at.end).map_err(unread)?;
        let line_start = held.source[..item.at.start]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let line_end = held.source[item.at.start..]
            .find('\n')
            .map_or(held.source.len(), |at| item.at.start + at);
        let line = held.source.get(line_start..line_end).unwrap_or_default();
        let line_text = workspace::printed_line(
            line,
            item.at.start - line_start..item.at.end.min(line_end) - line_start,
        )
        .map_err(unread)?;
        let name = SymbolName::new(vec![item.name.clone()]).map_err(unread)?;
        declared.push((
            target,
            UnusedDeclaration { name, declaration: Declaration { span, line_text } },
        ));
    }
    Ok(declared)
}
