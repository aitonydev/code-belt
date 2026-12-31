//! The type hierarchy of one type: the supertypes and the subtypes that the server names, each
//! placed at its name in the workspace. A server that does not offer the hierarchy is not asked.

mod placing;

use code_contract::{Span, WorkspacePath};
use lsp_types::request::{TypeHierarchyPrepare, TypeHierarchySubtypes, TypeHierarchySupertypes};
use lsp_types::{
    PartialResultParams, SymbolKind, TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams,
    TypeHierarchySupertypesParams, WorkDoneProgressParams,
};

use super::Provider;
use super::failure::{Failure, replay_modified};
use crate::session::NoAnswer;
use crate::workspace::{self, Occurrence};
use placing::Placing;

/// The kind of a type. The four kinds that a language names keep their own kind; every other
/// kind of the protocol is `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypeKind {
    Class,
    Interface,
    Struct,
    Enum,
    Other,
}

impl TypeKind {
    const fn of(kind: SymbolKind) -> Self {
        match kind {
            SymbolKind::CLASS => Self::Class,
            SymbolKind::INTERFACE => Self::Interface,
            SymbolKind::STRUCT => Self::Struct,
            SymbolKind::ENUM => Self::Enum,
            _ => Self::Other,
        }
    }
}

/// One type of the hierarchy, placed at its selection: the name the server gives it, in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TypeItem {
    pub(crate) name: String,
    pub(crate) kind: TypeKind,
    pub(crate) selection: Span,
}

/// The answer of one hierarchy question.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TypeHierarchyFacts {
    pub(crate) supertypes: Vec<TypeItem>,
    pub(crate) subtypes: Vec<TypeItem>,
    /// Items that the server named outside the workspace. They are counted, never listed.
    pub(crate) outside_workspace: u32,
    /// The files of items inside the workspace whose name could not be placed in their text.
    pub(crate) unplaced: Vec<WorkspacePath>,
}

/// Why a hierarchy question has no answer of its own.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HierarchyFailure {
    /// The provider does not offer the type hierarchy, so it was not asked.
    Unsupported {
        provider: &'static str,
    },
    Refused(String),
    Cancelled,
}

impl From<Failure> for HierarchyFailure {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Cancelled => Self::Cancelled,
            Failure::Refused(refusal) | Failure::Transient(refusal) => Self::Refused(refusal.to_string()),
        }
    }
}

impl From<NoAnswer> for HierarchyFailure {
    fn from(none: NoAnswer) -> Self {
        match none {
            NoAnswer::Stopped => Self::Cancelled,
            NoAnswer::Failed(_, detail) => Self::Refused(detail),
        }
    }
}

impl Provider {
    /// The supertypes and the subtypes of the type at `at`. The first type that the server
    /// prepares at the place is the one asked about.
    pub(crate) fn type_hierarchy(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<TypeHierarchyFacts, HierarchyFailure> {
        if !self.offers_type_hierarchy() {
            return Err(HierarchyFailure::Unsupported { provider: self.profile.name });
        }
        let text = workspace::text(&self.root, file).map_err(HierarchyFailure::Refused)?;
        self.open(file, &text, stop)?;
        let place = self.place(file, at)?;
        let prepared = replay_modified(|| {
            self.session.request::<TypeHierarchyPrepare>(
                TypeHierarchyPrepareParams {
                    text_document_position_params: place.clone(),
                    work_done_progress_params: WorkDoneProgressParams::default(),
                },
                stop,
            )
        })?;
        let item = prepared
            .and_then(|items| items.into_iter().next())
            .ok_or_else(|| HierarchyFailure::Refused("the provider names no type at this place".to_owned()))?;
        let supertypes = self.related::<TypeHierarchySupertypes>(
            || TypeHierarchySupertypesParams {
                item: item.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            },
            stop,
        )?;
        let subtypes = self.related::<TypeHierarchySubtypes>(
            || TypeHierarchySubtypesParams {
                item: item.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            },
            stop,
        )?;
        let mut placing = Placing::default();
        let supertypes = placing.items(self, supertypes);
        let subtypes = placing.items(self, subtypes);
        Ok(TypeHierarchyFacts {
            supertypes,
            subtypes,
            outside_workspace: placing.outside_workspace,
            unplaced: placing.unplaced,
        })
    }

    /// The items that the server names for the question `R`. A null answer is the protocol's way
    /// of saying there are none.
    fn related<R>(
        &mut self,
        params: impl Fn() -> R::Params,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<TypeHierarchyItem>, HierarchyFailure>
    where
        R: lsp_types::request::Request<Result = Option<Vec<TypeHierarchyItem>>>,
    {
        Ok(replay_modified(|| self.session.request::<R>(params(), stop))?.unwrap_or_default())
    }
}

#[cfg(test)]
#[path = "hierarchy_tests.rs"]
mod tests;
