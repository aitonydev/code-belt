//! What the syntax of one file says about its declarations, as the contract writes it. Pure: a
//! text and its outline in, the values of `show` and `find` out.

mod declaration;
mod embedded;
mod facts;
mod snippet;
mod text;

pub(crate) use facts::PlaceFacts;
pub(crate) use snippet::snippet_outline;
pub(crate) use text::Text;

#[cfg(test)]
#[path = "shown/tests.rs"]
mod tests;
