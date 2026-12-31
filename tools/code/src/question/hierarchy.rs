//! The type hierarchy of one named type, asked of the provider of its language. A provider that
//! does not offer the hierarchy gives an incomplete answer that names the capability, with no list.

use std::time::Duration;

use ait_core::Outcome;
use code_contract::{
    Gap, HierarchyKind, HierarchyType, ProviderStage, Refusal, ShowAnswer, ShowOutcome, SymbolName, TypeHierarchy,
    WorkspacePath,
};

use super::show::Subject;
use super::{Ending, declarations, not_found};
use crate::Code;
use crate::provider::{HierarchyFailure, TypeHierarchyFacts, TypeItem, TypeKind};
use crate::workspace;

impl Code {
    /// The supertypes and the subtypes of the named type, at its first declaration.
    pub(crate) fn show_hierarchy(&self, subject: Subject<'_>, load_bound: Duration) -> Result<ShowOutcome, Ending> {
        let name = subject.name.ok_or(Refusal::SymbolTargetRequired {})?;
        let file = subject.file;
        let language = workspace::source_language(file)?;
        let text = workspace::target_text(&self.workspace, file)?;
        let at = declarations(file, language, &text, name, subject.line)?
            .into_iter()
            .next()
            .ok_or_else(|| not_found(file, name))?;
        let mut provider = self.lease(language, load_bound, &|| false)?;
        let asked = provider.type_hierarchy(file, &at, &|| false);
        let fit = !matches!(
            asked,
            Err(HierarchyFailure::Refused(_) | HierarchyFailure::Cancelled)
        );
        provider.give_back(fit);
        match asked {
            Ok(facts) => Ok(answered(name, facts)),
            Err(HierarchyFailure::Unsupported { provider }) => Ok(unsupported(name, provider)),
            Err(HierarchyFailure::Refused(detail)) => Err(Ending::Refused(Refusal::ProviderFailed {
                stage: ProviderStage::Request,
                detail,
            })),
            Err(HierarchyFailure::Cancelled) => Err(Ending::Cancelled),
        }
    }
}

fn answered(name: &SymbolName, facts: TypeHierarchyFacts) -> ShowOutcome {
    let gaps = not_placed(facts.outside_workspace, facts.unplaced);
    let hierarchy = TypeHierarchy {
        supertypes: facts.supertypes.into_iter().map(hierarchy_type).collect(),
        subtypes: facts.subtypes.into_iter().map(hierarchy_type).collect(),
    };
    Outcome::settle(
        ShowAnswer::Hierarchy { symbol: name.clone(), hierarchy: Some(hierarchy) },
        1,
        gaps,
    )
}

/// One gap for each type that the provider named outside the workspace, and one for each type
/// whose name is not at the place the provider gave in its file.
fn not_placed(outside: u32, unplaced: Vec<WorkspacePath>) -> Vec<Gap> {
    let outside = (0..outside)
        .map(|_| Gap::HierarchyNotPlaced { file: None, reason: "the provider named it outside the workspace".to_owned() });
    let unplaced = unplaced.into_iter().map(|file| Gap::HierarchyNotPlaced {
        file: Some(file),
        reason: "its name is not at the place the provider gave".to_owned(),
    });
    outside.chain(unplaced).collect()
}

fn unsupported(name: &SymbolName, provider: &'static str) -> ShowOutcome {
    Outcome::settle(
        ShowAnswer::Hierarchy { symbol: name.clone(), hierarchy: None },
        1,
        vec![Gap::CapabilityUnavailable {
            provider: provider.to_owned(),
            capability: "the type hierarchy".to_owned(),
            reason: "its answer to initialize has no typeHierarchyProvider".to_owned(),
        }],
    )
}

fn hierarchy_type(item: TypeItem) -> HierarchyType {
    HierarchyType { name: item.name, kind: hierarchy_kind(item.kind), span: item.selection }
}

const fn hierarchy_kind(kind: TypeKind) -> HierarchyKind {
    match kind {
        TypeKind::Class => HierarchyKind::Class,
        TypeKind::Interface => HierarchyKind::Interface,
        TypeKind::Struct => HierarchyKind::Struct,
        TypeKind::Enum => HierarchyKind::Enum,
        TypeKind::Other => HierarchyKind::Other,
    }
}
