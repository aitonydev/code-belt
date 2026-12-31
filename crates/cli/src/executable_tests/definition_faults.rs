use std::num::NonZeroUsize;

use ait_core::Contract;
use clap::Args;

use super::cli::*;
use super::faults::*;
use super::support::*;
use crate::executable::{CliAdapter, Executable, Unadmitted};

#[derive(Args)]
pub(super) struct JsonOptions {
    /// The name to look for.
    #[arg(long)]
    pub(super) name: String,
    /// A second way to ask for JSON.
    #[arg(long)]
    pub(super) json: bool,
}
struct JsonCli;
impl CliAdapter for JsonCli {
    type Request = Look;
    type Options = JsonOptions;
    type Admission = Root;
    type Context = String;
    fn request(options: JsonOptions) -> Result<Look, clap::Error> {
        Ok(Look { name: options.name })
    }
    fn admit(admission: Root) -> Result<String, Unadmitted<String>> {
        admit_root(admission)
    }
}

#[derive(Args)]
pub(super) struct RootedOptions {
    /// The name to look for.
    #[arg(long)]
    pub(super) name: String,
    /// The root, again.
    #[arg(long)]
    pub(super) root: String,
}
struct RootedCli;
impl CliAdapter for RootedCli {
    type Request = Look;
    type Options = RootedOptions;
    type Admission = Root;
    type Context = String;
    fn request(options: RootedOptions) -> Result<Look, clap::Error> {
        Ok(Look { name: options.name })
    }
    fn admit(admission: Root) -> Result<String, Unadmitted<String>> {
        admit_root(admission)
    }
}

#[test]
fn faults_a_word_or_an_option_that_is_the_hosts_own() {
    let word = example().bind::<Foreign<Describe>>(forget);
    assert_eq!(
        refused(&word),
        [
            "example describe is bound, and the contract has no operation describe",
            "example describe: the word describe is the host's own",
        ]
    );
    let option = unbound()
        .bind::<JsonCli>(look)
        .bind::<SessionsCli>(sessions);
    assert_eq!(
        refused(&option),
        ["example look: the option json is the host's own"]
    );
}

#[test]
fn faults_an_option_that_is_also_an_admission() {
    let both = unbound()
        .bind::<RootedCli>(look)
        .bind::<SessionsCli>(sessions);
    assert_eq!(
        refused(&both),
        ["example look: root is both an option and an admission"]
    );
}

#[test]
fn faults_a_definition_without_a_request_limit_or_a_sentence_of_help() {
    let unlimited = Executable::new(contract, build())
        .about("Answers example questions")
        .bind::<LookCli>(look)
        .bind::<SessionsCli>(sessions);
    assert_eq!(
        refused(&unlimited),
        ["no request limit is set: name the most bytes of a request with request_limit"]
    );
    let silent = Executable::new(contract, build())
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<LookCli>(look)
        .bind::<SessionsCli>(sessions);
    assert_eq!(
        refused(&silent),
        ["example: the command has no sentence of help"]
    );
}

pub(super) fn broken() -> Contract {
    panic!("the operation look declares no ending")
}

#[test]
fn a_contract_that_panics_ends_4_and_never_101() {
    let executable = Executable::new(broken, build())
        .about("Answers example questions")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<LookCli>(look);
    assert_eq!(
        executable.faults(),
        ["the contract cannot be built: the operation look declares no ending"]
    );
    let conclusion = call(
        &executable,
        &["example", "look", "--name", "mail", "--json"],
        b"",
    );
    assert_eq!(conclusion.exit, 4);
    let value: serde_json::Value = serde_json::from_str(&conclusion.stdout).unwrap();
    assert_eq!(
        value["missing"]["what"],
        "example stopped at a fault of its own: the operation look declares no ending"
    );
    assert_eq!(events(), Vec::<String>::new());
}
