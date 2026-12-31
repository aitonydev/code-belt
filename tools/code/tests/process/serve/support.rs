//! The helpers of the `code-belt serve` tests: a workspace of two files, a fake-free running server
//! with its client pipes, and the process table reads that show what a server left behind.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::asking::path_with_tsrs;

/// A workspace of two files: `greet` is declared in one and called once in the other.
pub(crate) fn two_files() -> TempDir {
    let root = tempfile::tempdir().expect("a temporary folder");
    let files = [
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }, "include": ["src"] }"#,
        ),
        (
            "src/greet.ts",
            "export function greet(name: string): string {\n  return `hello ${name}`;\n}\n",
        ),
        (
            "src/main.ts",
            "import { greet } from './greet';\n\nexport const line = greet('mill');\n",
        ),
    ];
    for (path, text) in files {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(file, text).expect("a file of the workspace");
    }
    // The packages are installed, as a project's are before a question is asked of it.
    std::fs::create_dir_all(root.path().join("node_modules")).expect("installed packages");
    root
}

/// The request of `refs` for `greet`, in the wire form of the contract.
pub(super) fn greet_request() -> Value {
    json!({ "target": { "kind": "symbol", "file": "src/greet.ts", "name": ["greet"] } })
}

/// A running `code-belt serve`, and the client side of its two pipes.
pub(crate) struct Server {
    pub(crate) child: Child,
    pub(crate) input: Option<ChildStdin>,
    pub(crate) output: BufReader<ChildStdout>,
    pub(crate) next: u64,
}

impl Server {
    /// The server with one typed tool for each operation and structured results: the surface
    /// whose outcome is compared with the command line's and the plain method's.
    pub(crate) fn start(root: &Path, options: &[&str]) -> Self {
        let typed: Vec<&str> = ["--structured", "--operations"]
            .into_iter()
            .chain(options.iter().copied())
            .collect();
        Self::spoken(root, &typed)
    }

    /// The server as a client starts it: the one command tool, answered in text.
    pub(crate) fn spoken(root: &Path, options: &[&str]) -> Self {
        let mut child = crate::asking::command()
            .arg("serve")
            .args(options)
            .current_dir(root)
            .env("PATH", path_with_tsrs())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start code-belt serve");
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().expect("the output of the server"));
        Self { child, input, output, next: 1 }
    }

    /// Sends one request and reads its answer.
    pub(crate) fn ask(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next;
        self.next += 1;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let input = self.input.as_mut().expect("the input is open");
        writeln!(input, "{message}").expect("write to the server");
        input.flush().expect("flush to the server");
        let mut line = String::new();
        self.output.read_line(&mut line).expect("read the server");
        let answer: Value = serde_json::from_str(&line).expect("one JSON answer on its line");
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    /// Closes the input, and waits at most `bound` for the server to end.
    pub(super) fn close(&mut self, bound: Duration) -> Option<std::process::ExitStatus> {
        drop(self.input.take());
        let started = Instant::now();
        while started.elapsed() < bound {
            if let Some(status) = self.child.try_wait().expect("the state of the server") {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Every process below `pid`, read from `/proc`.
pub(super) fn descendants(pid: u32) -> Vec<u32> {
    let parents: Vec<(u32, u32)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .filter_map(|child| Some((child, parent_of(child)?)))
        .collect();
    let mut found = Vec::new();
    let mut waiting = vec![pid];
    while let Some(parent) = waiting.pop() {
        let children = parents
            .iter()
            .filter(|(_, of)| *of == parent)
            .map(|(child, _)| *child);
        found.extend(children.clone());
        waiting.extend(children);
    }
    found
}

/// The parent that the kernel gives a process. The `children` file of a thread is no substitute: a
/// child moves to another thread when the one that started it ends, and a reader can miss it there.
fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// Whether `pid` is a process that still runs: not gone, and not a zombie.
pub(super) fn runs(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
    })
}

/// Waits at most `bound` for every one of `pids` to stop running; gives the ones that still run.
pub(super) fn still_running(pids: &[u32], bound: Duration) -> Vec<u32> {
    let started = Instant::now();
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|pid| runs(*pid)).collect();
        if left.is_empty() || started.elapsed() > bound {
            return left;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The processes below `pid` that still run.
pub(super) fn running_below(pid: u32) -> Vec<u32> {
    descendants(pid)
        .into_iter()
        .filter(|pid| runs(*pid))
        .collect()
}

/// A workspace where `greet` is also a local name in 100 other files, so that a question
/// about it asks for definitions at 6,500 local identifier positions in 100 files.
pub(super) fn slow_workspace() -> TempDir {
    let root = two_files();
    // Keep project loading small and make definition requests dominate the timed question.
    // Half of a cold 1,500-file question could still be its uninterruptible reference request.
    let reads = std::iter::repeat_n("greet", 64)
        .collect::<Vec<_>>()
        .join(" + ");
    for index in 0..100 {
        std::fs::write(
            root.path().join(format!("src/f{index}.ts")),
            format!("export function f{index}(): number {{ const greet = {index}; return {reads}; }}\n"),
        )
        .expect("a file of the workspace");
    }
    root
}

/// The request of `refs` for `line` in `src/main.ts`: a question about one file only.
pub(super) fn line_request() -> Value {
    json!({ "target": { "kind": "symbol", "file": "src/main.ts", "name": ["line"] } })
}
