//! What the text of a file says that a name stands for: the item that its module declares or
//! imports, or the path in front of it. rust-analyzer gives no definition in the body of a macro and
//! in code that a build leaves out, and there the text is the only witness.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use tree_sitter::{Node, Tree};

use super::super::tree::{ancestors, nodes};
use super::uses::{Use, uses, word};

const CRATES: [&str; 3] = ["std", "core", "alloc"];

/// The modules written inside a file, from its own module down.
pub(crate) type Inline = Vec<String>;

/// What a name stands for.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Stands {
    /// The item whose name starts at this byte of the file.
    Item(usize),
    /// What the `use` of this path brings in. `at` is where the leaf of the `use` spells its last
    /// segment.
    Import { path: Vec<String>, at: usize },
    /// The end of this path, which leads out of the file's own module.
    Path(Vec<String>),
}

/// The names of one file.
pub(crate) struct Names<'t> {
    tree: Tree,
    text: &'t str,
}

#[derive(Default)]
pub(crate) struct RenamedImports(BTreeMap<String, Vec<Rename>>);

struct Rename {
    local: String,
    block: Option<(usize, usize)>,
}

impl RenamedImports {
    /// A module can expose a private import to another source file in a child module.
    pub(crate) fn module_aliases(&self, name: &str) -> impl Iterator<Item = &str> {
        self.0
            .get(name)
            .into_iter()
            .flatten()
            .filter(|rename| rename.block.is_none())
            .map(|rename| rename.local.as_str())
    }

    /// Follow block-local imports only where the preceding binding could be in scope.
    pub(crate) fn block_aliases(&self, name: &str) -> BTreeMap<&str, BTreeSet<(usize, usize)>> {
        let mut pending: Vec<_> = self.renames_in(name, (0, usize::MAX)).collect();
        let mut found = BTreeMap::<_, BTreeSet<_>>::new();
        while let Some((local, block)) = pending.pop() {
            if found.entry(local).or_default().insert(block) {
                pending.extend(self.renames_in(local, block));
            }
        }
        found
    }

    fn renames_in(&self, name: &str, (start, end): (usize, usize)) -> impl Iterator<Item = (&str, (usize, usize))> {
        self.0
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(move |rename| {
                let block = rename.block?;
                (start <= block.0 && block.1 <= end).then_some((rename.local.as_str(), block))
            })
    }
}

impl<'t> Names<'t> {
    pub(crate) fn read(text: &'t str) -> Option<Self> {
        Some(Self { tree: super::parse(text)?, text })
    }

    /// A bare function in a self-contained module cannot name another
    /// module's import. Keep qualified uses, imports, macros, attributes and
    /// nested modules for the compiler, including inactive configurations.
    pub(crate) fn declares_only_local_function(&self, name: &str) -> bool {
        let root = self.tree.root_node();
        let external = nodes(root).any(|node| {
            matches!(
                node.kind(),
                "use_declaration"
                    | "mod_item"
                    | "attribute_item"
                    | "inner_attribute_item"
                    | "macro_invocation"
                    | "macro_definition"
                    | "scoped_identifier"
                    | "scoped_type_identifier"
            )
        });
        !external
            && self
                .items(name)
                .any(|node| node.kind() == "function_item" && node.parent() == Some(root))
    }

    /// Candidate spellings only. The compiler must confirm the binding at each use.
    pub(crate) fn renamed_imports(&self) -> RenamedImports {
        let mut found = RenamedImports::default();
        for (declaration, leaf) in self.use_leaves().chain(self.literal_macro_imports()) {
            let Some((_, original)) = leaf.source() else {
                continue;
            };
            let Some(local) = leaf
                .local
                .as_ref()
                .filter(|local| *local != original && *local != "_")
            else {
                continue;
            };
            let block = declaration
                .parent()
                .filter(|node| node.kind() == "block")
                .map(|node| (node.start_byte(), node.end_byte()));
            found
                .0
                .entry(original.to_owned())
                .or_default()
                .push(Rename { local: local.clone(), block });
        }
        found
    }

