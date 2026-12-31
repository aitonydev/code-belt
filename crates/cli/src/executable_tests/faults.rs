use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::Deserialize;
use specta::Type;

use super::cli::*;
use super::support::*;
use crate::Cancellation;
use crate::executable::{CliAdapter, OutcomeOf, Unadmitted};

#[test]
fn faults_an_operation_of_the_contract_that_is_not_bound() {
    let faults = refused(&unbound().bind::<LookCli>(look));
    assert_eq!(
        faults,
        ["the operation query-sessions of the contract is not bound"]
    );
}

#[test]
fn faults_an_operation_bound_twice() {
    let twice = unbound()
        .bind::<LookCli>(look)
        .bind::<LookCli>(look)
        .bind::<SessionsCli>(sessions);
    assert_eq!(
        refused(&twice),
        [
            "example look is bound twice",
            "the operation look is bound 2 times"
        ]
    );
}

struct LookAlikeCli;

impl CliAdapter for LookAlikeCli {
    type Request = LookAlike;
    type Options = LookOptions;
    type Admission = Root;
    type Context = String;

    fn request(options: LookOptions) -> Result<LookAlike, clap::Error> {
        Ok(LookAlike { name: options.name })
    }

    fn admit(admission: Root) -> Result<String, Unadmitted<String>> {
        admit_root(admission)
    }
}

fn look_alike(_: &Cancellation, request: &LookAlike, _: &String) -> OutcomeOf<LookAlike> {
    event(format!("look-alike {}", request.name));
    Outcome::settle(Vec::new(), 0, Vec::new())
}

#[test]
fn faults_a_binding_of_the_same_key_with_another_request_type() {
    let alike = unbound()
        .bind::<LookAlikeCli>(look_alike)
        .bind::<SessionsCli>(sessions);
    let faults = alike.faults_against(builder().requests());
    assert_eq!(faults.len(), 2, "{faults:?}");
    assert_eq!(
        faults[0],
        "example look is bound with the request type ait_cli::executable::tests::support::LookAlike, and the contract declares another for look"
    );
    assert_eq!(faults[1], "the operation look of the contract is not bound");
}

/// A request with a name.
pub(super) trait Named {
    fn name(&self) -> &str;
}

/// The adapter of a request that the contract does not hold.
pub(super) struct Foreign<O>(std::marker::PhantomData<O>);

impl<O> CliAdapter for Foreign<O>
where
    O: Operation<Refusal = String> + From<LookOptions> + 'static,
{
    type Request = O;
    type Options = LookOptions;
    type Admission = Nothing;
    type Context = ();

    fn request(options: LookOptions) -> Result<O, clap::Error> {
        Ok(O::from(options))
    }

    fn admit(_: Nothing) -> Result<(), Unadmitted<String>> {
        Ok(())
    }
}

/// The handler of a foreign request: it is never reached, because the definition has a fault.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "a handler takes its context by reference, and this context is ()"
)]
pub(super) fn forget<O>(_: &Cancellation, request: &O, (): &()) -> OutcomeOf<O>
where
    O: Operation<Answer = (), Gap = String, Refusal = String> + Named,
{
    event(format!("forget {}", request.name()));
    Outcome::settle((), 0, Vec::new())
}

#[test]
fn faults_a_binding_that_the_contract_does_not_hold() {
    let foreign = example().bind::<Foreign<Forget>>(forget);
    assert_eq!(
        refused(&foreign),
        ["example forget is bound, and the contract has no operation forget"]
    );
}

#[test]
fn faults_an_operation_that_is_the_noun_of_another() {
    let nested = example().bind::<Foreign<LookAgain>>(forget);
    assert_eq!(
        refused(&nested),
        [
            "example look again is bound, and the contract has no operation look-again",
            "example look and example look again: an operation cannot be the noun of another",
        ]
    );
}

/// Declares a request that the contract does not hold, with a name, under `command`.
macro_rules! foreign {
    ($request:ident, $key:literal, $command:literal) => {
        #[derive(Debug, Deserialize, Type)]
        #[serde(deny_unknown_fields)]
        pub(super) struct $request {
            name: String,
        }

        impl Operation for $request {
            const KEY: &'static str = $key;
            const COMMAND: &'static str = $command;
            const QUESTION: &'static str = "Forget this name.";
            const PROPERTIES: Properties = Properties::READ;
            const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
            type Answer = ();
            type Gap = String;
            type Refusal = String;
        }

        impl From<LookOptions> for $request {
            fn from(options: LookOptions) -> Self {
                Self { name: options.name }
            }
        }

        impl Named for $request {
            fn name(&self) -> &str {
                &self.name
            }
        }
    };
}

foreign!(Forget, "forget", "example forget");
foreign!(LookAgain, "look-again", "example look again");
foreign!(Describe, "describe", "example describe");
