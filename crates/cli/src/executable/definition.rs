use std::num::NonZeroUsize;
use std::panic::catch_unwind;
use std::process::ExitCode;

use ait_core::{Contract, Missing};
use std::any::TypeId;

use super::adapter::{CliAdapter, OutcomeOf};
use super::bind::binding;
use super::binding::Binding;
use crate::Build;
use crate::cancellation::Cancellation;

/// An executable, as one chain from its contract to its exit code.
pub struct Executable<'t> {
    pub(super) contract: fn() -> Contract,
    pub(super) build: Build,
    pub(super) about: Option<&'static str>,
    pub(super) limit: Option<NonZeroUsize>,
    pub(super) lacks: Option<fn(&str) -> Vec<Missing>>,
    pub(super) bindings: Vec<Binding<'t>>,
}

impl std::fmt::Debug for Executable<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let commands: Vec<&str> = self.bindings.iter().map(|bound| bound.command).collect();
        formatter
            .debug_struct("Executable")
            .field("build", &self.build)
            .field("limit", &self.limit)
            .field("commands", &commands)
            .finish_non_exhaustive()
    }
}

impl<'t> Executable<'t> {
    /// The executable of the tool whose contract `contract` makes. The factory is called inside
    /// the host's fault frame, so a contract that panics ends the call with 4, never 101.
    #[must_use]
    pub fn new(contract: fn() -> Contract, build: Build) -> Self {
        Self { contract, build, about: None, limit: None, lacks: None, bindings: Vec::new() }
    }

    /// The sentence that `--help` shows for the tool.
    #[must_use]
    pub const fn about(mut self, sentence: &'static str) -> Self {
        self.about = Some(sentence);
        self
    }

    /// The most bytes that a request on standard input may hold. One byte more ends the call with
    /// 64 before any of it is parsed. The bound is part of the definition: without it, the
    /// executable runs nothing.
    #[must_use]
    pub const fn request_limit(mut self, bytes: NonZeroUsize) -> Self {
        self.limit = Some(bytes);
        self
    }

    /// The hook that says, for the key of one operation, what this machine lacks to run it, each
    /// with the command that gets it. `describe` asks it for every operation. Left out: nothing
    /// is ever lacking, so a tool whose operations need something of the machine names it here.
    #[must_use]
    pub const fn lacking(mut self, lacks: fn(&str) -> Vec<Missing>) -> Self {
        self.lacks = Some(lacks);
        self
    }

