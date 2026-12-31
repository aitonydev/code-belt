//! Moving a source file within its folder, or a Java file to another package: the language server
//! that owns the module tree gives the edits of every declaration and import that names the file, and
//! the plan renames the file with them. A Go file needs none, since a Go import names the folder.

use std::path::Path;

use code_contract::{ChangeGap, ChangeIntent, ChangeMoveOutcome, ChangeRefusal, FileChange, Refusal, WorkspacePath};

use crate::provider::{Failure, Language, Provider, Replacement};
use crate::{Code, change, workspace};

use super::Ending;

pub(super) type Edits = std::collections::BTreeMap<WorkspacePath, Vec<Replacement>>;

impl Code {
    /// The plan of moving a Rust, Python, Go or Java file, with the server's repair of what names
    /// its module.
    pub(crate) fn module_move(
        &self,
        language: Language,
        from: &WorkspacePath,
        to: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<ChangeMoveOutcome, Ending> {
        admit(&self.workspace, language, from, to)?;
        keeps_cargo_targets(&self.workspace, from, stop)?;
        let root = self.workspace.as_path();
        // jdtls gives the edits of a move only for a package whose folder is there when it starts.
        let folders = match language {
            Language::Java => {
                self.end_own_servers();
                Some(change::BriefPlaces::folders_for(root, to)?)
            }
            _ => None,
        };
        let ((mut edits, mut gaps), info) = self.ask_provider(language, stop, |provider| {
            file_edits(provider, root, language, (from, to), stop)
        })?;
        let moved = change::Moves::from([(from.clone(), to.clone())]);
        gaps.extend(crate::conventions::django::lost_tag_libraries(
            root, &moved,
        )?);
        drop(folders);
        if language == Language::Rust {
            include_edits(root, (from, to), &mut edits)?;
        }
        if language == Language::Java {
            old_package::import_the_rest(root, from, &read(root, from)?, &mut edits)?;
        }
        self.keep_style(&mut edits, [to], stop)?;
        let mut texts = change::texts_for_edits(root, &edits)?;
        if !texts.contains_key(from) {
            let text = read(root, from)?;
            let digest = blake3::hash(text.as_bytes());
            texts.insert(from.clone(), (text, digest));
        }
        let intent = ChangeIntent::Move { from: from.clone(), to: to.clone(), accept_gaps: false };
        let mut plan = super::actions::sealed_plan(root, &edits, &texts, info, intent)?;
        plan.file_changes = vec![FileChange::Rename { from: from.clone(), to: to.clone() }];
        let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
        Ok(ait_core::Outcome::settle(
            ait_core::Effected::Planned { plan },
            population,
            gaps,
        ))
    }
}

impl Code {
    /// The edits that the server makes to the imports of the files of a folder when the folder is
    /// renamed, and the server.
    pub(super) fn folder_import_edits(
        &self,
        language: Language,
        (from, to): (&WorkspacePath, &WorkspacePath),
        files: &std::collections::BTreeSet<WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Edits, code_contract::Provider), Ending> {
        let root = self.workspace.as_path();
        let name = from.as_str().rsplit('/').next().unwrap_or_default();
        let candidates = match language {
            Language::Python => workspace::scan(root, name, None, language)?.0.candidates,
            // Opening a file of the folder loads the project that holds it.
            Language::TypeScript => files
                .iter()
                .find(|file| Language::of(Path::new(file.as_str())) == Some(language))
                .map(|file| {
                    let read = workspace::read(root, file, name)
                        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason });
                    read.map(|read| (file.clone(), read))
                })
                .into_iter()
                .collect::<Result<_, _>>()?,
            _ => std::collections::BTreeMap::new(),
        };
        let (edits, info) = self.ask_provider(language, stop, |provider| {
            rename_edits(provider, root, (from, to), &candidates, stop)
        })?;
        let edits = edits.ok_or_else(|| {
            unsupported(format!(
                "{} does not offer the edits of a folder rename",
                info.name
            ))
        })?;
        Ok((edits, info))
    }

    /// The edits of moving a TypeScript file, from tsrs: every import, `import type`, `import()`
    /// and re-export that names it, through a relative path or a path alias, and the moved file's
    /// own relative imports. Opening the file loads its project.
    pub(crate) fn typescript_move_edits(
        &self,
        from: &WorkspacePath,
        to: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<code_contract::Edit>, Ending> {
        let root = self.workspace.as_path();
        let stem = Path::new(from.as_str())
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        let moved =
            workspace::read(root, from, stem).map_err(|reason| Refusal::TargetFileNotRead { file: from.clone(), reason })?;
        let candidates = std::collections::BTreeMap::from([(from.clone(), moved)]);
        let (edits, info) = self.ask_provider(Language::TypeScript, stop, |provider| {
            provider.rename_file((from, to), &candidates, &|file| read(root, file), stop)
        })?;
        let edits = edits.ok_or_else(|| {
            unsupported(format!(
                "{} does not offer the edits of a file rename",
                info.name
            ))
        })?;
        let mut edits: Vec<_> = edits
            .into_values()
            .flatten()
            .map(|Replacement { span, new_text }| code_contract::Edit { span, new_text })
            .collect();
        edits.sort_by(|left, right| (left.span.file(), left.span.start()).cmp(&(right.span.file(), right.span.start())));
        Ok(edits)
    }
}

