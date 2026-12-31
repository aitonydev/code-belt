//! The walk over one Rust crate: each module file is read once, and each use declaration is
//! resolved against the module tree of its crate.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use code_contract::{Gap, ModuleEdge, ModuleEdgeKind, Origin, Position, Span, WorkspacePath};
use rayon::prelude::*;
use std::ops::Range;

use super::cargo::{Package, Target, relative};
use super::crates::{external_crates, libraries};
use super::modules::{module_edge, next_module};

use super::super::Graph;
use super::super::span::span;
use super::syntax::{ExpansionSite, Module, Scope};
use super::tree::{ModuleTree, UseSite, reaches_module};
use super::{Instance, Names, Parsed};
use crate::question::Ending;
use crate::shown::Text;

pub(super) struct Input<'a, 'g> {
    pub(super) root: &'a Path,
    pub(super) origin: Origin,
    pub(super) parsed: Parsed<'a>,
    pub(super) seen: BTreeSet<WorkspacePath>,
    pub(super) graph: &'g mut Graph,
    pub(super) bindings: Option<super::Bindings<'g>>,
    pub(super) stop: &'a dyn Fn() -> bool,
}

impl Input<'_, '_> {
    pub(super) fn resolve(&mut self, packages: &[Package]) -> Result<(), Ending> {
        let crates = self.crates(packages)?;
        let sites: Vec<_> = crates
            .values()
            .flat_map(|tree| tree.imports.iter().map(move |site| (tree, site)))
            .collect();
        let parsed = &self.parsed;
        let leads: Vec<_> = sites
            .par_iter()
            .map(|(tree, site)| Leads::of(parsed, tree, site, &crates))
            .collect();
        for ((_, site), leads) in sites.into_iter().zip(leads) {
            self.import(site, leads?)?;
        }
        self.launches(packages)?;
        let unexpanded = self
            .seen
            .iter()
            .filter_map(|file| self.parsed.get(file))
            .any(|(file, _)| !file.expansion_sites.is_empty());
        self.graph.may_compile_unseen |= unexpanded;
        // Each unresolved expansion already names the target whose source population is open.
        self.graph.gaps.extend(
            self.parsed
                .keys()
                .filter(|_| !unexpanded)
                .filter(|file| !self.seen.contains(**file))
                .map(|file| Gap::UnownedFile { file: (*file).clone() }),
        );
        Ok(())
    }