    /// Binds the operation of `A::Request` to `handler`, under its own command and question.
    ///
    /// The handler returns the outcome of exactly that operation:
    ///
    /// ```
    /// # use ait_core::{Contract, ContractBuilder, Operation, Outcome, OutcomeKind, Properties};
    /// # use ait_cli::{CliAdapter, Executable, Unadmitted};
    /// # #[derive(serde::Deserialize, specta::Type)]
    /// # struct Look { name: String }
    /// # impl Operation for Look {
    /// #     const KEY: &'static str = "look";
    /// #     const COMMAND: &'static str = "example look";
    /// #     const QUESTION: &'static str = "Which records carry this name?";
    /// #     const PROPERTIES: Properties = Properties::READ;
    /// #     const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    /// #     type Answer = Vec<String>;
    /// #     type Gap = String;
    /// #     type Refusal = String;
    /// # }
    /// # #[derive(clap::Args)]
    /// # struct Options { #[arg(long, help = "The name")] name: String }
    /// # #[derive(clap::Args)]
    /// # struct Nothing {}
    /// # struct LookCli;
    /// # impl CliAdapter for LookCli {
    /// #     type Request = Look;
    /// #     type Options = Options;
    /// #     type Admission = Nothing;
    /// #     type Context = ();
    /// #     fn request(options: Options) -> Result<Look, clap::Error> { Ok(Look { name: options.name }) }
    /// #     fn admit(_: Nothing) -> Result<(), Unadmitted<String>> { Ok(()) }
    /// # }
    /// # fn contract() -> Contract { ContractBuilder::new("example", "Example", "example").op::<Look>().build() }
    /// let build = ait_cli::Build::new("1.0.0", None, None);
    /// let executable = Executable::new(contract, build)
    ///     .bind::<LookCli>(|_, look, ()| Outcome::settle(vec![look.name.clone()], 1, Vec::new()));
    /// ```
    ///
    /// A handler whose outcome is that of another operation is not a program:
    ///
    /// ```compile_fail,E0308
    /// # use ait_core::{Contract, ContractBuilder, Operation, Outcome, OutcomeKind, Properties};
    /// # use ait_cli::{CliAdapter, Executable, Unadmitted};
    /// # #[derive(serde::Deserialize, specta::Type)]
    /// # struct Look { name: String }
    /// # impl Operation for Look {
    /// #     const KEY: &'static str = "look";
    /// #     const COMMAND: &'static str = "example look";
    /// #     const QUESTION: &'static str = "Which records carry this name?";
    /// #     const PROPERTIES: Properties = Properties::READ;
    /// #     const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    /// #     type Answer = Vec<String>;
    /// #     type Gap = String;
    /// #     type Refusal = String;
    /// # }
    /// # #[derive(clap::Args)]
    /// # struct Options { #[arg(long, help = "The name")] name: String }
    /// # #[derive(clap::Args)]
    /// # struct Nothing {}
    /// # struct LookCli;
    /// # impl CliAdapter for LookCli {
    /// #     type Request = Look;
    /// #     type Options = Options;
    /// #     type Admission = Nothing;
    /// #     type Context = ();
    /// #     fn request(options: Options) -> Result<Look, clap::Error> { Ok(Look { name: options.name }) }
    /// #     fn admit(_: Nothing) -> Result<(), Unadmitted<String>> { Ok(()) }
    /// # }
    /// # fn contract() -> Contract { ContractBuilder::new("example", "Example", "example").op::<Look>().build() }
    /// let build = ait_cli::Build::new("1.0.0", None, None);
    /// let executable = Executable::new(contract, build)
    ///     .bind::<LookCli>(|_, look, ()| Outcome::settle(look.name.len(), 1, Vec::new()));
    /// ```
    #[must_use]
    pub fn bind<A: CliAdapter + 't>(
        mut self,
        handler: impl Fn(&Cancellation, &A::Request, &A::Context) -> OutcomeOf<A::Request> + 't,
    ) -> Self {
        self.bindings.push(binding::<A>(handler));
        self
    }

    /// Every way in which this definition is not sound, in words; empty when it is. The test of
    /// each executable expects none, and `run` refuses to run with any.
    #[must_use]
    pub fn faults(&self) -> Vec<String> {
        self.faults_with(None)
    }

    /// [`Executable::faults`], and each operation of the contract bound to the Rust type that it
    /// was built from: `requests` are the key and the request type of each operation of the
    /// tool's `ContractBuilder`. A tool's test of its definition calls this.
    #[must_use]
    pub fn faults_against(&self, requests: impl IntoIterator<Item = (&'static str, TypeId)>) -> Vec<String> {
        self.faults_with(Some(&requests.into_iter().collect::<Vec<_>>()))
    }

    fn faults_with(&self, requests: Option<&[(&str, TypeId)]>) -> Vec<String> {
        match catch_unwind(self.contract) {
            Ok(contract) => self.faults_of(&self.tool(&contract), requests),
            Err(payload) => vec![format!(
                "the contract cannot be built: {}",
                crate::call::panic_message(payload.as_ref())
            )],
        }
    }

    /// Runs one call of the command line, from the arguments of the process to its exit code.
    /// `serve` is no command of it: the `mcp` module's `run` answers `serve` and gives every other call
    /// to this one.
    pub fn run(self) -> ExitCode {
        crate::dispatch::frame(|words, cancellation| self.conclude(words, cancellation, &mut std::io::stdin()))
    }
}