/// The edits that renaming `from` to `to` needs, from the server, and the places they leave. A
/// Python import names the module by its stem, so the files that spell it are given to
/// basedpyright, which edits only the files it has analysed.
fn file_edits(
    provider: &mut Provider,
    root: &Path,
    language: Language,
    (from, to): (&WorkspacePath, &WorkspacePath),
    stop: &dyn Fn() -> bool,
) -> Result<(Edits, Vec<ChangeGap>), Ending> {
    let stem = Path::new(from.as_str())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let scan = match language {
        Language::Python | Language::Java => Some(workspace::scan(root, stem, None, language)?.0),
        _ => None,
    };
    let none = std::collections::BTreeMap::new();
    let candidates = scan
        .as_ref()
        .filter(|_| language == Language::Python)
        .map_or(&none, |scan| &scan.candidates);
    let edits = rename_edits(provider, root, (from, to), candidates, stop)?;
    let edits = planned(edits, language, from, &provider.info().name)?;
    let gaps = scan.map_or_else(Vec::new, |scan| {
        dotted::left(
            &|file| workspace::text(root, file).ok(),
            from,
            &scan.candidates,
            &edits,
            &scan.gaps,
        )
    });
    Ok((edits, gaps))
}

/// The edits that the server makes when `from` takes the path `to`, and those of the Python imports
/// that it leaves. `None`: the server offers no such edits.
fn rename_edits(
    provider: &mut Provider,
    root: &Path,
    (from, to): (&WorkspacePath, &WorkspacePath),
    candidates: &std::collections::BTreeMap<WorkspacePath, workspace::Candidate>,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Edits>, Ending> {
    let mut edits = provider.rename_file((from, to), candidates, &|file| read(root, file), stop)?;
    if let Some(edits) = &mut edits {
        let texts = candidates
            .iter()
            .map(|(file, candidate)| (file, candidate.text.as_ref()));
        super::folder_move::merge(edits, relative::edits(texts, (from, to))?);
        edits.retain(|_, edits| !edits.is_empty());
    }
    Ok(edits)
}

/// The edits of a file move, once the server has shown that it planned the move.
fn planned(edits: Option<Edits>, language: Language, from: &WorkspacePath, server: &str) -> Result<Edits, Ending> {
    match (edits, language) {
        // Every move of a Java file changes the name of its type or its `package` line.
        (Some(edits), Language::Java) if !edits.contains_key(from) => Err(unsupported(format!(
            "{server} gave no edit of {from} itself, so it did not plan this move"
        ))),
        (Some(edits), _) => Ok(edits),
        (None, Language::Go) => Ok(Edits::new()),
        (None, _) => Err(unsupported(format!(
            "{server} does not offer the edits of a file rename"
        ))),
    }
}

/// Cargo finds a binary, library or build script by its path. A renamed root can leave a build
/// that still passes `cargo check` with the program gone, so verification cannot judge this move.
fn keeps_cargo_targets(root: &Path, from: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
    let (cargo_use, gaps) = crate::graph::cargo_root_use(root, from, stop)?;
    if cargo_use.is_some() {
        return Err(unsupported(format!(
            "{from} is the root of a Cargo target, and a move would change what Cargo builds"
        )));
    }
    if !gaps.is_empty() {
        return Err(unsupported(format!(
            "Cargo could not list the targets, so whether {from} is one is unknown"
        )));
    }
    Ok(())
}

/// The edits of every `include!`, `include_str!` and `include_bytes!` whose path names the moved
/// file. The compiler reads that path from the folder of the file that invokes the macro, and
/// rust-analyzer's rename of a file does not edit it.
fn include_edits(root: &Path, (from, to): (&WorkspacePath, &WorkspacePath), edits: &mut Edits) -> Result<(), Ending> {
    let name = |file: &WorkspacePath| {
        Path::new(file.as_str())
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    };
    let (Some(old), Some(new)) = (name(from), name(to)) else {
        return Ok(());
    };
    let (sources, _) = workspace::sources(root, None)?;
    let naming = sources
        .iter()
        .filter(|(_, (language, text))| *language == Language::Rust && text.contains(&old));
    for (file, (_, text)) in naming {
        let replacements = included_renames(file, text, from, (&old, &new))?;
        if !replacements.is_empty() {
            edits.entry(file.clone()).or_default().extend(replacements);
        }
    }
    Ok(())
}

/// The replacements of the paths in one file that name `from`. A move stays in its folder, so only
/// the file name of a path changes.
fn included_renames(
    file: &WorkspacePath,
    text: &str,
    from: &WorkspacePath,
    (old, new): (&str, &str),
) -> Result<Vec<Replacement>, Ending> {
    let folder = Path::new(file.as_str())
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let names_from = |written: &str| workspace::reported_path(&folder.join(written)).as_ref() == Some(from);
    let at = |offset| crate::pattern::position_of(text, offset);
    crate::syntax::rust::included_paths(text)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|bytes| {
            let kept = text.get(bytes.clone())?.strip_suffix(old)?;
            names_from(text.get(bytes.clone())?).then(|| (bytes, format!("{kept}{new}")))
        })
        .map(|(bytes, new_text)| {
            let span = code_contract::EditRange::new(file.clone(), at(bytes.start), at(bytes.end))
                .map_err(|reason| change::malformed(&reason))?;
            Ok(Replacement { span, new_text })
        })
        .collect()
}

