//! The parts of a Java package that spell the name of a member. `preprocess` in
//! `import org.docs.preprocess.Preprocessors` is a package, and no method or field can be meant
//! there. jdtls gives no definition for it, which would read as a place that it did not load.

use std::collections::BTreeMap;

use code_contract::{SymbolKind, WorkspacePath};

use crate::provider::Language;
use crate::syntax;
use crate::workspace::{Candidate, Occurrence};

/// Leaves out the places that name a package, when the target is a method or a field.
pub(super) fn leave_out(
    (language, target): (Language, &WorkspacePath),
    declarations: &[Occurrence],
    candidates: &mut BTreeMap<WorkspacePath, Candidate>,
) {
    let declared_in = candidates
        .get(target)
        .filter(|_| language == Language::Java);
    if !declared_in.is_some_and(|read| is_a_member(&read.text, target, declarations)) {
        return;
    }
    candidates.retain(|file, read| {
        let text = &read.text;
        read.occurrences
            .retain(|at| !(at.is_code && names_a_package(text, at)));
        file == target || !read.occurrences.is_empty()
    });
}

/// Whether every declaration of the target is a method or a field, so none is a type.
fn is_a_member(text: &str, file: &WorkspacePath, declarations: &[Occurrence]) -> bool {
    let Some(outline) = syntax::outline::outline(text, file) else {
        return false;
    };
    let items = outline.walk();
    declarations.iter().all(|at| {
        items.iter().any(|(_, item)| {
            item.start == at.start_byte
                && matches!(
                    item.kind,
                    SymbolKind::Method | SymbolKind::Property | SymbolKind::Variable | SymbolKind::EnumMember
                )
        })
    })
}

/// Whether a name lies in a `package` declaration, or in an import before its last part. The last
/// part can be a static member.
fn names_a_package(text: &str, at: &Occurrence) -> bool {
    let line = text[..at.start_byte]
        .rsplit('\n')
        .next()
        .unwrap_or_default();
    let statement = line.trim_start();
    let is_followed = text[at.end_byte..].trim_start().starts_with('.');
    !statement.contains(';') && (statement.starts_with("package ") || (statement.starts_with("import ") && is_followed))
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, Language, WorkspacePath, leave_out};
    use crate::workspace::{Candidate, examine, occurrence_at};

    const SOURCE: &str = "package docs.adapt;\n\nimport docs.adapt.Other;\nimport static docs.Tools.adapt;\n\nclass Dog {\n  class adapt {}\n  void adapt() { Tools.adapt(); }\n}\n";

    fn lines_left(declared: &str) -> Vec<u32> {
        let file = WorkspacePath::parse("docs/adapt/Dog.java").expect("a path");
        let read = examine(SOURCE.to_owned(), &file, "adapt").expect("a candidate");
        let start = SOURCE.find(declared).expect("a declaration") + declared.len();
        let declaration = occurrence_at(SOURCE, start, start + "adapt".len()).expect("a place");
        let mut candidates: BTreeMap<WorkspacePath, Candidate> = BTreeMap::from([(file.clone(), read)]);
        leave_out((Language::Java, &file), &[declaration], &mut candidates);
        candidates[&file]
            .occurrences
            .iter()
            .map(|at| at.position.line.get())
            .collect()
    }

    #[test]
    fn a_package_is_no_place_of_a_method_that_shares_its_name() {
        assert_eq!(lines_left("void "), [4, 7, 8, 8]);
    }

    #[test]
    fn a_part_of_an_import_can_name_a_type() {
        assert_eq!(lines_left("class Dog {\n  class "), [1, 3, 4, 7, 8, 8]);
    }
}
