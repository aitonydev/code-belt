//! Optional named projections of native definitions in admitted workspace source. Unnamed
//! locations retain the native range. Read/parse failures and stopped imports remain gaps.

use std::path::Path;
use std::sync::Arc;

use code_contract::{Definition, EditRange, Found, Gap, LanguageName, Origin, SymbolName, WorkspacePath};
use lsp_types::Range;

use super::super::Provider;
use super::super::text::{Lines, edit_range_of};
use crate::shown;
use crate::syntax;
use crate::syntax::outline::{Import, Outline};
use crate::workspace::{self, Occurrence};

impl Provider {
    /// The native definition in an admitted workspace file, with its optional named projection.
    /// `None` keeps the validation failure as a gap.
    pub(super) fn definition_in(
        &self,
        file: &WorkspacePath,
        range: Range,
        origin: &Origin,
        gaps: &mut Vec<Gap>,
    ) -> Option<Definition> {
        let text = match workspace::text(&self.root, file) {
            Ok(text) => text,
            Err(reason) => {
                gaps.push(unreadable(file, reason));
                return None;
            }
        };
        let outline = Self::outline_from_syntax(file, &text, gaps)?;
        definition_in_outline(file, &text, &outline, range, origin)
            .inspect_err(|gap| gaps.push(gap.clone()))
            .ok()
    }

    fn outline_from_syntax(file: &WorkspacePath, text: &str, gaps: &mut Vec<Gap>) -> Option<Arc<Outline>> {
        let projected;
        let source = if syntax::svelte_script::is_svelte(file) {
            match syntax::svelte_script::projection(text) {
                Ok(script) => projected = script,
                Err(reason) => {
                    gaps.push(unreadable(file, reason));
                    return None;
                }
            }
            &projected
        } else {
            text
        };
        syntax::outline::kept(source, file)
            .ok_or_else(|| {
                gaps.push(unreadable(
                    file,
                    "the source could not be parsed".to_owned(),
                ));
            })
            .ok()
    }
}

/// Projects a native target only after its geometry and source outline have been admitted.
fn definition_in_outline(
    file: &WorkspacePath,
    text: &str,
    outline: &Outline,
    range: Range,
    origin: &Origin,
) -> Result<Definition, Gap> {
    let target = edit_range_of(file, &Lines::of(text), range).ok_or_else(|| {
        not_placed(
            file,
            "the native target has invalid source coordinates".to_owned(),
        )
    })?;
    let found = target_occurrence(text, file, &target)?
        .map(|occurrence| declared_in_outline(file, text, outline, &occurrence))
        .transpose()?;
    Ok(match found {
        Some(found) => Definition::Workspace { origin: origin.clone(), found },
        None => Definition::WorkspaceTarget { origin: origin.clone(), range: target },
    })
}

/// An optional name at the native target's start. Empty targets do not assert an identifier.
pub(in crate::provider) fn target_occurrence(
    text: &str,
    file: &WorkspacePath,
    target: &EditRange,
) -> Result<Option<Occurrence>, Gap> {
    if target.start() == target.end() {
        return Ok(None);
    }
    let at = target.start();
    if syntax::language::of(Path::new(file.as_str())) == Some(LanguageName::Python) {
        return match workspace::python_identifier_at(text, at).map_err(|reason| unreadable(file, reason))? {
            Some((_, true)) => Err(not_placed(
                file,
                "the provider stopped at a Python import".to_owned(),
            )),
            other => Ok(other.map(|(occurrence, _)| occurrence)),
        };
    }
    workspace::code_identifier_at(text, file, at).map_err(|reason| unreadable(file, reason))
}

