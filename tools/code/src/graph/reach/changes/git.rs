//! Git reads the index or a named pair of trees without filters. The child receives no `GIT_`
//! variable, so no environment can point it at another repository or index.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;

use code_contract::{ChangeSet, Gap, Refusal, WorkspacePath};

use self::objects::Objects;
use crate::graph::process;
use crate::question::Ending;
use crate::session::NoAnswer;

mod objects;

#[derive(Eq, PartialEq)]
pub(super) struct Touched {
    pub before: Option<Side>,
    pub after: Option<Side>,
}

#[derive(Eq, PartialEq)]
pub(super) struct Side {
    pub file: WorkspacePath,
    pub object: String,
    pub regular: bool,
}

pub(super) struct Git<'a> {
    root: &'a Path,
    stop: &'a dyn Fn() -> bool,
    before: String,
    after: String,
    objects: RefCell<Objects>,
}

impl<'a> Git<'a> {
    pub(super) fn open(root: &'a Path, change: &ChangeSet, stop: &'a dyn Fn() -> bool) -> Result<Self, Ending> {
        let mut git = Self { root, stop, before: "HEAD".to_owned(), after: String::new(), objects: RefCell::default() };
        if let ChangeSet::Range { base, head } = change {
            git.before = git.tree(base.as_str())?;
            git.after = git.tree(head.as_str())?;
        }
        Ok(git)
    }

    pub(super) fn touched(&self) -> Result<Vec<Touched>, Ending> {
        let mut args = vec![
            "diff",
            "--raw",
            "-z",
            "--no-abbrev",
            "--relative",
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
        ];
        if self.after.is_empty() {
            args.push("--cached");
        } else {
            args.extend([self.before.as_str(), self.after.as_str()]);
        }
        args.push("--");
        let text = parse_utf8(self.run(args)?)?;
        let mut fields = text.split_terminator('\0');
        let mut touched = Vec::new();
        while let Some(record) = fields.next() {
            touched.push(touched_file(record, &mut fields)?);
        }
        Ok(touched)
    }

    pub(super) fn text(&self, side: &Side) -> Result<String, Ending> {
        parse_utf8(self.blob(side)?)
    }

    /// Says which contents the caller will ask for, so that Git gives many in one run.
    pub(super) fn expect(&self, touched: &[Touched]) -> Result<(), Ending> {
        let wanted: BTreeSet<_> = touched
            .iter()
            .flat_map(|entry| entry.before.iter().chain(&entry.after))
            .filter(|side| side.regular)
            .map(|side| side.object.as_str())
            .collect();
        if !wanted.is_empty() {
            let sizes = self.feed(&["cat-file", "--batch-check"], &wanted, wanted.len() * 128)?;
            self.objects.borrow_mut().sizes = objects::sizes(&parse_utf8(sizes)?);
        }
        Ok(())
    }

    pub(super) fn blob(&self, side: &Side) -> Result<Vec<u8>, Ending> {
        let mut objects = self.objects.borrow_mut();
        if let Some(held) = objects.held.get(&side.object) {
            return Ok(held.clone());
        }
        let (batch, bytes) = objects
            .next(&side.object)
            .ok_or_else(|| failed(format!("Git holds no blob {}", side.object)))?;
        let printed = self.feed(&["cat-file", "--batch"], &batch, bytes)?;
        let read = objects::contents(&printed).ok_or_else(|| failed("Git returned an invalid batch of blobs".to_owned()))?;
        objects.keep(read);
        objects
            .held
            .get(&side.object)
            .cloned()
            .ok_or_else(|| failed(format!("Git returned no blob {}", side.object)))
    }

