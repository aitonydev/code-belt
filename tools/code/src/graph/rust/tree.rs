//! The module tree of one crate: each module name, the files that define it and the names that it
//! declares, with the use declarations that are resolved against it.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::WorkspacePath;

use super::Names;
use super::syntax::Import;

#[derive(Default)]
pub(super) struct ModuleTree {
    pub(super) locations: BTreeMap<Names, BTreeSet<WorkspacePath>>,
    pub(super) symbols: BTreeMap<Names, BTreeSet<String>>,
    pub(super) imports: Vec<UseSite>,
    /// The paths that each module imports with `use path::*`.
    pub(super) globs: BTreeMap<Names, Vec<Names>>,
    pub(super) externs: BTreeMap<String, Option<WorkspacePath>>,
}

pub(super) struct UseSite {
    pub(super) file: WorkspacePath,
    pub(super) in_module: Names,
    pub(super) import: Import,
}

impl ModuleTree {
    pub(super) fn target<'a>(
        &'a self,
        context: &[String],
        path: &[String],
        crates: &'a BTreeMap<WorkspacePath, Self>,
    ) -> Result<Option<&'a WorkspacePath>, ()> {
        let Some((root, tail)) = path.split_first() else {
            return Ok(None);
        };
        match root.as_str() {
            "crate" => self.longest(&[], tail),
            "self" => self.longest(context, tail),
            "super" => self.parent_module(context, tail),
            name => self.named_module(name, context, path, crates),
        }
    }

    fn parent_module<'a>(&'a self, context: &[String], tail: &[String]) -> Result<Option<&'a WorkspacePath>, ()> {
        let levels = 1 + tail.iter().take_while(|part| *part == "super").count();
        let parent = context
            .get(..context.len().checked_sub(levels).ok_or(())?)
            .ok_or(())?;
        self.longest(parent, tail.get(levels - 1..).ok_or(())?)
    }

    fn named_module<'a>(
        &'a self,
        name: &str,
        context: &[String],
        path: &[String],
        crates: &'a BTreeMap<WorkspacePath, Self>,
    ) -> Result<Option<&'a WorkspacePath>, ()> {
        match self.externs.get(name) {
            Some(Some(root)) => crates
                .get(root)
                .ok_or(())?
                .longest(&[], path.get(1..).ok_or(())?),
            Some(None) => Ok(None),
            None => self.longest(context, path),
        }
    }

    fn longest<'a>(&'a self, context: &[String], tail: &[String]) -> Result<Option<&'a WorkspacePath>, ()> {
        self.through(context, tail, GLOB_DEPTH)
    }

    /// The file of the module that a path names. A name that the module does not declare is
    /// looked up through the glob imports of the module, up to `depth` of them.
    fn through<'a>(&'a self, context: &[String], tail: &[String], depth: usize) -> Result<Option<&'a WorkspacePath>, ()> {
        let path: Names = context.iter().chain(tail).cloned().collect();
        let (module, files) = (context.len()..=path.len())
            .rev()
            .find_map(|len| {
                let module = path.get(..len)?;
                Some((module, self.locations.get(module)?))
            })
            .ok_or(())?;
        match path.get(module.len()) {
            Some(name) if name != "self" && !self.declares(module, name) => self.reexported(module, name, depth),
            _ => (files.len() == 1).then(|| files.first()).ok_or(()),
        }
    }

    fn declares(&self, module: &[String], name: &str) -> bool {
        self.symbols
            .get(module)
            .is_some_and(|names| names.contains(name))
    }

    /// The file that a name reaches through a glob import of `module`. The glob `use path::*`
    /// brings each name of `path` into `module`, so the name is looked up below `path`.
    fn reexported<'a>(&'a self, module: &[String], name: &str, depth: usize) -> Result<Option<&'a WorkspacePath>, ()> {
        let depth = depth.checked_sub(1).ok_or(())?;
        self.globs
            .get(module)
            .into_iter()
            .flatten()
            .find_map(|path| {
                let (base, mut below) = glob_base(module, path)?;
                below.push(name.to_owned());
                self.through(&base, &below, depth).ok().flatten()
            })
            .map(Some)
            .ok_or(())
    }
}

/// The module that a glob path names from `context`, and the path of the names below it.
fn glob_base(context: &[String], path: &[String]) -> Option<(Names, Names)> {
    let levels = path.iter().take_while(|part| *part == "super").count();
    match path.first()?.as_str() {
        "crate" => Some((Vec::new(), path.get(1..)?.to_vec())),
        "self" => Some((context.to_vec(), path.get(1..)?.to_vec())),
        "super" => {
            let base = context.get(..context.len().checked_sub(levels)?)?;
            Some((base.to_vec(), path.get(levels..)?.to_vec()))
        }
        _ => Some((context.to_vec(), path.to_vec())),
    }
}

/// How many glob imports one name may pass through. A cycle of globs names no declaration, so the
/// lookup stops after this many.
const GLOB_DEPTH: usize = 8;

/// Whether a full path can name a module of this crate: it starts at the crate, at the current
/// module or its parent, or at a crate that the package depends on. A bare first segment names
/// an item of a module in scope, and no module edge is recorded for it.
pub(super) fn reaches_module(path: &[String], externs: &BTreeMap<String, Option<WorkspacePath>>) -> bool {
    match path.first().map(String::as_str) {
        Some("crate" | "self" | "super") => true,
        Some(name) => externs.contains_key(name),
        None => false,
    }
}
