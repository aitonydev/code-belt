//! What may use a Python symbol with no reference that a language server lists. A base class, which
//! may be outside the workspace, calls a member by its name: `io.RawIOBase` calls `readinto`, a
//! Django form calls `clean_<field>`. A string names a symbol for `getattr`, `mock.patch` or a
//! registry, code puts a name together for `getattr`, and `pyproject.toml` names an entry point.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{Gap, Position, Verdict, WorkspacePath};

use super::by_name::{self, Input};
use crate::answer::no_verdict;
use crate::provider::Language;
use crate::question::selection::module_name;
use crate::{Code, syntax, workspace};

/// Each name that the Python files put together while they run, and where. One question reads them
/// once, and only when a declaration needs them.
pub(crate) type BuiltNames = OnceCell<Built>;
type Lookups = Vec<(syntax::python::Built, Position)>;

#[derive(Default)]
pub(crate) struct Built {
    in_files: Vec<(WorkspacePath, Lookups)>,
    gaps: Vec<Gap>,
}

/// Why a file that spells the path of a Python symbol may use it.
const PATH: &str = "the path by which Python or an installed package may load the symbol";

impl Code {
    /// A gap for each place that may use the symbol while the code runs.
    pub(super) fn used_at_runtime(
        &self,
        value: &super::ImplicitUses<'_>,
        file: &WorkspacePath,
        built: &BuiltNames,
        stop: &dyn Fn() -> bool,
    ) -> Vec<Gap> {
        let mut gaps = self.inherited(value, file);
        gaps.extend(self.named_in_strings(value));
        let built = built.get_or_init(|| self.every_built_name(file, stop));
        let name = value.name.parts().last().map_or("", String::as_str);
        gaps.extend(may_be_built(name, &built.in_files));
        gaps.extend(built.gaps.iter().cloned());
        gaps.extend(self.entry_points(value, file));
        gaps.extend(self.read_from_the_namespace(value, file));
        gaps
    }

    /// A gap when the module of a top-level symbol reads its own names as a whole, or could not be read.
    fn read_from_the_namespace(&self, value: &super::ImplicitUses<'_>, file: &WorkspacePath) -> Option<Gap> {
        let [_] = value.name.parts() else {
            return None;
        };
        let text = match workspace::text(&self.workspace, file) {
            Ok(text) => text,
            Err(error) => return Some(no_verdict(file.clone(), Vec::new(), error)),
        };
        let at = syntax::python::reads_own_names(&text)?;
        let at = workspace::occurrence_at(&text, at, at).ok()?.position;
        let reason = "the module reads its own names here, so it may use this one with no reference";
        Some(no_verdict(file.clone(), vec![at], reason.to_owned()))
    }

    /// A gap for each declaration of the target that a class with a base holds.
    fn inherited(&self, value: &super::ImplicitUses<'_>, file: &WorkspacePath) -> Vec<Gap> {
        let text = workspace::text(&self.workspace, file);
        super::declared_in(value, file)
            .into_iter()
            .filter_map(|at| {
                let bases = text
                    .as_deref()
                    .ok()
                    .and_then(|text| syntax::python::bases_holding(text, at.line.get(), at.column.get()));
                let reason = match bases {
                    Some(bases) if bases.is_empty() => return None,
                    Some(bases) => format!(
                        "its class derives from {}, which may use a member of this name with no reference",
                        bases.join(", ")
                    ),
                    None => "its file could not be read to find the bases of its class".to_owned(),
                };
                Some(no_verdict(file.clone(), vec![at], reason))
            })
            .collect()
    }

    /// A gap for each file with a string that is the name of the symbol, or a path that ends in it.
    fn named_in_strings(&self, value: &super::ImplicitUses<'_>) -> Vec<Gap> {
        let mut spelled: BTreeMap<&WorkspacePath, Vec<Position>> = BTreeMap::new();
        for other in value.others {
            if matches!(other.verdict, Verdict::NotCode {}) && is_python(other.span.file()) {
                spelled
                    .entry(other.span.file())
                    .or_default()
                    .push(other.span.start());
            }
        }
        let gap = |(file, at): (&WorkspacePath, Vec<Position>)| {
            let places = at.iter().map(|at| (at.line.get(), at.column.get()));
            let named = workspace::text(&self.workspace, file)
                .ok()
                .and_then(|text| syntax::python::named_in_strings(&text, places));
            let at: Vec<Position> = match named {
                Some(named) => at
                    .into_iter()
                    .filter(|at| named.contains(&(at.line.get(), at.column.get())))
                    .collect(),
                None => at,
            };
            (!at.is_empty()).then(|| {
                no_verdict(
                    file.clone(),
                    at,
                    "a string names this symbol, and Python may look it up by that name".to_owned(),
                )
            })
        };
        spelled.into_iter().filter_map(gap).collect()
    }