    /// A file that starts a binary of the workspace depends on the root file of that binary.
    fn launches(&mut self, packages: &[Package]) -> Result<(), Ending> {
        let binaries: Vec<_> = packages
            .iter()
            .flat_map(|package| &package.targets)
            .filter(|target| target.kind.iter().any(|kind| kind == "bin"))
            .filter_map(|target| Some((target.name.as_str(), relative(self.root, &target.src_path)?)))
            .collect();
        for (file, text) in self.parsed.values() {
            for (name, at) in &file.launches {
                for (_, to) in binaries.iter().filter(|(binary, _)| binary == name) {
                    let from = span(text, at)?;
                    self.graph.edges.push(ModuleEdge {
                        from,
                        to: to.clone(),
                        kind: ModuleEdgeKind::Launch,
                        origin: self.origin.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    fn crates(&mut self, packages: &[Package]) -> Result<BTreeMap<WorkspacePath, ModuleTree>, Ending> {
        let root = self.root;
        let libraries = libraries(root, packages);
        packages
            .iter()
            .flat_map(|package| package.targets.iter().map(move |target| (package, target)))
            .filter_map(|(package, target)| Some((package, target, relative(root, &target.src_path)?)))
            .map(|(package, target, file)| {
                let mut tree = ModuleTree { externs: external_crates(package, &libraries, &file), ..ModuleTree::default() };
                self.build(&file, target, &mut tree)?;
                Ok((file, tree))
            })
            .collect()
    }

    fn build(&mut self, root: &WorkspacePath, target: &Target, tree: &mut ModuleTree) -> Result<(), Ending> {
        let directory = Path::new(root.as_str())
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_path_buf();
        let mut todo = VecDeque::from([Instance { file: root.clone(), logical: Vec::new(), directory, ancestors: Vec::new() }]);
        while let Some(instance) = todo.pop_front() {
            if (self.stop)() {
                return Err(Ending::Cancelled);
            }
            self.seen.insert(instance.file.clone());
            self.register(instance, target, tree, &mut todo)?;
        }
        Ok(())
    }

    fn register(
        &mut self,
        instance: Instance,
        target: &Target,
        tree: &mut ModuleTree,
        todo: &mut VecDeque<Instance>,
    ) -> Result<(), Ending> {
        let Some((file, text)) = self.parsed.get(&instance.file) else {
            self.graph.gaps.push(crate::answer::no_verdict(
                instance.file,
                Vec::new(),
                "the cargo target or module source was not admitted".to_owned(),
            ));
            return Ok(());
        };
        let pending = binding_expansions(
            self.bindings.as_mut(),
            &instance.file,
            file,
            text.source,
            target,
            self.stop,
        )?;
        let declared = settle(&mut self.graph.gaps, text, target, pending)?;
        for scope in &file.scopes {
            let name: Names = instance
                .logical
                .iter()
                .chain(&scope.path)
                .cloned()
                .collect();
            record_scope(tree, &instance.file, scope, &name);
            let mut directory = instance.directory.clone();
            directory.extend(&scope.path);
            let expanded = declared
                .iter()
                .filter(|(path, _)| *path == scope.path)
                .map(|(_, module)| module);
            for module in scope.modules.iter().chain(expanded) {
                let from = span(text, &module.range)?;
                let child = next_module(&self.parsed, &instance, module, &name, &directory);
                todo.extend(module_edge(
                    self.graph,
                    &self.origin,
                    from,
                    child,
                    &module.name,
                ));
            }
        }
        Ok(())
    }

    fn import(&mut self, site: &UseSite, leads: Leads) -> Result<(), Ending> {
        match leads {
            Leads::To(from, to) => {
                self.graph
                    .edges
                    .push(ModuleEdge { from, to, kind: site.import.kind, origin: self.origin.clone() });
            }
            Leads::Nowhere => {}
            Leads::Unknown(at) => {
                let text = self
                    .parsed
                    .get(&site.file)
                    .map_or("", |(_, text)| text.source);
                self.graph.gaps.extend(unresolved_import(
                    self.bindings.as_mut(),
                    site,
                    text,
                    at,
                    self.stop,
                )?);
            }
        }
        Ok(())
    }
}

/// What the module trees say that an import names.
enum Leads {
    To(Span, WorkspacePath),
    /// Its own file, or a crate outside the workspace.
    Nowhere,
    Unknown(Position),
}

impl Leads {
    fn of(
        parsed: &Parsed<'_>,
        tree: &ModuleTree,
        site: &UseSite,
        crates: &BTreeMap<WorkspacePath, ModuleTree>,
    ) -> Result<Self, Ending> {
        let Some((_, text)) = parsed.get(&site.file) else {
            return Ok(Self::Nowhere);
        };
        Ok(
            match tree.target(&site.in_module, &site.import.path, crates) {
                Ok(Some(to)) if to != &site.file => Self::To(span(text, &site.import.range)?, to.clone()),
                Ok(_) => Self::Nowhere,
                Err(()) => Self::Unknown(span(text, &site.import.range)?.start()),
            },
        )
    }
}

/// Records what one scope declares, the names it brings in and the full paths it refers to, so
/// that its use declarations and references are resolved against the crate.
fn record_scope(tree: &mut ModuleTree, file: &WorkspacePath, scope: &Scope, name: &Names) {
    tree.locations
        .entry(name.clone())
        .or_default()
        .insert(file.clone());
    tree.symbols.entry(name.clone()).or_default().extend(
        scope
            .names
            .iter()
            .chain(
                scope
                    .imports
                    .iter()
                    .filter_map(|import| import.local.as_ref()),
            )
            .cloned(),
    );
    let globs = scope.imports.iter().filter(|import| import.glob);
    tree.globs
        .entry(name.clone())
        .or_default()
        .extend(globs.map(|import| import.path.clone()));
    tree.imports
        .extend(
            scope
                .imports
                .iter()
                .cloned()
                .map(|import| UseSite { file: file.clone(), in_module: name.clone(), import }),
        );
    tree.imports.extend(
        scope
            .references
            .iter()
            .filter(|import| reaches_module(&import.path, &tree.externs))
            .cloned()
            .map(|import| UseSite { file: file.clone(), in_module: name.clone(), import }),
    );
}

/// Only a definition for the leaf settles the binding. A definition for the
/// crate prefix says nothing about an unresolved member or glob.
fn unresolved_import(
    bindings: Option<&mut super::Bindings<'_>>,
    site: &UseSite,
    text: &str,
    at: Position,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Gap>, Ending> {
    if let (Some(binding), Some(name)) = (bindings, site.import.path.last())
        && binding
            .provider
            .resolves_path(&site.file, text, &site.import.range, name, stop)?
    {
        return Ok(None);
    }
    Ok(Some(Gap::UnresolvedImport {
        file: site.file.clone(),
        at: vec![at],
        specifier: site.import.path.join("::"),
    }))
}

/// Each open expansion either declares modules, which are read as written ones in the scope that
/// holds the call, or leaves the target's source population open.
fn settle(
    gaps: &mut Vec<Gap>,
    text: &Text<'_>,
    target: &Target,
    pending: Vec<Open>,
) -> Result<Vec<(Vec<String>, Module)>, Ending> {
    let mut declared = Vec::new();
    for Open { site, expansion } in pending {
        if let Some(names) = expansion
            .as_deref()
            .and_then(|expansion| crate::syntax::rust::edition::declared_modules(expansion, &target.edition))
        {
            declared.extend(names.into_iter().map(|name| {
                (
                    site.scope.clone(),
                    Module { name, range: site.range.clone(), explicit_path: None },
                )
            }));
            continue;
        }
        gaps.push(crate::answer::no_verdict(
            text.file.clone(),
            vec![span(text, &site.range)?.start()],
            format!(
                "the module expansion for Cargo target {} was not resolved",
                target.name
            ),
        ));
    }
    Ok(declared)
}

/// A macro call whose expansion adds no proven-closed source, with the expansion that
/// rust-analyzer printed for it, if any.
struct Open {
    site: ExpansionSite,
    expansion: Option<String>,
}

fn binding_expansions(
    bindings: Option<&mut super::Bindings<'_>>,
    path: &WorkspacePath,
    file: &super::RustFile,
    text: &str,
    target: &Target,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Open>, Ending> {
    let unexpanded = |site: &ExpansionSite| Open { site: site.clone(), expansion: None };
    // The expansion alone cannot account for an included file's contents.
    let includes = file
        .includes
        .iter()
        .map(|range| unexpanded(&ExpansionSite { range: range.clone(), scope: Vec::new() }));
    let Some(binding) = bindings else {
        return Ok(file.expansion_sites.iter().map(unexpanded).collect());
    };
    if file.expansion_sites.is_empty() {
        return Ok(includes.collect());
    }
    let test_role_settled = !binding.candidates.contains(path)
        || file.has_tests
        || code_contract::FileRole::of(path) == code_contract::FileRole::Test;
    let closed = |source: &str| crate::syntax::rust::edition::function_expansion(source, &target.edition, test_role_settled);
    let ranges: Vec<Range<usize>> = file
        .expansion_sites
        .iter()
        .map(|site| site.range.clone())
        .collect();
    let pending = binding
        .provider
        .unresolved_expansions(path, text, &ranges, closed, stop)?;
    Ok(pending
        .into_iter()
        .filter_map(|(range, expansion)| {
            let site = file
                .expansion_sites
                .iter()
                .find(|site| site.range == range)?
                .clone();
            Some(Open { site, expansion })
        })
        .chain(includes)
        .collect())
}
