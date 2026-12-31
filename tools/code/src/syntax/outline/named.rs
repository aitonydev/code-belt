//! The places of an outline that declare a name: the last part names the declaration, and the
//! parts before it name its holders from the outside inwards, as `Rack.Utils.clean_path_info`.

use super::super::{Declared, Symbol};
use super::{Item, Outline};

impl Outline {
    /// Every item that declares `name`, in the order of position. A member's symbol is told apart
    /// by the item that holds it, so one name in two classes selects two symbols.
    pub(crate) fn declared(&self, name: &[String]) -> Vec<Declared> {
        let Some((wanted, holders)) = name.split_last() else {
            return Vec::new();
        };
        let mut found = Vec::new();
        collect(
            &self.items,
            &mut Vec::new(),
            None,
            (wanted, holders),
            &mut found,
        );
        found.sort_by_key(|declared| declared.start);
        found
    }
}

fn collect<'i>(
    items: &'i [Item],
    path: &mut Vec<&'i str>,
    holder: Option<&Item>,
    (wanted, holders): (&str, &[String]),
    found: &mut Vec<Declared>,
) {
    for item in items {
        if item.name == wanted
            && item.declares_its_name(holder, holders)
            && path.ends_with(&holders.iter().map(String::as_str).collect::<Vec<_>>())
        {
            let symbol = holder.map_or(Symbol::Bound { scope: 0 }, |holder| Symbol::Member {
                holder: u32::try_from(holder.start).unwrap_or(u32::MAX),
                is_static: false,
            });
            found.push(Declared { start: item.start, end: item.end, symbol });
        }
        path.push(&item.name);
        collect(&item.members, path, Some(item), (wanted, holders), found);
        path.pop();
    }
}

impl Item {
    /// Whether the item declares the name it bears where it stands. A Java constructor bears its
    /// type's name, and the name alone names the type; an implementation item holds members of a
    /// type declared elsewhere, and declares no type.
    fn declares_its_name(&self, holder: Option<&Self>, holders: &[String]) -> bool {
        let constructor = holders.is_empty() && holder.is_some_and(|holder| holder.name == self.name);
        !constructor && self.kind != code_contract::SymbolKind::Implementation
    }
}
