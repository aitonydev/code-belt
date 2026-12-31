//! Go declares a method outside its type, so the outline places each method under the type its
//! receiver names; `Type.method` then names it. A type declared in another file is stood for by an
//! implementation item, as a Rust `impl` is, which holds the method and declares nothing.

use code_contract::SymbolKind;

use crate::syntax::outline::Item;

/// The items of a Go file, with each method moved under the type of its receiver, or under an
/// implementation item named for it when the type is declared in another file.
pub(super) fn held(text: &str, items: Vec<Item>) -> Vec<Item> {
    let (methods, mut kept): (Vec<Item>, Vec<Item>) = items
        .into_iter()
        .partition(|item| item.kind == SymbolKind::Method && receiver(&item.head).is_some());
    for method in methods {
        let holder = receiver(&method.head).and_then(|name| kept.iter_mut().find(|item| item.name == name));
        match (holder, receiver(&method.head)) {
            (Some(holder), _) => holder.members.push(method),
            (None, Some(name)) => kept.push(Item {
                name: name.to_owned(),
                start: spelled_at(text, &method, name),
                end: spelled_at(text, &method, name) + name.len(),
                kind: SymbolKind::Implementation,
                exported: name.starts_with(char::is_uppercase),
                head: String::new(),
                detail: None,
                node: method.node,
                members: vec![method],
                tags: Vec::new(),
                sources: None,
            }),
            (None, None) => kept.push(method),
        }
    }
    kept.sort_by_key(|item| item.start);
    kept
}

/// Where the receiver of `method` spells the name of its type: the place that stands for a type
/// declared in another file. The method's own name, when the receiver cannot be read.
fn spelled_at(text: &str, method: &Item, name: &str) -> usize {
    let start = method.node.0;
    let receiver = text
        .get(start..)
        .and_then(|rest| rest.get(..rest.find(')')?));
    receiver
        .and_then(|receiver| receiver.rfind(name))
        .map_or(method.start, |at| start + at)
}

/// The type named by the receiver of `func (s *Set[T]) Name(...)`: `Set`.
fn receiver(head: &str) -> Option<&str> {
    let inside = head.strip_prefix("func")?.trim_start().strip_prefix('(')?;
    let inside = inside.get(..inside.find(')')?)?;
    let typed = inside.split('[').next()?.split_whitespace().last()?;
    Some(typed.trim_start_matches('*')).filter(|name| !name.is_empty())
}