mod dotted;
mod old_package;
mod relative;
pub(super) use dotted::whole as dotted_places;

fn read(root: &Path, file: &WorkspacePath) -> Result<String, Failure> {
    workspace::text(root, file).map_err(|reason| Failure::Refused(Refusal::TargetFileNotRead { file: file.clone(), reason }))
}

pub(super) fn unsupported(reason: String) -> Ending {
    change::refused(ChangeRefusal::UnsupportedWriter { reason }).into()
}

/// A move of a source to another name in its folder, in the same language, onto a path that does
/// not exist. A Go file keeps the build constraints its name carries. A Java file takes another
/// name, which renames its type, or another package, one at a time.
fn admit(root: &Path, language: Language, from: &WorkspacePath, to: &WorkspacePath) -> Result<(), Ending> {
    let (source, destination) = (Path::new(from.as_str()), Path::new(to.as_str()));
    let faults = [
        place_fault(language, source, destination),
        ((Language::of(destination), destination.extension()) != (Some(language), source.extension()))
            .then_some("a file moves only to a name with the same extension"),
        changes_constraint(root, language, from, to)?
            .then_some("a Go file name's `_test` or platform suffix is a build constraint, and the move would change it"),
    ];
    if let Some(reason) = faults.into_iter().flatten().next() {
        return Err(change::malformed(reason).into());
    }
    if root.join(to.as_str()).symlink_metadata().is_ok() {
        return Err(unsupported(format!("{to} already exists")));
    }
    Ok(())
}

/// Why a file of the language cannot take the place of the destination.
fn place_fault(language: Language, source: &Path, destination: &Path) -> Option<&'static str> {
    let keeps_folder = source.parent() == destination.parent();
    let keeps_name = source.file_name() == destination.file_name();
    match (language, keeps_folder, keeps_name) {
        (Language::Java, false, false) => Some("a Java file takes another name or another package, one at a time"),
        (Language::Java, false, true) | (_, true, false) => None,
        _ => Some("a move currently requires a different name in the same folder"),
    }
}

/// Whether the new name changes what builds the file. A platform suffix that the file's own
/// `//go:build` line already demands adds nothing.
fn changes_constraint(root: &Path, language: Language, from: &WorkspacePath, to: &WorkspacePath) -> Result<bool, Ending> {
    let old = constraint(language, Path::new(from.as_str()));
    let new = constraint(language, Path::new(to.as_str()));
    if old == new {
        return Ok(false);
    }
    let text = workspace::target_text(root, from)?;
    let demanded: Vec<&str> = text
        .lines()
        .find_map(|line| line.strip_prefix("//go:build "))
        .filter(|expression| !expression.contains("||"))
        .map_or_else(Vec::new, |expression| {
            expression.split("&&").map(str::trim).collect()
        });
    let dropped = old.iter().any(|part| !new.contains(part));
    let narrowed = new
        .iter()
        .any(|part| !old.contains(part) && (*part == "test" || !demanded.contains(part)));
    Ok(dropped || narrowed)
}

/// The suffixes of a Go file name that constrain its build: `_test`, and the operating system and
/// architecture that `go/build` reads from the name. Other languages have none.
fn constraint(language: Language, file: &Path) -> Vec<&str> {
    const KNOWN: [&str; 32] = [
        "test",
        "aix",
        "android",
        "darwin",
        "dragonfly",
        "freebsd",
        "hurd",
        "illumos",
        "ios",
        "js",
        "linux",
        "nacl",
        "netbsd",
        "openbsd",
        "plan9",
        "solaris",
        "wasip1",
        "windows",
        "zos",
        "386",
        "amd64",
        "arm",
        "arm64",
        "loong64",
        "mips",
        "mips64",
        "mips64le",
        "mipsle",
        "ppc64",
        "ppc64le",
        "riscv64",
        "s390x",
    ];
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let parts = stem.split('_').skip(1).filter(|part| KNOWN.contains(part));
    if language == Language::Go {
        parts.collect()
    } else {
        Vec::new()
    }
}
