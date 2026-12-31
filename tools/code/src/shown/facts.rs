//! What the syntax of one file says about a place in it: what a reference there does with the
//! symbol, and the declaration that holds it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use code_contract::{Holder, SymbolName, Usage, WorkspacePath};

use super::text::Text;
use crate::provider::Language;
use crate::syntax::outline::{self, Outline};
use crate::syntax::recent::Recent;
use crate::syntax::{rust, usage};

/// Facts take about the bytes of their text, so a question about a name that a thousand files spell
/// finds all of them again.
const KEPT_FACTS_BYTES: u64 = 64 * 1024 * 1024;

/// What the syntax of one file says about a place in it: what a reference there does with the
/// symbol, and the declaration that holds it.
pub(crate) struct PlaceFacts {
    usages: HashMap<usize, Usage>,
    /// Each declaration outside the bodies of functions, with its bytes.
    holders: Vec<((usize, usize), Holder)>,
}

impl PlaceFacts {
    /// The facts of a file, kept while its text is the same. `None`: it could not be parsed.
    pub(crate) fn of(file: &WorkspacePath, text: &str) -> Option<Arc<Self>> {
        static FACTS: LazyLock<Recent<WorkspacePath, Option<Arc<PlaceFacts>>>> =
            LazyLock::new(|| Recent::within(KEPT_FACTS_BYTES));
        FACTS.of(text, file.clone(), || Self::read(file, text).map(Arc::new))
    }

    /// Reads a file. `None`: it could not be parsed.
    pub(crate) fn read(file: &WorkspacePath, text: &str) -> Option<Self> {
        let (outline, usages) = match Language::of(Path::new(file.as_str()))? {
            Language::TypeScript => (outline::outline(text, file)?, usage::usages(text, file)?),
            Language::Rust => (outline::outline(text, file)?, rust::usages(text)?),
            Language::Python | Language::Go | Language::Java | Language::Ruby => (
                outline::outline(text, file)?,
                crate::syntax::tagged_usages(text, file)?,
            ),
        };
        Some(Self::new(file, text, &outline, usages))
    }

    /// The facts of a file from its outline and its syntax usages.
    pub(crate) fn new(file: &WorkspacePath, text: &str, outline: &Outline, usages: HashMap<usize, Usage>) -> Self {
        let lines = Text::new(file, text);
        let holders = outline
            .walk()
            .into_iter()
            .filter_map(|(name, item)| {
                let name = SymbolName::new(name.into_iter().map(str::to_owned).collect()).ok()?;
                let holder = Holder { name, kind: item.kind, lines: lines.lines(item.node) };
                Some((item.node, holder))
            })
            .collect();
        Self { usages, holders }
    }

    /// The facts of a file that says nothing: every place is used in another way, in no holder.
    pub(crate) fn none() -> Self {
        Self { usages: HashMap::new(), holders: Vec::new() }
    }

    /// The usage of the identifier that starts at a byte; `other` when no node names it.
    pub(crate) fn usage_at(&self, byte: usize) -> Usage {
        self.usages.get(&byte).copied().unwrap_or(Usage::Other)
    }

    /// The innermost declaration whose bytes hold a byte. None: the top level of the file.
    pub(crate) fn holder_at(&self, byte: usize) -> Option<Holder> {
        self.holders
            .iter()
            .filter(|((start, end), _)| *start <= byte && byte < *end)
            .min_by_key(|((start, end), _)| end - start)
            .map(|(_, holder)| holder.clone())
    }
}
