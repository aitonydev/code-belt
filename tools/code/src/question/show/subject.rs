//! The subject of a `show` request that names a file, a folder or a symbol: the path, and the symbol
//! and the line when the request names one. A snippet has no subject, because it has no file.

use std::num::NonZeroU32;

use code_contract::{Selector, SymbolName, WorkspacePath};

/// What a request of `show` asks about in the workspace.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Subject<'a> {
    /// The file, or the folder of a folder request.
    pub(crate) file: &'a WorkspacePath,
    /// The symbol that the file declares with this name, when the request names one.
    pub(crate) name: Option<&'a SymbolName>,
    /// The line of the declaration that is meant, when the name selects several symbols.
    pub(crate) line: Option<NonZeroU32>,
}

impl<'a> Subject<'a> {
    /// The subject of a target that names a file, a folder or a symbol. Any other target has none.
    pub(crate) const fn of(target: &'a Selector) -> Option<Self> {
        let (file, name, line) = match target {
            Selector::Symbol { file, name, line } => (file, Some(name), *line),
            Selector::File { file } => (file, None, None),
            Selector::Folder { folder } => (folder, None, None),
            Selector::Place { .. } | Selector::Anchor { .. } | Selector::Span { .. } | Selector::Snippet { .. } => return None,
        };
        Some(Self { file, name, line })
    }
}
