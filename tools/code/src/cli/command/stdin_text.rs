//! The text that standard input gives a command: UTF-8 text, read with a bound, so a longer text is
//! refused by its size without being read whole.

use std::fmt;
use std::io::Read;

/// Why standard input gave no text.
pub(crate) enum Fault {
    /// The text is longer than the bound.
    TooLarge,
    /// The bytes are not UTF-8 text.
    NotText,
    /// The read failed, with what the operating system said.
    Unread(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(out, "standard input is longer than the bound"),
            Self::NotText => write!(out, "standard input is not UTF-8 text"),
            Self::Unread(error) => write!(out, "standard input could not be read: {error}"),
        }
    }
}

/// The text of standard input, of at most `bound` bytes.
pub(crate) fn read(bound: usize) -> Result<String, Fault> {
    let mut bytes = Vec::new();
    // A bound that does not fit in a u64 cannot be read, so the text is too large to read.
    let limit = u64::try_from(bound + 1).map_err(|_| Fault::TooLarge)?;
    std::io::stdin()
        .lock()
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| Fault::Unread(error.to_string()))?;
    if bytes.len() > bound {
        return Err(Fault::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| Fault::NotText)
}
