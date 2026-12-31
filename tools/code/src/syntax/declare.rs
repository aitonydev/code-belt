use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{BindingIdentifier, Program, PropertyKey};
use oxc::ast_visit::Visit;
use oxc::span::Span;

use super::outline::Assigned;
use super::{Declared, Symbol, byte};

mod visit;

/// One scope of the file. `holder` is the namespace whose body this scope is.
struct Scope {
    key: u32,
    holder: Option<usize>,
}

/// A class, an interface, an enum, a namespace or a type alias: something that holds members
/// or names. Two declarations that merge (two interfaces with one name in one scope, a class
/// with an interface, a namespace opened twice) have one key.
struct Container {
    name: Option<String>,
    key: u32,
    /// The namespace that holds this container directly.
    holder: Option<usize>,
}

enum Frame {
    /// The container that the walk is inside. `literal` is the object type that a type alias
    /// names directly: `type Options = { depth: number }`.
    Holder {
        container: usize,
        literal: Option<Span>,
    },
    /// That object type: its members are the members of the alias.
    Through,
    /// An object type inside another type. Its members belong to no named holder.
    Apart,
}

pub(super) struct Declarations<'n> {
    /// The one name to find; `None` finds every name, and `names` says which each found is.
    wanted: Option<&'n str>,
    holders: &'n [String],
    scopes: Vec<Scope>,
    frames: Vec<Frame>,
    containers: Vec<Container>,
    /// The key of a named container, by the scope that declares it and its name.
    keys: HashMap<(u32, String), u32>,
    next_key: u32,
    /// The namespace whose body is the next scope that the walk enters.
    namespace_body: Option<usize>,
    /// Where a binding starts that is already recorded, or that is no declaration of this file.
    settled: HashSet<u32>,
    /// How many import statements the walk is inside.
    imports: u32,
    found: Vec<Declared>,
    /// The name of each of `found`, when the walk looks for every name.
    names: Vec<String>,
}

impl<'n> Declarations<'n> {
    /// Every place of a parsed file that declares `wanted` inside `holders`, in the order of
    /// the walk.
    pub(super) fn of(program: &Program<'_>, wanted: &'n str, holders: &'n [String]) -> Vec<Declared> {
        let mut finder = Self::new(Some(wanted), holders);
        finder.visit_program(program);
        finder.found
    }

    /// Every place of a parsed file that declares anything, with the name that it declares.
    pub(super) fn all(program: &Program<'_>) -> Vec<(String, Declared)> {
        let mut finder = Self::new(None, &[]);
        finder.visit_program(program);
        finder.names.into_iter().zip(finder.found).collect()
    }

    fn new(wanted: Option<&'n str>, holders: &'n [String]) -> Self {
        Self {
            wanted,
            holders,
            scopes: Vec::new(),
            frames: Vec::new(),
            containers: Vec::new(),
            keys: HashMap::new(),
            next_key: 0,
            namespace_body: None,
            settled: HashSet::new(),
            imports: 0,
            found: Vec::new(),
            names: Vec::new(),
        }
    }

    const fn fresh(&mut self) -> u32 {
        let key = self.next_key;
        self.next_key += 1;
        key
    }

    /// Starts a container at the place where it is declared. A declaration with a name gets the
    /// key of every other declaration with that name in the same scope; anything else gets a
    /// key of its own.
    fn open(&mut self, merging_name: Option<&str>, name: Option<&str>, literal: Option<Span>) {
        let (scope, holder) = self
            .scopes
            .last()
            .map_or((0, None), |scope| (scope.key, scope.holder));
        let key = match merging_name {
            Some(name) => {
                let next = self.next_key;
                let key = *self.keys.entry((scope, name.to_owned())).or_insert(next);
                if key == next {
                    self.next_key += 1;
                }
                key
            }
            None => self.fresh(),
        };
        self.containers
            .push(Container { name: name.map(str::to_owned), key, holder });
        self.frames
            .push(Frame::Holder { container: self.containers.len() - 1, literal });
    }

