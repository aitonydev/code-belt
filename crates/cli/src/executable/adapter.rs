use ait_core::{Missing, Operation, Outcome};
use clap::Args;

/// How one call of the operation `O` ends.
pub type OutcomeOf<O> = Outcome<<O as Operation>::Answer, <O as Operation>::Gap, <O as Operation>::Refusal>;

/// Why an admission gave no context: the operation refuses, or something it needs is missing. It
/// cannot answer, so an admission never decides an operation.
#[derive(Debug)]
pub enum Unadmitted<R> {
    /// The operation will not run with this admission.
    Refused {
        /// Why, in the operation's own refusal type.
        refusal: R,
    },
    /// Something that the operation needs is not there.
    Unavailable {
        /// What is missing, and the command that gets it.
        missing: Missing,
    },
}

impl<R> Unadmitted<R> {
    pub(super) fn outcome<T, G>(self) -> Outcome<T, G, R> {
        match self {
            Self::Refused { refusal } => Outcome::Refused { refusal },
            Self::Unavailable { missing } => Outcome::Unavailable { missing },
        }
    }
}

/// The document of an outside protocol that a complete answer of `O` is.
pub(super) type Document<O> = fn(&<O as Operation>::Answer) -> String;

/// How one operation of a tool meets the command line: its request, the options that build it,
/// the admission that the request cannot carry, and how an outcome reads.
pub trait CliAdapter {
    /// The request type that declares the operation; the contract holds it.
    type Request: Operation + 'static;
    /// The options that build the request on the command line.
    type Options: Args;
    /// The options that are no part of a request: what the caller admits, such as a provider or
    /// a root. They stay on the command line beside `--request -`, and `serve` reads them once.
    type Admission: Args + 'static;
    /// What the admission gives the handler.
    type Context;

    /// The request that the options build. An error ends the call with 64.
    fn request(options: Self::Options) -> Result<Self::Request, clap::Error>;

    /// The context that the admission gives, on every path, before the handler.
    fn admit(admission: Self::Admission) -> Result<Self::Context, Unadmitted<<Self::Request as Operation>::Refusal>>;

    /// Whether a complete answer meets the caller's expectation: `Some(false)` ends 1. Asked of a
    /// complete answer only. Left out: no expectation.
    fn expected(_answer: &<Self::Request as Operation>::Answer) -> Option<bool> {
        None
    }

    /// The outcome for a person. Left out: its wire form.
    fn text(outcome: &OutcomeOf<Self::Request>) -> String {
        serde_json::to_string(outcome).unwrap_or_default()
    }

    /// The document of an outside protocol that a complete answer is, such as the JSON object of
    /// headers that an MCP `headersHelper` prints. With it, the command takes `--form protocol`:
    /// a complete answer prints this document on standard output and nothing else, and any other
    /// ending prints nothing there and its outcome as JSON on standard error. Left out: the
    /// operation has no protocol form, and its command has no `--form`.
    const PROTOCOL: Option<Document<Self::Request>> = None;

    /// Whether `serve` lists and answers the operation. Left out: it does. An operation whose answer must never reach a
    /// model's context, such as a protocol document that holds a token, says `false`: it stays
    /// on the command line, and `serve` neither lists nor answers it.
    const SERVED: bool = true;
}
