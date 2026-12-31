use ait_core::{Missing, Outcome};
use clap::{Args, Command};

use super::cli::*;
use super::support::*;
use crate::executable::{CliAdapter, Executable, OutcomeOf, Unadmitted};
use crate::{Call, Cancellation};

/// The root of `Root` again, in a kind of its own: one name, declared alike.
#[derive(Args)]
struct AlsoRoot {
    /// Count under this root. Left out: none is admitted, and the call is unavailable.
    #[arg(long)]
    pub(super) root: Option<String>,
}

/// The name `root` again, declared as a number: one name, declared two ways.
#[derive(Args)]
struct NumberedRoot {
    /// Count under the root of this number.
    #[arg(long)]
    pub(super) root: Option<u32>,
}

/// `query sessions`, admitted under a root by `AlsoRoot` or by `NumberedRoot`.
pub(super) struct RootedSessionsCli<A>(std::marker::PhantomData<A>);

/// The root that an admission of `query sessions` names, in words.
pub(super) trait SessionsRoot: Args + 'static {
    fn root(self) -> Option<String>;
}

impl SessionsRoot for AlsoRoot {
    fn root(self) -> Option<String> {
        self.root
    }
}

impl SessionsRoot for NumberedRoot {
    fn root(self) -> Option<String> {
        self.root.map(|root| root.to_string())
    }
}

impl<A: SessionsRoot> CliAdapter for RootedSessionsCli<A> {
    type Request = Sessions;
    type Options = SessionsOptions;
    type Admission = A;
    type Context = String;

    fn request(options: SessionsOptions) -> Result<Sessions, clap::Error> {
        Ok(Sessions { harness: options.harness })
    }

    fn admit(admission: A) -> Result<String, Unadmitted<String>> {
        let root = admission.root();
        event(format!("admit sessions {root:?}"));
        root.ok_or_else(|| Unadmitted::Unavailable {
            missing: Missing { what: "an admitted root".to_owned(), get_it_with: "give --root <folder>".to_owned() },
        })
    }
}

pub(super) fn rooted_sessions(_: &Cancellation, request: &Sessions, root: &String) -> OutcomeOf<Sessions> {
    event(format!("sessions {} under {root}", request.harness));
    Outcome::settle(2, 2, Vec::new())
}

/// The example tool whose two kinds of admission both declare `--root`, alike.
fn shared_root() -> Executable<'static> {
    unbound()
        .bind::<LookCli>(look)
        .bind::<RootedSessionsCli<AlsoRoot>>(rooted_sessions)
}

#[test]
fn two_kinds_of_admission_may_share_a_name_declared_alike() {
    let shared = shared_root();
    assert_eq!(shared.faults(), Vec::<String>::new());
    let line = [
        "example",
        "query",
        "sessions",
        "--harness",
        "codex",
        "--root",
        "/srv",
    ];
    let counted = call(&shared, &line, b"");
    assert_eq!(
        (counted.exit, counted.stdout.as_str()),
        (
            0,
            r#"{"kind":"answered","value":2,"coverage":{"population":2}}"#
        )
    );
    assert_eq!(
        events(),
        ["admit sessions Some(\"/srv\")", "sessions codex under /srv"]
    );
}

#[test]
fn two_kinds_of_admission_that_declare_one_name_two_ways_are_a_fault_that_names_both() {
    let numbered = unbound()
        .bind::<LookCli>(look)
        .bind::<RootedSessionsCli<NumberedRoot>>(rooted_sessions);
    assert_eq!(
        refused(&numbered),
        ["serve: root is an admission of example look and of example query sessions, declared two ways"]
    );
}

#[test]
fn serve_reads_a_shared_admission_once_and_gives_it_to_each_kind_that_declares_it() {
    let shared = shared_root();
    let mut line = shared.with_admissions(Command::new("serve"));
    let matches = line
        .try_get_matches_from_mut(["serve", "--root", "/srv"])
        .unwrap();
    let help = line.render_long_help().to_string();
    assert_eq!(help.matches("--root").count(), 1, "{help}");
    let call = Call::served(Cancellation::default());
    let answers: Vec<(&str, serde_json::Value)> = shared
        .served(&matches)
        .into_iter()
        .map(|mut operation| {
            let params = match operation.key {
                "look" => serde_json::json!({"name": "mill"}),
                _ => serde_json::json!({"harness": "codex"}),
            };
            let settled = operation.answer(&call, params).unwrap();
            (
                operation.key,
                serde_json::from_str(settled.output()).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        answers,
        [
            (
                "look",
                serde_json::json!({"kind": "answered", "value": ["/srv/mill"], "coverage": {"population": 1}})
            ),
            (
                "query-sessions",
                serde_json::json!({"kind": "answered", "value": 2, "coverage": {"population": 2}})
            ),
        ]
    );
    assert_eq!(
        events(),
        [
            "admit Some(\"/srv\")",
            "look mill under /srv",
            "admit sessions Some(\"/srv\")",
            "sessions codex under /srv"
        ]
    );
}
