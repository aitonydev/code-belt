//! The imports of a Rust file that the compiler calls unused, with the compiler's own edits.
//! rust-analyzer offers no action that cleans the imports of a file. rustc does, in the
//! suggestions of its lint `unused_imports`, which it marks as safe to apply by a machine.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use code_contract::{ChangeRefusal, EditRange, Provider, WorkspacePath};
use serde::Deserialize;

use super::{Check, malformed, process, refused};
use crate::Ending;
use crate::provider::{Language, Replacement};

/// One line of `cargo check --message-format=json`.
#[derive(Deserialize)]
struct Line {
    reason: String,
    target: Option<Target>,
    message: Option<Message>,
    manifest_path: Option<PathBuf>,
    success: Option<bool>,
    #[serde(default)]
    filenames: Vec<PathBuf>,
}

#[derive(Deserialize)]
struct Target {
    src_path: PathBuf,
}

#[derive(Deserialize)]
struct Message {
    level: String,
    #[serde(rename = "message")]
    text: String,
    code: Option<Code>,
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    children: Vec<Self>,
}

#[derive(Deserialize)]
struct Code {
    code: String,
}

#[derive(Clone, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
struct Span {
    byte_start: usize,
    byte_end: usize,
    file_name: String,
    suggested_replacement: Option<String>,
    suggestion_applicability: Option<String>,
}

/// The edits that remove the unused imports of `file`, whose text is `text`.
pub(crate) fn unused_imports(
    root: &Path,
    file: &WorkspacePath,
    text: &str,
    stop: &dyn Fn() -> bool,
) -> Result<(BTreeMap<WorkspacePath, Vec<Replacement>>, Provider), Ending> {
    let check = Check::read(
        root,
        Language::Rust,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        stop,
    )?;
    let mut printed = String::new();
    for command in &check.commands {
        let run = process::run_listing(
            root,
            command,
            &check.environment,
            stop,
            &crate::clock::Monotonic,
        )?;
        printed.push_str(&String::from_utf8_lossy(&run.stdout));
    }
    let path = root
        .join(file.as_str())
        .canonicalize()
        .map_err(|error| malformed(&format!("{file}: {error}")))?;
    let unused = unused(&printed, &path, &compiles).map_err(|reason| refused(ChangeRefusal::UnsupportedWriter { reason }))?;
    let edits = unused
        .iter()
        .map(|span| replacement(file, text, span))
        .collect::<Result<Vec<_>, _>>()?;
    let provider = crate::graph::cargo_provider().ok_or_else(|| malformed("cargo did not name its version"))?;
    Ok((BTreeMap::from([(file.clone(), edits)]), provider))
}

fn replacement(file: &WorkspacePath, text: &str, span: &Span) -> Result<Replacement, Ending> {
    let at = |offset| crate::pattern::position_of(text, offset);
    text.get(span.byte_start..span.byte_end)
        .ok_or_else(|| malformed("the compiler read another text of the file"))?;
    let place = EditRange::new(file.clone(), at(span.byte_start), at(span.byte_end)).map_err(|reason| malformed(&reason))?;
    Ok(Replacement { span: place, new_text: span.suggested_replacement.clone().unwrap_or_default() })
}

/// The compiler must finish. A build that fails in another source still leaves target coverage open.
fn unused(printed: &str, file: &Path, compiles: &Membership<'_>) -> Result<Vec<Span>, String> {
    let mut builds = Builds::default();
    let mut succeeded = false;
    for line in printed.lines().filter(|line| line.starts_with('{')) {
        let line: Line = serde_json::from_str(line).map_err(|error| format!("cargo printed another form: {error}"))?;
        if line.reason == "build-finished" {
            succeeded = line.success == Some(true);
        }
        builds.read(line, file)?;
    }
    if !succeeded {
        return Err("the compiler did not finish a successful check of all selected targets".to_owned());
    }
    let edits = builds.unused_in_each(file, compiles)?;
    (!edits.is_empty())
        .then(|| edits.into_iter().collect())
        .ok_or_else(|| "the compiler finds no import of this file that is unused in every build of it".to_owned())
}

type Membership<'a> = dyn Fn(&Path, &Path, &[PathBuf], &Path) -> Result<bool, String> + 'a;

