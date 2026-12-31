use ait_core::Properties;
use serde_json::Value;

use crate::call::Call;
use crate::settled::Settled;

/// One bound operation as `serve` answers it: its key, question and properties from its
/// declaration, and the call that decodes the parameters of a served call into its request,
/// admits it from what `serve` was started with, runs its handler and settles its outcome. An
/// error is why the parameters are not a request of the operation.
pub struct ServedOperation<'t> {
    /// The key of the operation in the contract.
    pub key: &'static str,
    /// The question that the operation answers.
    pub question: &'static str,
    /// What the operation may change.
    pub properties: Properties,
    pub(super) answer: ServedAnswer<'t>,
}

/// One served call: the call and its parameters, to the settled outcome.
pub(super) type ServedAnswer<'t> = Box<dyn FnMut(&Call, Value) -> Result<Settled, String> + 't>;

impl ServedOperation<'_> {
    /// Answers one served call with the parameters of its request.
    ///
    /// # Errors
    ///
    /// When the parameters are not a request of the operation, in words.
    pub fn answer(&mut self, call: &Call, params: Value) -> Result<Settled, String> {
        (self.answer)(call, params)
    }
}

impl std::fmt::Debug for ServedOperation<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ServedOperation")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
