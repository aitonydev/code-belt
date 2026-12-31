//! A request that the process tier sends to the executable in a folder with no language server,
//! so that an answer that needs a provider is refused rather than given. Shared by the tests of
//! `show` of a snippet and of the declarations that a provider cannot read.

use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};

use serde_json::Value;

/// One call of the executable on a request from standard input, in a folder with no program on its
/// path. `command` names the operation.
pub(crate) fn ask_without_a_provider(command: &[&str], request: &Value, root: &Path) -> Output {
    let mut child = crate::asking::command()
        .args(command)
        .args(["--request", "-", "--json", "--workspace"])
        .arg(root)
        .env("PATH", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start code");
    child
        .stdin
        .take()
        .expect("request input")
        .write_all(request.to_string().as_bytes())
        .expect("write the request");
    child.wait_with_output().expect("code answers")
}
