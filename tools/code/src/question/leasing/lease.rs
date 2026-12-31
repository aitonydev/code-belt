//! A question's hold on one server of the table.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use super::super::ending::Interrupted;
use super::servers::Servers;
use crate::provider::Provider;

/// A server that a question asks. A question that ends without giving it back loses it.
pub(crate) struct Lease {
    provider: Box<Provider>,
    place: Place,
    /// Started for this question, so it has read the disk as it is now.
    pub(super) fresh: bool,
}

struct Place {
    servers: Arc<Servers>,
    id: u64,
    given_back: bool,
}

impl Lease {
    pub(super) fn of(servers: &Arc<Servers>, id: u64, provider: Provider, fresh: bool) -> Self {
        let place = Place { servers: Arc::clone(servers), id, given_back: false };
        Self { provider: Box::new(provider), place, fresh }
    }

    /// Ends the question's use of the server, which stays for the next one when it is `fit`.
    pub(crate) fn give_back(self, fit: bool) {
        let Self { provider, mut place, .. } = self;
        place.given_back = true;
        place.servers.take_back(place.id, *provider, fit);
    }

    /// Keeps the lease after a step of the question, or ends it when the step failed.
    pub(crate) fn or_end<T, E: Interrupted>(self, step: Result<T, E>) -> Result<(T, Self), E> {
        match step {
            Ok(value) => Ok((value, self)),
            Err(error) => {
                self.give_back(error.interrupted());
                Err(error)
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !self.given_back {
            self.servers.lost(self.id);
        }
    }
}

impl Deref for Lease {
    type Target = Provider;

    fn deref(&self) -> &Provider {
        &self.provider
    }
}

impl DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Provider {
        &mut self.provider
    }
}
