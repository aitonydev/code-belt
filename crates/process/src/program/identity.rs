//! Checks a pinned program's reported version before returning its execution path.
use std::{collections::BTreeMap, path::Path, time::Duration};

use crate::{Bounds, End, Input, NativeRunner, Request, Runner};

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn check(program: &Path, expected: &str) -> Result<String, String> {
    let folder = program
        .parent()
        .filter(|_| program.is_absolute())
        .ok_or("the version check requires an absolute program path")?;
    let request = Request {
        program: program.as_os_str().to_owned(),
        args: vec!["--version".into()],
        cwd: folder.to_owned(),
        environment: BTreeMap::new(),
        stdin: Input::Closed,
    };
    let report = NativeRunner.run(request, version_bounds(), &|| false);
    let label = program.display();
    match report.end {
        End::Finished(status) if status.success() => {}
        End::NotStarted { reason } => {
            return Err(format!("could not start {label} --version: {reason}"));
        }
        other => return Err(format!("{label} --version failed: {other:?}")),
    }
    let first = String::from_utf8_lossy(&report.stdout);
    let line = first.lines().next().unwrap_or_default().trim();
    if first_version(line) != Some(expected) {
        return Err(format!(
            "{label} --version reported {line:?}, expected version {expected}"
        ));
    }
    Ok(line.to_owned())
}

fn first_version(line: &str) -> Option<&str> {
    line.split_ascii_whitespace()
        .map(|part| part.strip_prefix('v').unwrap_or(part))
        .find(|part| part.as_bytes().first().is_some_and(u8::is_ascii_digit))
}

fn version_bounds() -> Bounds {
    Bounds {
        deadline: Bounds::deadline_after(VERSION_TIMEOUT),
        grace: Duration::from_millis(100),
        settlement: Duration::from_secs(1),
        poll_interval: Duration::from_millis(2),
        stdout_limit: 8 * 1024,
        stderr_limit: 8 * 1024,
        stderr_tail: 512,
    }
}