/// The builds that own the source and how many of them reported each suggested edit.
#[derive(Default)]
struct Builds {
    artifacts: Vec<Artifact>,
    reported: BTreeMap<Vec<Span>, BTreeMap<PathBuf, usize>>,
}

struct Artifact {
    package: PathBuf,
    source: PathBuf,
    filenames: Vec<PathBuf>,
}

impl Builds {
    fn read(&mut self, line: Line, file: &Path) -> Result<(), String> {
        let Some(Target { src_path }) = line.target else {
            return Ok(());
        };
        let package = line.manifest_path.as_deref().and_then(Path::parent);
        let package = package.ok_or("Cargo did not name the target's manifest")?;
        if line.reason == "compiler-artifact" {
            self.artifacts
                .push(Artifact { package: package.to_path_buf(), source: src_path, filenames: line.filenames });
        } else if let Some(message) = line.message {
            self.diagnostic(package, src_path, message, file)?;
        }
        Ok(())
    }

    fn diagnostic(&mut self, package: &Path, root: PathBuf, message: Message, file: &Path) -> Result<(), String> {
        let is_file = |name: &str| same_file(package, Path::new(name), file);
        if message.is_an_error_in(&is_file) {
            return Err(format!("the file does not compile: {}", message.text));
        }
        if let Some(edits) = suggested(message, &is_file) {
            *self
                .reported
                .entry(edits)
                .or_default()
                .entry(root)
                .or_default() += 1;
        }
        Ok(())
    }

    fn unused_in_each(self, file: &Path, compiles: &Membership<'_>) -> Result<BTreeSet<Span>, String> {
        if self.reported.is_empty() {
            return Ok(BTreeSet::new());
        }
        let mut finished = BTreeMap::new();
        for artifact in self.artifacts {
            if compiles(
                &artifact.package,
                &artifact.source,
                &artifact.filenames,
                file,
            )? {
                *finished.entry(artifact.source).or_default() += 1;
            }
        }
        Ok(self
            .reported
            .into_iter()
            .filter(|(_, roots)| roots == &finished)
            .flat_map(|(edits, _)| edits)
            .collect())
    }
}

fn same_file(package: &Path, named: &Path, file: &Path) -> bool {
    let same = |path: &Path| path.canonicalize().is_ok_and(|path| path == file);
    if named.is_absolute() {
        return same(named);
    }
    package.ancestors().any(|base| same(&base.join(named)))
}

/// Cargo places compiler dep-info beside its artifacts. rustc lists each source as a phony rule
/// so a removed input also invalidates the build. Read just those rules, with the owning package
/// as the base of a relative path.
fn compiles(package: &Path, target: &Path, filenames: &[PathBuf], file: &Path) -> Result<bool, String> {
    if same_file(package, target, file) {
        return Ok(true);
    }
    let paths = filenames.iter().flat_map(|artifact| {
        let stem = artifact.file_stem().and_then(std::ffi::OsStr::to_str);
        let without_prefix = stem.and_then(|stem| stem.strip_prefix("lib"));
        [
            Some(artifact.with_extension("d")),
            without_prefix.map(|stem| artifact.with_file_name(format!("{stem}.d"))),
        ]
        .into_iter()
        .flatten()
    });
    for path in paths {
        if let Some(membership) = dep_info(&path, package, target, file)? {
            return Ok(membership);
        }
    }
    Err(format!(
        "Cargo did not supply readable source dependencies for {}",
        target.display()
    ))
}

fn dep_info(path: &Path, package: &Path, target: &Path, file: &Path) -> Result<Option<bool>, String> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let mut source = match std::fs::File::open(path) {
        Ok(file) => file.take(LIMIT + 1),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "reading Cargo dependencies for {}: {error}",
                target.display()
            ));
        }
    };
    let mut printed = String::new();
    source.read_to_string(&mut printed).map_err(|error| {
        format!(
            "reading Cargo dependencies for {}: {error}",
            target.display()
        )
    })?;
    if u64::try_from(printed.len()).map_or(true, |len| len > LIMIT) {
        return Err(format!(
            "Cargo dependencies for {} exceeded the reading limit",
            target.display()
        ));
    }
    let paths = || {
        printed
            .lines()
            .filter_map(|line| line.strip_suffix(':'))
            .map(|line| line.replace("\\ ", " "))
    };
    let includes = |source| paths().any(|path| same_file(package, Path::new(&path), source));
    Ok(includes(target).then(|| includes(file)))
}

