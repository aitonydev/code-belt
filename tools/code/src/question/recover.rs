//! `change recover`: puts back the receipt of an applied change, through the change owner. A file that
//! changed since the change refuses the whole recovery, and nothing is written.

use ait_core::Outcome;
use code_contract::{ChangeRecover, ChangeRecoverOutcome};

use crate::{Code, change};

use super::{Ending, settled};

impl Code {
    /// Puts back a receipt: each file that still holds what the change wrote gets the bytes that it
    /// held before. A file that changed since refuses the whole recovery before any write. A file
    /// that changes after that read is not put back: its gap names it, the files after it are not
    /// put back either, and the receipt is kept.
    ///
    /// Limit: a file written in place after the recovery exchanged it into place is not detected, and
    /// the outcome then lists that file as put back.
    pub(crate) fn change_recover(&self, request: &ChangeRecover, stop: impl Fn() -> bool) -> ChangeRecoverOutcome {
        settled(
            self.recover(request, &stop)
                .map(|recovery| Outcome::settle(recovery.done, recovery.population, recovery.gaps)),
        )
    }

    fn recover(&self, request: &ChangeRecover, stop: &dyn Fn() -> bool) -> Result<change::Recovery, Ending> {
        let receipts = change::Receipts::from_env()?;
        change::recover(&self.workspace, &receipts, &request.receipt, stop, &|| {})
    }
}
