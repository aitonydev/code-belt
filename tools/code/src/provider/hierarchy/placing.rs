//! The placing of the items of one answer: each item at its selection in the text of its file.

use std::collections::HashMap;

use code_contract::WorkspacePath;
use lsp_types::TypeHierarchyItem;

use super::{TypeItem, TypeKind};
use crate::provider::Provider;
use crate::provider::text::{Lines, span_of};
use crate::workspace;

/// The items of one answer, placed as they arrive. The text of each file is read once.
#[derive(Default)]
pub(super) struct Placing {
    pub(super) outside_workspace: u32,
    pub(super) unplaced: Vec<WorkspacePath>,
    texts: HashMap<WorkspacePath, Option<String>>,
}

impl Placing {
    pub(super) fn items(&mut self, provider: &Provider, items: Vec<TypeHierarchyItem>) -> Vec<TypeItem> {
        items
            .into_iter()
            .filter_map(|item| self.item(provider, item))
            .collect()
    }

    /// The item at its selection. An item outside the workspace is counted; an item whose
    /// selection cannot be placed in the text of its file is recorded by that file.
    fn item(&mut self, provider: &Provider, item: TypeHierarchyItem) -> Option<TypeItem> {
        let Ok(file) = provider.file_of(&item.uri) else {
            self.outside_workspace += 1;
            return None;
        };
        let text = self
            .texts
            .entry(file.clone())
            .or_insert_with(|| workspace::text(&provider.root, &file).ok());
        let selection = text
            .as_deref()
            .and_then(|text| span_of(&file, &Lines::of(text), item.selection_range));
        if let Some(selection) = selection {
            Some(TypeItem { name: item.name, kind: TypeKind::of(item.kind), selection })
        } else {
            self.unplaced.push(file);
            None
        }
    }
}
