use super::inventory::{Inventory, affects_rust};
use crate::answer::closure::{self, Builder, Scope};
use crate::question::Ending;
use code_contract::{Gap, LeftOut, LeftOutReason, Reach, ReachAnswer, ReachOutcome, WorkspacePath};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) fn settle(
    request: &Reach,
    answer: ReachAnswer,
    inventory: Option<Inventory>,
    population: u32,
    mut gaps: Vec<Gap>,
) -> Result<ReachOutcome, Ending> {
    let Some(Inventory { anchor, features, required, discharged }) = inventory else {
        return Ok(closure::reach_without_rust(answer, population, gaps));
    };
    if required.is_empty() && gaps.is_empty() {
        gaps.push(crate::answer::no_verdict(
            anchor,
            Vec::new(),
            "Cargo did not supply a target inventory for this change".to_owned(),
        ));
    }
    let scope = Scope::reach(request, &answer, features)?;
    let mut builder = Builder::new(scope.clone(), required);
    for (partition, origin) in discharged {
        builder.discharge(&scope, partition, origin);
    }
    builder.reach(answer, population, gaps)
}

/// The gaps that the change can act on, and the files it leaves out instead. A file of another
/// language is left out when the change is in one language alone, whose files only its own family
/// can name: a module edge runs from a Rust file to Rust files, and a Java type is named from Java
/// and Kotlin. An unchanged file that no
/// Cargo target compiles is left out, unless code may be compiled from a file that the walk did
/// not read. A changed file keeps its gap in every case: its consumers are not read.
pub(super) fn leave_out(
    mut gaps: Vec<Gap>,
    changed: &BTreeSet<WorkspacePath>,
    may_compile_unseen: bool,
) -> (Vec<Gap>, Vec<LeftOut>) {
    let mut named = HashSet::new();
    gaps.retain(|gap| named.insert(gap.clone()));
    let family = family(changed);
    let mut left = BTreeMap::new();
    let kept = gaps
        .into_iter()
        .filter_map(
            |gap| match left_out_reason(&gap, changed, family, may_compile_unseen) {
                Some(reason) => {
                    if let Some(file) = gap.location() {
                        left.entry(file.clone()).or_insert(reason);
                    }
                    None
                }
                None => Some(gap),
            },
        )
        .collect();
    let left_out = left
        .into_iter()
        .map(|(file, reason)| LeftOut { file, reason })
        .collect();
    (kept, left_out)
}

/// The files that can name a file of the one language that every changed file has; `None` when the
/// change has several, or one that files of any language import.
fn family(changed: &BTreeSet<WorkspacePath>) -> Option<fn(&WorkspacePath) -> bool> {
    const FAMILIES: [fn(&WorkspacePath) -> bool; 5] = [
        affects_rust,
        |file| written_in(file, &["java", "kt", "kts"]),
        |file| written_in(file, &["go"]),
        |file| written_in(file, &["py", "pyi"]),
        |file| written_in(file, &["rb", "erb"]),
    ];
    FAMILIES
        .into_iter()
        .find(|names| !changed.is_empty() && changed.iter().all(names))
}

fn written_in(file: &WorkspacePath, extensions: &[&str]) -> bool {
    file.as_str()
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extensions.contains(&extension))
}

fn left_out_reason(
    gap: &Gap,
    changed: &BTreeSet<WorkspacePath>,
    family: Option<fn(&WorkspacePath) -> bool>,
    may_compile_unseen: bool,
) -> Option<LeftOutReason> {
    let file = gap.location()?;
    if changed.contains(file) {
        return None;
    }
    match gap {
        Gap::UnownedFile { .. } => (!may_compile_unseen).then_some(LeftOutReason::NotCompiled),
        Gap::UnresolvedImport { .. } | Gap::UnreadLanguage { .. } | Gap::UnparsedFile { .. } => family
            .is_some_and(|names| !names(file))
            .then_some(LeftOutReason::OtherLanguage),
        _ => None,
    }
}
