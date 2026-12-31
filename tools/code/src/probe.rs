//! The pure parts of the probes: they judge text that `question::probe` read, and touch no file and
//! no program.

mod crossing;
pub(crate) mod injection;

pub(crate) use crossing::{Crossing, Guard, ImportedCall, find as find_crossings, json_readers};