    /// What the name at these bytes stands for, and the module of the file that holds it.
    pub(crate) fn at(&self, name: &Range<usize>) -> Option<(Inline, Stands)> {
        let place = self
            .tree
            .root_node()
            .descendant_for_byte_range(name.start, name.end)?;
        let inline = self.module_of(place);
        let spelled = self.text.get(name.clone())?.to_owned();
        if let Some((_, leaf)) = self
            .imports()
            .find(|(_, leaf)| leaf.range.contains(&name.start))
        {
            let end = leaf.path.iter().rposition(|segment| *segment == spelled)?;
            return Some((inline, Stands::Path(leaf.path.get(..=end)?.to_vec())));
        }
        let mut path = self.path_before(name.start)?;
        if path.is_empty() {
            // A local variable can take a name that starts with a small letter.
            spelled.starts_with(char::is_uppercase).then_some(())?;
            let stands = self.bound(&inline, &spelled)?;
            return Some((inline, stands));
        }
        path.push(spelled);
        Some((inline.clone(), Stands::Path(self.expanded(&inline, path))))
    }

    /// What a module of the file binds a name to: its one item or import of that name, or what its
    /// parent binds when it takes every name of the parent.
    pub(crate) fn bound(&self, inline: &[String], name: &str) -> Option<Stands> {
        if self.is_a_parameter(name) {
            return None;
        }
        let items = self
            .items(name)
            .filter(|item| self.module_of(*item) == inline)
            .filter_map(|item| item.child_by_field_name("name"))
            .map(|item| Stands::Item(item.start_byte()));
        let imports = self
            .imports()
            .filter(|(module, leaf)| module == inline && leaf.local.as_deref() == Some(name))
            .map(|(_, leaf)| self.import(leaf));
        let mut found = items.chain(imports);
        match (found.next(), found.next()) {
            (Some(one), None) => Some(one),
            (None, _) if self.takes_all_of_its_parent(inline) => self.bound(inline.split_last()?.1, name),
            _ => None,
        }
    }

    /// The start of the variant `name` of each enum of the file that is called `of`.
    pub(crate) fn variants(&self, of: &str, name: &str) -> Vec<usize> {
        self.items(of)
            .filter(|item| item.kind() == "enum_item")
            .flat_map(nodes)
            .filter(|node| node.kind() == "enum_variant")
            .filter_map(|variant| variant.child_by_field_name("name"))
            .filter(|variant| word(*variant, self.text) == name)
            .map(|variant| variant.start_byte())
            .collect()
    }

    /// Whether the file writes this module inside itself.
    pub(crate) fn declares_module(&self, inline: &[String]) -> bool {
        inline.split_last().is_some_and(|(name, parent)| {
            self.items(name)
                .any(|item| item.kind() == "mod_item" && self.module_of(item) == parent)
        })
    }

