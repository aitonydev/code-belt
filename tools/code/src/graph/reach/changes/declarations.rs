//! The declarations of a file, compared by their tokens, so that formatting alone is not a change.
//! Each declaration has a shape: its signature, its body and its visibility, each hashed from its
//! tokens. A declaration is then added, removed, renamed, moved or changed in one of those parts.

mod outlined;
mod rust;
mod typescript;

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use code_contract::{ChangedDeclaration, Declaration, DeclarationChange, Gap, Origin, SymbolName, WorkspacePath};

use crate::provider::Language;
use crate::workspace;

/// One file as it is read: its path, its text and its language.
pub(super) struct Written<'a> {
    pub file: &'a WorkspacePath,
    pub text: &'a str,
    pub language: Language,
}

#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct Shape {
    pub signature: blake3::Hash,
    pub body: blake3::Hash,
    pub visibility: String,
}

pub(super) struct Item {
    name: SymbolName,
    declaration: Declaration,
    shape: Shape,
    origin: Origin,
}

type Inventory = BTreeMap<SymbolName, Vec<Item>>;

impl Written<'_> {
    /// Every declaration of the file, each selected and not changed.
    pub(super) fn selected(&self) -> Result<Vec<ChangedDeclaration>, Gap> {
        Ok(self
            .inventory()?
            .into_values()
            .flatten()
            .map(|item| item.changed(DeclarationChange::Selected {}))
            .collect())
    }

    fn inventory(&self) -> Result<Inventory, Gap> {
        let items = match self.language {
            Language::TypeScript => typescript::items(self),
            Language::Rust => rust::items(self),
            Language::Python | Language::Go | Language::Java | Language::Ruby => outlined::items(self),
        };
        let items = items.ok_or_else(|| Gap::UnparsedFile { file: self.file.clone(), origin: self.origin() })?;
        let mut by_name = BTreeMap::<_, Vec<_>>::new();
        for item in items {
            by_name.entry(item.name.clone()).or_default().push(item);
        }
        Ok(by_name)
    }

    fn origin(&self) -> Origin {
        crate::syntax::origin_for(self.file)
    }
}

impl Item {
    fn changed(self, change: DeclarationChange) -> ChangedDeclaration {
        ChangedDeclaration { name: self.name, declaration: self.declaration, change, origin: self.origin }
    }
}

/// The declaration changes that turn the `before` file into the `after` file. A missing side is
/// an empty file, so every declaration of an added or deleted file is added or removed.
pub(super) fn between(before: Option<&Written<'_>>, after: Option<&Written<'_>>) -> Result<Vec<ChangedDeclaration>, Gap> {
    let older = before
        .map(Written::inventory)
        .transpose()?
        .unwrap_or_default();
    let mut newer = after
        .map(Written::inventory)
        .transpose()?
        .unwrap_or_default();
    let mut changed = Vec::new();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for (name, originals) in older {
        let current = newer.remove(&name).unwrap_or_default();
        compare_group(originals, current, &mut changed, &mut removed, &mut added);
    }
    added.extend(newer.into_values().flatten());
    finish_unpaired(removed, added, &mut changed);
    changed.sort_by(|a, b| a.declaration.span.cmp(&b.declaration.span));
    Ok(changed)
}

/// Pairs the declarations of one name in order. A pair that differs is changed; an unpaired
/// declaration is added or removed.
fn compare_group(
    originals: Vec<Item>,
    current: Vec<Item>,
    changed: &mut Vec<ChangedDeclaration>,
    removed: &mut Vec<Item>,
    added: &mut Vec<Item>,
) {
    let mut originals = originals.into_iter();
    for current in current {
        let Some(old) = originals.next() else {
            added.push(current);
            continue;
        };
        if let Some(change) = difference(&old, &current) {
            changed.push(current.changed(change));
        }
    }
    removed.extend(originals);
}

/// The first part that differs between two declarations of one name, in the order that names it:
/// a move, then visibility, then the signature, then the body.
fn difference(old: &Item, current: &Item) -> Option<DeclarationChange> {
    let old_file = old.declaration.span.file();
    if old_file != current.declaration.span.file() {
        Some(DeclarationChange::Moved { from: old_file.clone() })
    } else if old.shape.visibility != current.shape.visibility {
        Some(DeclarationChange::VisibilityChanged {})
    } else if old.shape.signature != current.shape.signature {
        Some(DeclarationChange::SignatureChanged {})
    } else if old.shape.body != current.shape.body {
        Some(DeclarationChange::BodyChanged {})
    } else {
        None
    }
}

/// A removed and an added declaration with the same shape are a rename, when the shape is unique
/// on both sides. Anything else is a removal or an addition.
fn finish_unpaired(mut removed: Vec<Item>, added: Vec<Item>, changed: &mut Vec<ChangedDeclaration>) {
    let mut shapes = HashMap::new();
    for item in &added {
        *shapes.entry(item.shape.clone()).or_insert(0) += 1;
    }
    for item in added {
        let unique = shapes.get(&item.shape) == Some(&1);
        let renamed = unique.then(|| unique_rename(&item, &removed)).flatten();
        let change = renamed.map_or(DeclarationChange::Added {}, |index| {
            DeclarationChange::Renamed { from: removed.remove(index).name }
        });
        changed.push(item.changed(change));
    }
    changed.extend(
        removed
            .into_iter()
            .map(|item| item.changed(DeclarationChange::Removed {})),
    );
}

fn unique_rename(item: &Item, removed: &[Item]) -> Option<usize> {
    let mut matching = removed
        .iter()
        .enumerate()
        .filter(|(_, old)| old.shape == item.shape);
    let (index, _) = matching.next()?;
    matching.next().is_none().then_some(index)
}

/// One declaration, located at its name in the file and carrying its shape.
fn item_at(input: &Written<'_>, name: SymbolName, range: Range<usize>, shape: Shape) -> Option<Item> {
    let place = workspace::occurrence_at(input.text, range.start, range.end).ok()?;
    let declaration = Declaration { span: place.span(input.file).ok()?, line_text: place.line_text };
    Some(Item { name, declaration, shape, origin: input.origin() })
}

/// The hash of the tokens inside `range`, leaving out the tokens that start inside `omit` and a
/// first token equal to `prefix`. Formatting never reaches the hash: only token text does.
fn tokens_hash(text: &str, tokens: &[Range<usize>], range: Range<usize>, omit: Range<usize>, prefix: &str) -> blake3::Hash {
    let offset = tokens.partition_point(|token| token.start < range.start);
    let mut hasher = blake3::Hasher::new();
    let mut tokens = tokens
        .iter()
        .skip(offset)
        .take_while(|token| token.end <= range.end)
        .filter(|token| !omit.contains(&token.start))
        .filter_map(|token| text.get(token.clone()));
    if let Some(first) = tokens.next().filter(|first| *first != prefix) {
        hash_token(&mut hasher, first);
    }
    for token in tokens {
        hash_token(&mut hasher, token);
    }
    hasher.finalize()
}

fn hash_token(hasher: &mut blake3::Hasher, token: &str) {
    hasher.update(&token.len().to_le_bytes());
    hasher.update(token.as_bytes());
}