/// The declaration that the outline holds at the identifier, or the identifier as a local binding
/// when no outline item starts there. Its name is the outline's name, from the outermost holder.
/// An import binding is no declaration: the provider stopped there, so the place is a gap.
pub(in crate::provider) fn declared_in_outline(
    file: &WorkspacePath,
    text: &str,
    outline: &Outline,
    occurrence: &Occurrence,
) -> Result<Found, Gap> {
    if let Some(import) = outline
        .imports
        .iter()
        .find(|import| import.start == occurrence.start_byte)
    {
        return Err(not_followed(file, import));
    }
    let spelled = text
        .get(occurrence.start_byte..occurrence.end_byte)
        .ok_or_else(|| unreadable(file, "the identifier is not a stretch of text".to_owned()))?;
    let parts = outline
        .walk()
        .into_iter()
        .find(|(_, item)| item.start == occurrence.start_byte)
        .map_or_else(
            || vec![spelled.to_owned()],
            |(name, _)| name.into_iter().map(str::to_owned).collect(),
        );
    let declarations = shown::Text::new(file, text)
        .shown(outline, std::slice::from_ref(occurrence))
        .map_err(|reason| unreadable(file, reason))?;
    let declaration = declarations
        .into_iter()
        .next()
        .ok_or_else(|| unreadable(file, "the declaration is not read".to_owned()))?;
    let name = SymbolName::new(parts).map_err(|reason| unreadable(file, reason))?;
    Ok(Found { name, declaration, meaning: None, next: None })
}

fn not_placed(file: &WorkspacePath, reason: String) -> Gap {
    Gap::DefinitionNotPlaced { file: file.clone(), reason }
}

/// The gap of an import that the provider stopped at. The module may resolve while a name it
/// re-exports does not, so the reason names only what the provider did.
fn not_followed(file: &WorkspacePath, import: &Import) -> Gap {
    not_placed(
        file,
        format!(
            "the provider stops at the import from `{}` and does not follow it to a declaration",
            import.from
        ),
    )
}

fn unreadable(file: &WorkspacePath, reason: String) -> Gap {
    Gap::UnreadableFile { file: file.clone(), reason }
}

#[cfg(test)]
mod tests {
    fn project(text: &str, range: lsp_types::Range) -> Result<code_contract::Definition, code_contract::Gap> {
        let file = code_contract::WorkspacePath::parse("target.ts").unwrap();
        let outline = crate::syntax::outline::outline(text, &file).unwrap();
        let origin =
            serde_json::from_str(r#"{"source":"language_provider","program":{"name":"native","version":"1"}}"#).unwrap();
        super::definition_in_outline(&file, text, &outline, range, &origin)
    }

    #[test]
    fn native_targets_keep_empty_multiline_and_unicode_geometry_without_inventing_names() {
        use lsp_types::{Position, Range};
        let text = "export default { value: '😀' };\n";
        for (start, end, columns) in [(0, 0, (1, 1)), (25, 27, (26, 27)), (31, 31, (31, 31))] {
            let range = Range::new(Position::new(0, start), Position::new(0, end));
            let definition = project(text, range).unwrap();
            let code_contract::Definition::WorkspaceTarget { range, origin } = definition else {
                panic!("a native location has no fabricated declaration");
            };
            assert_eq!(origin.program.name, "native");
            assert_eq!(
                (range.start().column.get(), range.end().column.get()),
                columns
            );
        }
        let definition = project(text, Range::new(Position::new(0, 0), Position::new(1, 0))).unwrap();
        assert!(
            matches!(definition, code_contract::Definition::WorkspaceTarget { range, .. }
            if range.start().line.get() == 1 && range.end().line.get() == 2)
        );
    }

    #[test]
    fn malformed_native_coordinates_remain_definition_gaps() {
        use lsp_types::{Position, Range};
        let text = "export default '😀';\n";
        for (start, end) in [
            ((0, 17), (0, 18)),
            ((0, 3), (0, 2)),
            ((2, 0), (2, 0)),
            ((0, 99), (0, 99)),
        ] {
            let error = project(
                text,
                Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
            )
            .unwrap_err();
            assert!(
                matches!(error, code_contract::Gap::DefinitionNotPlaced { .. }),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_provider_that_stops_at_an_import_is_still_incomplete() {
        use lsp_types::{Position, Range};
        let error = project(
            "import { value } from './other';\n",
            Range::new(Position::new(0, 9), Position::new(0, 14)),
        )
        .unwrap_err();
        assert!(
            matches!(error, code_contract::Gap::DefinitionNotPlaced { reason, .. }
            if reason.contains("does not follow it"))
        );
    }
}