    fn every_built_name(&self, target: &WorkspacePath, stop: &dyn Fn() -> bool) -> Built {
        let mut built = Built::default();
        for entry in workspace::entries(&self.workspace)
            .into_iter()
            .take_while(|_| !stop())
        {
            match by_name::read_entry(&self.workspace, entry, is_python) {
                Input::Text { file, text } => built.add(file, &text),
                Input::NotRead(unread) => built.gaps.push(unread.gap(target)),
                Input::OutsidePopulation => {}
            }
        }
        built
    }

    /// A gap for each file other than Python that spells the path of the symbol, as an entry point
    /// of `pyproject.toml` does: `module:name`, or `module.name`.
    fn entry_points(&self, value: &super::ImplicitUses<'_>, file: &WorkspacePath) -> Vec<Gap> {
        let Some(module) = module_name(file) else {
            return Vec::new();
        };
        let name = value.name.to_string();
        let paths = [format!("{module}:{name}"), format!("{module}.{name}")];
        by_name::spelled_elsewhere(&self.workspace, file, &paths, is_python, PATH)
    }
}

impl Built {
    fn add(&mut self, file: WorkspacePath, text: &str) {
        let lookups = syntax::python::built_names(text).and_then(|names| {
            names
                .into_iter()
                .map(|built| {
                    let at = workspace::occurrence_at(text, built.at, built.at)
                        .ok()?
                        .position;
                    Some((built, at))
                })
                .collect()
        });
        match lookups {
            Some(lookups) => self.in_files.push((file, lookups)),
            None => self.gaps.push(no_verdict(
                file,
                Vec::new(),
                "computed Python name lookups could not be read".to_owned(),
            )),
        }
    }
}

/// The gap of the places where the Python file that declares `name` puts together a name that could be it,
/// as `globals()[f"_{name}"]` does.
pub(crate) fn built_beside(file: &WorkspacePath, text: &str, name: &str) -> Vec<Gap> {
    if Language::of(Path::new(file.as_str())) != Some(Language::Python) {
        return Vec::new();
    }
    let mut built = Built::default();
    built.add(file.clone(), text);
    may_be_built(name, &built.in_files)
}

/// A gap for each Python file that puts together a name which could be the symbol's.
fn may_be_built(name: &str, built: &[(WorkspacePath, Lookups)]) -> Vec<Gap> {
    let gap = |(file, built): &(WorkspacePath, Lookups)| {
        let at: Vec<Position> = built
            .iter()
            .filter(|(built, _)| built.may_be(name))
            .map(|(_, at)| *at)
            .collect();
        let reason = "the code puts a name together here, and it may be this symbol's";
        (!at.is_empty()).then(|| no_verdict(file.clone(), at, reason.to_owned()))
    };
    built.iter().filter_map(gap).collect()
}

fn is_python(file: &WorkspacePath) -> bool {
    Language::of(Path::new(file.as_str())) == Some(Language::Python)
}

#[cfg(test)]
mod tests {
    use code_contract::{Gap, WorkspacePath};

    use super::built_beside;

    #[test]
    fn a_name_that_its_own_file_puts_together_is_a_gap_at_that_place() {
        let file = WorkspacePath::parse("http.py").expect("a path of the workspace");
        let text = "def _dump(): ...\n\ndef __getattr__(name):\n    return globals()[f\"_{name}\"]\n";
        let gaps = built_beside(&file, text, "_dump");
        let [Gap::NoVerdict { at, .. }] = gaps.as_slice() else {
            panic!("one gap: {gaps:?}");
        };
        assert_eq!(at[0].line.get(), 4);
        assert_eq!(built_beside(&file, text, "dump"), []);
    }
}
