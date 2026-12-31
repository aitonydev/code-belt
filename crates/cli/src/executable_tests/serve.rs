use clap::{Args, Command};

use super::cli::*;
use super::protocol::*;
use super::rooted::*;

/// An admission that takes the `mcp` module's own option of `serve`.
#[derive(Args)]
struct AllowingRoot {
    /// Look under this root.
    #[arg(long)]
    pub(super) root: Option<String>,
    /// A second way to allow changes.
    #[arg(long)]
    pub(super) allow_changes: bool,
}

impl SessionsRoot for AllowingRoot {
    fn root(self) -> Option<String> {
        self.root
    }
}

#[test]
fn an_admission_that_takes_the_option_of_serve_is_a_fault() {
    let allowing = unbound()
        .bind::<LookCli>(look)
        .bind::<RootedSessionsCli<AllowingRoot>>(rooted_sessions);
    assert_eq!(
        refused(&allowing),
        ["example query sessions: the option allow-changes is the host's own"]
    );
}

#[test]
fn an_operation_that_is_not_served_stays_on_the_command_line_and_off_serve() {
    let tool = protocol_tool();
    assert_eq!(tool.faults(), Vec::<String>::new());
    let matches = tool
        .with_admissions(Command::new("serve"))
        .try_get_matches_from(["serve"])
        .unwrap();
    let keys: Vec<&str> = tool
        .served(&matches)
        .iter()
        .map(|served| served.key)
        .collect();
    assert_eq!(keys, Vec::<&str>::new());
    let served = example();
    let matches = served
        .with_admissions(Command::new("serve"))
        .try_get_matches_from(["serve"])
        .unwrap();
    assert_eq!(
        served.served(&matches).len(),
        2,
        "an operation that leaves SERVED out is served"
    );
}
