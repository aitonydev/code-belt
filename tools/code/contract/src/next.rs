//! One executable follow-up that obtains what an answer omitted: source, or the rest of a list.
use crate::{Selector, Show, SymbolName, WorkspacePath};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::num::NonZeroU32;

/// Execute `command` in the same workspace, writing `request` as JSON to its standard input.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Next {
    pub gap: String,
    pub command: Vec<String>,
    pub request: Show,
}

impl Next {
    pub fn source(file: &WorkspacePath, name: &SymbolName, line: Option<NonZeroU32>) -> Self {
        Self {
            gap: "the full source of the selected declarations is not included in this answer".to_owned(),
            command: code_command(),
            request: Show {
                target: Selector::Symbol { file: file.clone(), name: name.clone(), line },
                text: None,
                hierarchy: false,
                budget: None,
                after_line: None,
                after_file: None,
                continuation: None,
            },
        }
    }

    /// The request that continues an answer whose inlined lists did not fit its budget. `request`
    /// is the request of the answer with the place where it resumes.
    pub fn rest(request: Show) -> Self {
        Self {
            gap: "the rest of the inlined lists is not included in this answer".to_owned(),
            command: code_command(),
            request,
        }
    }
}

fn code_command() -> Vec<String> {
    ["code-belt", "show", "--request", "-", "--json"]
        .map(str::to_owned)
        .to_vec()
}