    fn items(&self, name: &str) -> impl Iterator<Item = Node<'_>> {
        nodes(self.tree.root_node()).filter(move |node| {
            node.kind().ends_with("_item")
                && node
                    .child_by_field_name("name")
                    .is_some_and(|item| word(item, self.text) == name)
        })
    }

    /// Each path that the file imports, with the module that imports it.
    fn imports(&self) -> impl Iterator<Item = (Inline, Use)> {
        self.use_declarations().flat_map(|(declaration, argument)| {
            let module = self.module_of(declaration);
            uses(argument, self.text)
                .into_iter()
                .map(move |leaf| (module.clone(), leaf))
        })
    }

    /// A macro arm is a token tree, not a Rust item list. Parse literal
    /// imports with the ordinary Rust reader. This only suggests spellings:
    /// neither expansion nor a binding is inferred from a macro definition.
    fn literal_macro_imports(&self) -> impl Iterator<Item = (Node<'_>, Use)> {
        nodes(self.tree.root_node())
            .filter(|node| node.kind() == "macro_rule")
            .filter_map(|rule| {
                let body = rule.child_by_field_name("right")?;
                let items = self
                    .text
                    .get(body.start_byte() + 1..body.end_byte().checked_sub(1)?)?;
                let parsed = Names::read(items)?;
                let leaves = parsed
                    .use_leaves()
                    .map(|(_, leaf)| (rule, leaf))
                    .collect::<Vec<_>>();
                Some(leaves)
            })
            .flatten()
    }

    fn use_leaves(&self) -> impl Iterator<Item = (Node<'_>, Use)> {
        self.use_declarations().flat_map(|(node, argument)| {
            uses(argument, self.text)
                .into_iter()
                .map(move |leaf| (node, leaf))
        })
    }

    fn use_declarations(&self) -> impl Iterator<Item = (Node<'_>, Node<'_>)> {
        nodes(self.tree.root_node())
            .filter(|node| node.kind() == "use_declaration")
            .filter_map(|node| Some((node, node.child_by_field_name("argument")?)))
    }

    fn import(&self, leaf: Use) -> Stands {
        let last = leaf.path.last().map_or("", String::as_str);
        let spelled = self.text.get(leaf.range.clone()).unwrap_or_default();
        let end = spelled.find(" as ").unwrap_or(spelled.len());
        let within = spelled
            .get(..end)
            .and_then(|path| path.rfind(last))
            .unwrap_or_default();
        Stands::Import { at: leaf.range.start + within, path: leaf.path }
    }

    /// The path with its first segment replaced by the path that the module imports it from.
    fn expanded(&self, inline: &[String], path: Vec<String>) -> Vec<String> {
        let Some((first, rest)) = path.split_first() else {
            return path;
        };
        match self.bound(inline, first) {
            Some(Stands::Import { path: from, .. }) => from.into_iter().chain(rest.iter().cloned()).collect(),
            _ => path,
        }
    }

    fn module_of(&self, node: Node<'_>) -> Inline {
        let mut names: Inline = ancestors(node)
            .skip(1)
            .filter(|above| above.kind() == "mod_item")
            .filter_map(|module| module.child_by_field_name("name"))
            .map(|name| word(name, self.text))
            .collect();
        names.reverse();
        names
    }

    fn is_a_parameter(&self, name: &str) -> bool {
        nodes(self.tree.root_node())
            .filter(|node| node.kind() == "type_parameter")
            .filter_map(|parameter| parameter.child_by_field_name("name"))
            .any(|parameter| word(parameter, self.text) == name)
    }

    fn takes_all_of_its_parent(&self, inline: &[String]) -> bool {
        self.imports()
            .any(|(module, leaf)| module == inline && leaf.glob && leaf.path == ["super"])
    }

    /// The segments in front of the name at `at`, read from the text because the body of a macro
    /// holds no paths. None for a member, a metavariable and a path that starts with a type.
    fn path_before(&self, at: usize) -> Option<Vec<String>> {
        let mut before = self.text.get(..at)?.trim_end();
        let mut path = Vec::new();
        while let Some(head) = before.strip_suffix("::") {
            let head = head.trim_end();
            let start = head
                .rfind(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
                .map_or(0, |other| {
                    other + head[other..].chars().next().map_or(0, char::len_utf8)
                });
            let segment = head.get(start..).filter(|segment| !segment.is_empty())?;
            path.insert(0, segment.to_owned());
            before = head.get(..start)?.trim_end();
        }
        let is_the_macros_crate = path.first().is_some_and(|first| first == "crate");
        let before = before
            .strip_suffix('$')
            .filter(|_| is_the_macros_crate)
            .unwrap_or(before);
        (!before.ends_with(['.', '$', '#'])).then_some(path)
    }
}

/// Whether a path leads into the standard library.
pub(crate) fn is_standard(path: &[String]) -> bool {
    path.first()
        .is_some_and(|first| CRATES.contains(&first.as_str()))
}

#[cfg(test)]
#[path = "scope_tests.rs"]
mod tests;