    /// The paths whose live workspace or index differs from the selected snapshot, each as a gap.
    pub(super) fn drift(&self) -> Result<Vec<Gap>, Ending> {
        let worktree = parse_utf8(self.run([
            "diff-files",
            "--name-only",
            "-z",
            "--relative",
            "--no-ext-diff",
            "--no-textconv",
            "--",
        ])?)?;
        let index = if self.after.is_empty() {
            String::new()
        } else {
            parse_utf8(self.run([
                "diff-index",
                "--cached",
                "--name-only",
                "-z",
                "--relative",
                "--no-ext-diff",
                "--no-textconv",
                &self.after,
                "--",
            ])?)?
        };
        let others = parse_utf8(self.run([
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ])?)?;
        [&worktree, &index, &others]
            .into_iter()
            .flat_map(|names| names.split_terminator('\0'))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|word| {
                Ok(crate::answer::no_verdict(
                    path(Some(word))?,
                    Vec::new(),
                    "the live workspace differs from the selected Git snapshot".to_owned(),
                ))
            })
            .collect()
    }

    fn tree(&self, revision: &str) -> Result<String, Ending> {
        let wanted = format!("{revision}^{{tree}}");
        let text = parse_utf8(self.run(["rev-parse", "--verify", "--end-of-options", &wanted])?)?;
        Ok(text.trim().to_owned())
    }

    fn run<'b>(&self, args: impl IntoIterator<Item = &'b str>) -> Result<Vec<u8>, Ending> {
        process::run("git", safely(args), self.root, environment(), self.stop).map_err(no_answer)
    }

    /// A run that reads the names of `objects`, one on each line, and prints at most `limit` bytes.
    fn feed(&self, args: &[&str], objects: &BTreeSet<&str>, limit: usize) -> Result<Vec<u8>, Ending> {
        let names: String = objects.iter().flat_map(|object| [object, "\n"]).collect();
        process::feed(
            "git",
            safely(args.iter().copied()),
            self.root,
            environment(),
            (names.into_bytes(), limit),
            self.stop,
        )
        .map_err(no_answer)
    }
}

fn safely<'b>(args: impl IntoIterator<Item = &'b str>) -> Vec<OsString> {
    let safe = [
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
    ];
    safe.into_iter().chain(args).map(OsString::from).collect()
}

fn environment() -> BTreeMap<OsString, OsString> {
    std::env::vars_os()
        .filter(|(name, _)| !name.to_string_lossy().starts_with("GIT_"))
        .collect()
}

fn no_answer(error: NoAnswer) -> Ending {
    match error {
        NoAnswer::Stopped => Ending::Cancelled,
        NoAnswer::Failed(_, reason) => failed(reason),
    }
}

fn touched_file<'a>(record: &str, fields: &mut impl Iterator<Item = &'a str>) -> Result<Touched, Ending> {
    let header: Vec<_> = record.split_ascii_whitespace().collect();
    let &[old_mode, new_mode, old_object, new_object, status] = header.as_slice() else {
        return Err(failed("Git returned an invalid change record".to_owned()));
    };
    let first = path(fields.next())?;
    let (before, after) = match status.as_bytes().first() {
        Some(b'A') => (None, Some(first)),
        Some(b'D') => (Some(first), None),
        Some(b'R') => (Some(first), Some(path(fields.next())?)),
        Some(b'M' | b'T') => (Some(first.clone()), Some(first)),
        _ => {
            return Err(failed(format!(
                "Git returned unsupported change status {status}"
            )));
        }
    };
    Ok(Touched { before: side(before, old_mode, old_object)?, after: side(after, new_mode, new_object)? })
}

fn side(file: Option<WorkspacePath>, mode: &str, object: &str) -> Result<Option<Side>, Ending> {
    let Some(file) = file else { return Ok(None) };
    if !matches!(object.len(), 40 | 64) || !object.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(failed("Git returned an invalid object ID".to_owned()));
    }
    Ok(Some(Side {
        file,
        object: object.to_owned(),
        regular: matches!(mode.trim_start_matches(':'), "100644" | "100755"),
    }))
}

fn path(field: Option<&str>) -> Result<WorkspacePath, Ending> {
    let word = field.ok_or_else(|| failed("Git returned an incomplete path record".to_owned()))?;
    WorkspacePath::parse(word).map_err(|error| failed(error.to_string()))
}

fn parse_utf8(bytes: Vec<u8>) -> Result<String, Ending> {
    String::from_utf8(bytes).map_err(|_| failed("the selected Git data is not UTF-8".to_owned()))
}

fn failed(reason: String) -> Ending {
    Refusal::WorkspaceNotRead { reason }.into()
}