    /// The container that holds a member at this place of the walk.
    fn holder(&self) -> Option<usize> {
        let mut frames = self.frames.iter().rev();
        match frames.next()? {
            Frame::Holder { container, .. } => Some(*container),
            Frame::Through => match frames.next()? {
                Frame::Holder { container, .. } => Some(*container),
                Frame::Through | Frame::Apart => None,
            },
            Frame::Apart => None,
        }
    }

    /// Whether the holders that the caller named are the holders of this place, from the
    /// inside outwards. A caller that named no holder accepts every place.
    fn held_by(&self, mut holder: Option<usize>) -> bool {
        for wanted in self.holders.iter().rev() {
            let Some(container) = holder.and_then(|index| self.containers.get(index)) else {
                return false;
            };
            if container.name.as_deref() != Some(wanted.as_str()) {
                return false;
            }
            holder = container.holder;
        }
        true
    }

    fn wants(&self, name: &str) -> bool {
        self.wanted.is_none_or(|wanted| wanted == name)
    }

    /// Keeps a declaration, with its name when the walk looks for every name.
    fn push(&mut self, name: &str, declared: Declared) {
        if self.wanted.is_none() {
            self.names.push(name.to_owned());
        }
        self.found.push(declared);
    }

    fn bound(&mut self, id: &BindingIdentifier<'_>) {
        if !self.wants(id.name.as_str()) {
            return;
        }
        let Some((key, holder)) = self.scopes.last().map(|scope| (scope.key, scope.holder)) else {
            return;
        };
        if self.held_by(holder) {
            self.push(
                id.name.as_str(),
                Declared { start: byte(id.span.start), end: byte(id.span.end), symbol: Symbol::Bound { scope: key } },
            );
        }
    }

    fn member(&mut self, name: &str, span: Span, is_static: bool) {
        if !self.wants(name) {
            return;
        }
        let Some(holder) = self.holder() else {
            return;
        };
        let Some(key) = self.containers.get(holder).map(|container| container.key) else {
            return;
        };
        if self.held_by(Some(holder)) {
            self.push(
                name,
                Declared { start: byte(span.start), end: byte(span.end), symbol: Symbol::Member { holder: key, is_static } },
            );
        }
    }

    /// A name that a top-level `CommonJS` assignment declares, as a member of `exports` or of the
    /// declaration whose prototype it extends.
    fn assigned(&mut self, assigned: &Assigned<'_>) {
        self.settled
            .extend(assigned.function.map(|function| function.start));
        let (container, holder) = self.top_level(assigned.holder.name());
        if !self.wants(assigned.name) || !self.held_by(Some(container)) {
            return;
        }
        let symbol = Symbol::Member { holder, is_static: false };
        // A provider takes the function's own name for the declaration of the export, so both
        // places declare the one symbol.
        for span in std::iter::once(assigned.at).chain(assigned.function) {
            self.push(
                assigned.name,
                Declared { start: byte(span.start), end: byte(span.end), symbol },
            );
        }
    }

    /// The top-level container with this name and its key, made when the file declares none.
    fn top_level(&mut self, name: &str) -> (usize, u32) {
        let found = self
            .containers
            .iter()
            .enumerate()
            .find(|(_, container)| container.holder.is_none() && container.name.as_deref() == Some(name));
        if let Some((index, container)) = found {
            return (index, container.key);
        }
        let key = self.fresh();
        self.containers
            .push(Container { name: Some(name.to_owned()), key, holder: None });
        (self.containers.len() - 1, key)
    }

    /// A member by its key. A computed key and a key that is a text name no identifier, so
    /// neither is a place; the limit `computed_property_name` of every answer says so.
    fn keyed(&mut self, key: &PropertyKey<'_>, computed: bool, is_static: bool) {
        if !computed && let PropertyKey::StaticIdentifier(name) = key {
            self.member(name.name.as_str(), name.span, is_static);
        }
    }
}