impl Message {
    fn is_an_error_in(&self, is_file: &dyn Fn(&str) -> bool) -> bool {
        self.level.starts_with("error") && self.spans.iter().any(|span| is_file(&span.file_name))
    }
}

/// The edits of one report of an unused import in the file, or nothing for any other message.
fn suggested(message: Message, is_file: &dyn Fn(&str) -> bool) -> Option<Vec<Span>> {
    message.code.filter(|code| code.code == "unused_imports")?;
    let mut edits: Vec<Span> = message
        .children
        .into_iter()
        .flat_map(|child| child.spans)
        .filter(|span| span.suggestion_applicability.as_deref() == Some("MachineApplicable") && is_file(&span.file_name))
        .collect();
    for span in &mut edits {
        span.file_name.clear();
    }
    edits.sort();
    (!edits.is_empty()).then_some(edits)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::unused;

    const FINISHED: &str = "{\"reason\":\"build-finished\",\"success\":true}\n";
    const LIBRARY: &str = "/p/src/lib.rs";
    const EXAMPLE: &str = "/p/examples/other.rs";

    fn artifact(root: &str) -> String {
        let line = json!({"reason": "compiler-artifact", "target": {"src_path": root}, "manifest_path": "/p/Cargo.toml"});
        format!("{line}\n")
    }

    fn report(root: &str, file: &Path, start: usize, end: usize) -> String {
        let line = json!({
            "reason": "compiler-message",
            "target": {"src_path": root},
            "manifest_path": "/p/Cargo.toml",
            "message": {
                "level": "warning",
                "message": "unused import",
                "code": {"code": "unused_imports"},
                "children": [{
                    "level": "help",
                    "message": "remove",
                    "spans": [{
                        "file_name": file,
                        "byte_start": start,
                        "byte_end": end,
                        "suggested_replacement": "",
                        "suggestion_applicability": "MachineApplicable"
                    }]
                }]
            }
        });
        format!("{line}\n")
    }

    fn places(printed: &str, file: &Path) -> Result<Vec<(usize, usize)>, String> {
        unused(printed, file, &|_, _, _, _| Ok(true)).map(|found| {
            found
                .iter()
                .map(|span| (span.byte_start, span.byte_end))
                .collect()
        })
    }

    #[test]
    fn an_import_is_unused_only_when_every_build_of_the_file_says_so() {
        let input = tempfile::NamedTempFile::new().expect("a source file");
        let file = input.path().canonicalize().expect("the source path");
        let printed = [
            report(LIBRARY, &file, 0, 5),
            report(LIBRARY, &file, 6, 9),
            artifact(LIBRARY),
            report(LIBRARY, &file, 0, 5),
            artifact(LIBRARY),
            report(EXAMPLE, &file, 0, 5),
            report(EXAMPLE, &file, 10, 15),
            artifact(EXAMPLE),
            FINISHED.to_owned(),
        ]
        .concat();
        assert_eq!(places(&printed, &file), Ok(vec![(0, 5)]));
    }

    #[test]
    fn an_unfinished_check_or_a_check_with_no_unused_imports_has_no_edit() {
        let input = tempfile::NamedTempFile::new().expect("a source file");
        let file = input.path().canonicalize().expect("the source path");
        let finished = format!("{}{FINISHED}", artifact(LIBRARY));
        assert!(places(&finished, &file).is_err_and(|reason| reason.contains("no import")));
        let unfinished = [report(LIBRARY, &file, 0, 5), artifact(LIBRARY)].concat();
        assert!(places(&unfinished, &file).is_err_and(|reason| reason.contains("did not finish")));
    }
    #[test]
    fn a_compiler_error_in_the_file_names_why_no_edit_is_proved() {
        let input = tempfile::NamedTempFile::new().expect("a source file");
        let file = input.path().canonicalize().expect("the source path");
        let error = json!({
            "reason": "compiler-message",
            "target": {"src_path": LIBRARY},
            "manifest_path": "/p/Cargo.toml",
            "message": {
                "level": "error",
                "message": "cannot find value",
                "spans": [{"file_name": file, "byte_start": 0, "byte_end": 1}]
            }
        });
        let printed = format!("{}{error}\n", report(LIBRARY, &file, 0, 5));
        assert!(places(&printed, &file).is_err_and(|reason| reason.contains("does not compile")));
    }
}
