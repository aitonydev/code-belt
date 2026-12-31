use crate::cancellation::Cancellation;
use crate::settled::Settled;
use std::panic::{AssertUnwindSafe, catch_unwind};

use ait_core::{EXPECTATION_NOT_MET_EXIT, Missing, Outcome, exit_code};
use serde::Serialize;

/// One call of an executable, after its arguments were read.
#[derive(Debug)]
pub struct Call {
    pub(crate) json: bool,
    pub(crate) cancellation: Cancellation,
}

impl Call {
    /// Renders an untyped JSON document with stable object keys.
    #[must_use]
    pub fn json_value(mut value: serde_json::Value) -> String {
        value.sort_all_objects();
        value.to_string()
    }

    /// A call of a served operation: its outcome is JSON, and `cancellation` is the flag that the
    /// server sets for it.
    #[must_use]
    pub(crate) const fn served(cancellation: Cancellation) -> Self {
        Self { json: true, cancellation }
    }

    /// Whether the caller asked the operation to stop.
    pub const fn cancelled(&self) -> &Cancellation {
        &self.cancellation
    }

    /// Runs the operation of this call, the command `command`. A panic of the operation ends as
    /// `unavailable`, with exit 4, on every path that reaches an operation: the options, a
    /// request on standard input, and a served call.
    pub(crate) fn guarded(&self, command: &str, operation: impl FnOnce() -> Settled) -> Settled {
        catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|payload| self.fault(command, payload.as_ref()))
    }

    /// Ends the call with its outcome. The exit code is the code of the outcome kind.
    ///
    /// `text` writes the outcome for a person. With `--json` it is not called, and the outcome
    /// goes out in the wire form of the contract.
    pub fn settle<T, G, R>(&self, outcome: &Outcome<T, G, R>, text: impl FnOnce(&Outcome<T, G, R>) -> String) -> Settled
    where
        T: Serialize,
        G: Serialize,
        R: Serialize,
    {
        Settled {
            output: self.output(outcome, text),
            diagnostic: String::new(),
            exit: exit_code(outcome.kind()),
            kind: outcome.kind(),
        }
    }

    /// Ends a call that carries an expectation, so that its answer is read as yes or no.
    ///
    /// `met` is asked only about a complete answer. An incomplete answer says neither yes nor no:
    /// it ends with the code of `incomplete`, whatever it holds.
    pub fn settle_expecting<T, G, R>(
        &self,
        outcome: &Outcome<T, G, R>,
        met: impl FnOnce(&T) -> bool,
        text: impl FnOnce(&Outcome<T, G, R>) -> String,
    ) -> Settled
    where
        T: Serialize,
        G: Serialize,
        R: Serialize,
    {
        let exit = match outcome {
            Outcome::Answered { value, .. } if !met(value) => EXPECTATION_NOT_MET_EXIT,
            _ => exit_code(outcome.kind()),
        };
        Settled { output: self.output(outcome, text), diagnostic: String::new(), exit, kind: outcome.kind() }
    }

    /// Ends a call in the protocol form: a complete answer is the document of an outside
    /// protocol, such as the JSON headers that an MCP `headersHelper` prints, and it alone goes
    /// to standard output. Any other ending leaves standard output empty, so the protocol's
    /// reader never takes it for a document, and puts the outcome in the wire form of the
    /// contract on standard error. The exit code is the code of the outcome kind, as always.
    #[expect(
        clippy::expect_used,
        reason = "a contract type derives Serialize and has string keys, which serde_json always writes"
    )]
    pub(crate) fn settle_protocol<T, G, R>(outcome: &Outcome<T, G, R>, document: impl FnOnce(&T) -> String) -> Settled
    where
        T: Serialize,
        G: Serialize,
        R: Serialize,
    {
        let (output, diagnostic) = match outcome {
            Outcome::Answered { value, .. } => (document(value), String::new()),
            _ => (
                String::new(),
                serde_json::to_string(outcome).expect("a contract type is JSON"),
            ),
        };
        Settled { output, diagnostic, exit: exit_code(outcome.kind()), kind: outcome.kind() }
    }

    /// Ends a call whose operation panicked: the outcome is `unavailable`, with exit 4, never
    /// Rust's own 101. The message of the panic is already on standard error.
    pub(crate) fn fault(&self, command: &str, payload: &(dyn std::any::Any + Send)) -> Settled {
        self.unavailable(Missing {
            what: format!(
                "{command} stopped at a fault of its own: {}",
                panic_message(payload)
            ),
            get_it_with: "a build of the tool without this fault; report the command line and standard error".to_owned(),
        })
    }

    /// Ends a call that cannot reach its operation, because the executable itself lacks
    /// `missing`: exit 4, never Rust's own 101.
    pub(crate) fn unavailable(&self, missing: Missing) -> Settled {
        let outcome: Outcome<(), (), ()> = Outcome::Unavailable { missing };
        self.settle(&outcome, |outcome| match outcome {
            Outcome::Unavailable { missing } => missing.to_string(),
            _ => String::new(),
        })
    }

    #[expect(
        clippy::expect_used,
        reason = "a contract type derives Serialize and has string keys, which serde_json always writes"
    )]
    fn output<T, G, R>(&self, outcome: &Outcome<T, G, R>, text: impl FnOnce(&Outcome<T, G, R>) -> String) -> String
    where
        T: Serialize,
        G: Serialize,
        R: Serialize,
    {
        if self.json {
            serde_json::to_string(outcome).expect("a contract type is JSON")
        } else {
            text(outcome)
        }
    }
}

/// The message of a panic, from its payload.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_owned())
}
