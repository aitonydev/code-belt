//! The values of `show` and `find` for each declaration of a file: its kind, export, lines and
//! head, its outline with members, and the declarations that a name selects.

use code_contract::{
    FileOutline, Found, Gap, Imported, LineText, Lines, Outlined, ReExported, ShownDeclaration, SourcedDeclaration, SymbolKind,
    SymbolName,
};

use super::text::Text;
use crate::conventions::decorators::{self, Accounting, Purpose};
use crate::syntax::outline::{Item, Outline};
use crate::workspace::Occurrence;

impl Text<'_> {
    /// The gaps of the decorators and annotations on the declarations that the conventions table does
    /// not account for, of a Spring Data query that only the method's name gives, and of a file that
    /// `TypeORM` loads by a path.
    pub(crate) fn decorator_gaps(
        &self,
        outline: &Outline,
        declarations: impl Iterator<Item = usize>,
        accounting: Accounting,
    ) -> Result<Vec<Gap>, String> {
        let declarations: Vec<_> = declarations.collect();
        let mut at = declarations
            .iter()
            .flat_map(|declaration| decorators::unaccounted(outline, *declaration, accounting))
            .map(|byte| self.position(byte))
            .collect::<Result<Vec<_>, _>>()?;
        at.sort();
        at.dedup();
        let derived = declarations
            .iter()
            .filter(|declaration| decorators::derives_query(outline, **declaration))
            .map(|byte| self.position(*byte))
            .collect::<Result<Vec<_>, _>>()?;
        let loaded = if accounting.purpose == Purpose::Existence && decorators::loaded_by_path(outline) {
            declarations
                .iter()
                .map(|byte| self.position(*byte))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let gap = |at: Vec<_>, reason: &str| {
            (!at.is_empty()).then(|| crate::answer::no_verdict(self.file.clone(), at, reason.to_owned()))
        };
        Ok([
            gap(at, "the syntax tree found decorators on this declaration, its members or its enclosing class; their implicit uses are not accounted for by the language provider"),
            gap(derived, "this interface may be a Spring Data repository, which derives the query of a method from its name when no annotation declares one"),
            gap(loaded, "TypeORM loads the declarations of this file by a glob or a path of its data source, which no reference names"),
        ]
        .into_iter()
        .flatten()
        .collect())
    }

    pub(crate) fn declaration(&self, item: &Item) -> Result<ShownDeclaration, String> {
        Ok(ShownDeclaration {
            span: self.span(item.start, item.end)?,
            kind: item.kind,
            exported: item.exported,
            signature: signature(&item.head)?,
            detail: item.detail.clone(),
            lines: self.lines(item.node),
            sources: item.sources.clone(),
            tags: item.tags.clone(),
        })
    }

    /// A declaration that is in no outline: a name declared inside the body of a function. Its
    /// extent is its own line.
    fn local(&self, occurrence: &Occurrence) -> Result<ShownDeclaration, String> {
        let line = occurrence.position.line;
        Ok(ShownDeclaration {
            span: occurrence.span(self.file)?,
            kind: SymbolKind::Local,
            exported: false,
            signature: signature(occurrence.line_text.as_str())?,
            detail: None,
            lines: Lines { first: line, last: line },
            sources: None,
            tags: Vec::new(),
        })
    }

    fn outlined(&self, holders: &[String], item: &Item) -> Result<Outlined, String> {
        let mut name = holders.to_vec();
        name.push(item.name.clone());
        let members = item
            .members
            .iter()
            .map(|member| self.outlined(&name, member))
            .collect::<Result<_, _>>()?;
        Ok(Outlined { name: SymbolName::new(name)?, declaration: self.declaration(item)?, members })
    }

    /// The outline of the file as `show` gives it.
    pub(crate) fn file_outline(&self, outline: &Outline) -> Result<FileOutline, String> {
        let declarations = outline
            .items
            .iter()
            .map(|item| self.outlined(&[], item))
            .collect::<Result<_, _>>()?;
        let imports = outline
            .imports
            .iter()
            .map(|import| {
                Ok(Imported {
                    span: self.span(import.start, import.end)?,
                    local: import.local.clone(),
                    imported: import.imported.clone(),
                    from: import.from.clone(),
                    type_only: import.type_only,
                })
            })
            .collect::<Result<_, String>>()?;
        let re_exports = outline
            .re_exports
            .iter()
            .map(|it| {
                Ok(ReExported {
                    span: self.span(it.start, it.end)?,
                    name: it.name.clone(),
                    from: it.from.clone(),
                    original: it.original.clone(),
                    sources: it.sources.clone(),
                })
            })
            .collect::<Result<_, String>>()?;
        let regions = self.regions(&outline.regions)?;
        Ok(FileOutline {
            file: self.file.clone(),
            declarations,
            imports,
            re_exports,
            package_entry_points: std::collections::BTreeMap::new(),
            regions,
        })
    }

    /// Each selected declaration as `show` gives it, with its source text.
    pub(crate) fn sourced(&self, outline: &Outline, selected: &[Occurrence]) -> Result<Vec<SourcedDeclaration>, String> {
        self.shown(outline, selected)?
            .into_iter()
            .map(|declaration| {
                let source = self.source(declaration.lines);
                Ok(SourcedDeclaration { declaration, source })
            })
            .collect()
    }

    /// Each selected declaration with what the outline says of it.
    pub(crate) fn shown(&self, outline: &Outline, selected: &[Occurrence]) -> Result<Vec<ShownDeclaration>, String> {
        let items = outline.walk();
        selected
            .iter()
            .map(|occurrence| {
                items
                    .iter()
                    .find(|(_, item)| item.start == occurrence.start_byte)
                    .map_or_else(
                        || self.local(occurrence),
                        |(_, item)| self.declaration(item),
                    )
            })
            .collect()
    }

    /// Every declaration of the outline whose name ends with the parts asked for.
    pub(crate) fn found(&self, outline: &Outline, wanted: &[String]) -> Result<Vec<Found>, String> {
        outline
            .walk()
            .into_iter()
            .filter(|(name, _)| {
                name.len() >= wanted.len()
                    && name
                        .iter()
                        .rev()
                        .zip(wanted.iter().rev())
                        .all(|(part, wanted)| *part == wanted)
            })
            .map(|(name, item)| {
                Ok(Found {
                    name: SymbolName::new(name.into_iter().map(str::to_owned).collect())?,
                    declaration: self.declaration(item)?,
                    meaning: None,
                    next: None,
                })
            })
            .collect()
    }
}

/// A head on one line within the cap of a line text. A longer head keeps its start, with `…`.
pub(super) fn signature(head: &str) -> Result<LineText, String> {
    const CAP: usize = 240;
    let redacted = ait_core::redact::redact(head);
    let head = redacted.text();
    if head.chars().count() <= CAP {
        return LineText::new(head.to_owned());
    }
    let kept: String = head.chars().take(CAP - 1).collect();
    LineText::new(format!("{kept}…"))
}
