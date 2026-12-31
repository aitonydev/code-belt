use std::cell::RefCell;
use std::ffi::OsString;
use std::num::NonZeroUsize;

use ait_core::{Missing, Outcome};

use super::support::*;
use crate::conclusion::Conclusion;
use crate::executable::{CliAdapter, Executable, OutcomeOf, Unadmitted};
use crate::{Build, Cancellation};

thread_local! {
    /// What happened in one call, in order: each admission and each handler.
    static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn event(what: String) {
    EVENTS.with(|events| events.borrow_mut().push(what));
}

pub(super) fn events() -> Vec<String> {
    EVENTS.with(RefCell::take)
}

/// Admits a root: none is unavailable, `/forbidden` is refused, any other is the context.
pub(super) fn admit_root(root: Root) -> Result<String, Unadmitted<String>> {
    event(format!("admit {:?}", root.root));
    match root.root {
        None => Err(Unadmitted::Unavailable {
            missing: Missing { what: "an admitted root".to_owned(), get_it_with: "give --root <folder>".to_owned() },
        }),
        Some(root) if root == "/forbidden" => Err(Unadmitted::Refused { refusal: format!("the root {root} is not admitted") }),
        Some(root) => Ok(root),
    }
}

/// The text of an outcome: always the word "answered", so a test can show that the text never
/// sets the ending.
fn answered_words<T, G, R>(_: &Outcome<T, G, R>) -> String {
    "answered".to_owned()
}

pub(super) struct LookCli;

impl CliAdapter for LookCli {
    type Request = Look;
    type Options = LookOptions;
    type Admission = Root;
    type Context = String;

    fn request(options: LookOptions) -> Result<Look, clap::Error> {
        Ok(Look { name: options.name })
    }

    fn admit(admission: Root) -> Result<String, Unadmitted<String>> {
        admit_root(admission)
    }

    /// Something must carry the name.
    fn expected(answer: &Vec<String>) -> Option<bool> {
        Some(!answer.is_empty())
    }

    fn text(outcome: &OutcomeOf<Look>) -> String {
        answered_words(outcome)
    }
}

/// `look`, answered under the admitted root: the name `nothing` finds nothing, the name `held`
/// is refused, and the name `panic` is a fault of the handler.
pub(super) fn look(_: &Cancellation, request: &Look, root: &String) -> OutcomeOf<Look> {
    event(format!("look {} under {root}", request.name));
    match request.name.as_str() {
        "nothing" => Outcome::settle(Vec::new(), 0, Vec::new()),
        "held" => Outcome::Refused { refusal: "held".to_owned() },
        "panic" => panic!("the index is out of bounds"),
        name => Outcome::settle(vec![format!("{root}/{name}")], 1, Vec::new()),
    }
}

pub(super) struct SessionsCli;

impl CliAdapter for SessionsCli {
    type Request = Sessions;
    type Options = SessionsOptions;
    type Admission = Nothing;
    type Context = ();

    fn request(options: SessionsOptions) -> Result<Sessions, clap::Error> {
        Ok(Sessions { harness: options.harness })
    }

    fn admit(_: Nothing) -> Result<(), Unadmitted<String>> {
        Ok(())
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "a handler takes its context by reference, and this context is ()"
)]
pub(super) fn sessions(_: &Cancellation, request: &Sessions, (): &()) -> OutcomeOf<Sessions> {
    event(format!("sessions {}", request.harness));
    Outcome::settle(2, 2, Vec::new())
}

pub(super) fn build() -> Build {
    Build::new("1.2.3", Some("886b585"), Some("false"))
}

/// The sound definition of the example tool.
pub(super) fn example() -> Executable<'static> {
    Executable::new(contract, build())
        .about("Answers example questions")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<LookCli>(look)
        .bind::<SessionsCli>(sessions)
}

pub(super) fn call(executable: &Executable<'_>, line: &[&str], input: &[u8]) -> Conclusion {
    let words = line.iter().map(OsString::from).collect();
    executable.conclude(words, Cancellation::default(), &mut &input[..])
}

/// A sound definition, changed by `change`: its faults, and the call that it refuses.
pub(super) fn refused(executable: &Executable<'_>) -> Vec<String> {
    let line = ["example", "look", "--name", "mail", "--root", "/srv"];
    let conclusion = call(executable, &line, b"");
    assert_eq!(conclusion.exit, 4, "{conclusion:?}");
    assert!(
        conclusion
            .stdout
            .starts_with("unavailable: example cannot run: its definition has"),
        "{}",
        conclusion.stdout
    );
    let json = call(executable, &[&line[..], &["--json"]].concat(), b"");
    let value: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        (json.exit, value["kind"].as_str()),
        (4, Some("unavailable"))
    );
    assert_eq!(
        events(),
        Vec::<String>::new(),
        "no admission and no handler ran"
    );
    executable.faults()
}

pub(super) fn unbound() -> Executable<'static> {
    Executable::new(contract, build())
        .about("Answers example questions")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
}
