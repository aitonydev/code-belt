use ait_core::OutcomeKind;

/// An operation that has ended: what goes to standard output, and the exit code.
#[derive(Debug)]
pub struct Settled {
    pub(crate) output: String,
    /// What goes to standard error: empty but for the protocol form, which puts there every
    /// ending that is not a complete answer.
    pub(crate) diagnostic: String,
    pub(crate) exit: u8,
    pub(crate) kind: OutcomeKind,
}

impl Settled {
    /// What goes to standard output: the outcome as text, or as JSON in the wire form of the
    /// contract, which a server answers with.
    pub fn output(&self) -> &str {
        &self.output
    }

    /// How the call ended.
    #[must_use]
    pub const fn kind(&self) -> OutcomeKind {
        self.kind
    }

    /// This ending, with the exit code of `part` when that one is the more serious: a call that
    /// answers several questions ends no better than its worst. Exit codes rise with seriousness.
    #[must_use]
    pub fn no_better_than(mut self, part: &Self) -> Self {
        self.exit = self.exit.max(part.exit);
        self
    }
}

/// The explicit choice to carry out a previewed operation's plan.
/// Flatten this into CLI options and pass the request's `apply` value on other surfaces.
#[derive(Clone, Copy, Debug, Default, clap::Args)]
pub struct Apply {
    /// Carry out the plan; without this option only show it.
    #[arg(long)]
    pub apply: bool,
}

impl Apply {
    /// Gives the exact plan to the writer only with explicit permission.
    /// The writer owns freshness checks and must refuse stale input before writing.
    pub fn effect<P, D, R>(self, plan: P, apply: impl FnOnce(P) -> Result<D, R>) -> Result<ait_core::Effected<P, D>, R> {
        if self.apply {
            apply(plan).map(|done| ait_core::Effected::Applied { done })
        } else {
            Ok(ait_core::Effected::Planned { plan })
        }
    }
}
