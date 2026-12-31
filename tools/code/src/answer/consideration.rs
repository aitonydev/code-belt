//! What a change of a symbol must take care of, read from its references.

use std::collections::HashSet;

use code_contract::{Consideration, FileRole, Reference, Usage, WorkspacePath};

/// What a change of the symbol must take care of, read from its references in their order:
/// each re-export, the first binding of each local alias, and each generated file.
pub(super) fn take_care(references: &[Reference]) -> Vec<Consideration> {
    let mut care = Care::default();
    for reference in references {
        care.note(reference);
    }
    care.found
}

/// What `take_care` has found so far, with the aliases and generated files already noted.
#[derive(Default)]
struct Care {
    found: Vec<Consideration>,
    aliases: HashSet<String>,
    generated: HashSet<WorkspacePath>,
}

impl Care {
    /// Notes what one reference adds.
    pub(super) fn note(&mut self, reference: &Reference) {
        let at = || reference.span.clone();
        if reference.usage == Usage::ReExport {
            self.found.push(Consideration::ReExport { at: at() });
        }
        if let Some(name) = &reference.alias
            && self.aliases.insert(name.clone())
        {
            self.found
                .push(Consideration::Alias { name: name.clone(), at: at() });
        }
        let file = reference.span.file();
        if reference.role == FileRole::Generated && self.generated.insert(file.clone()) {
            self.found
                .push(Consideration::GeneratedFile { file: file.clone() });
        }
    }
}
