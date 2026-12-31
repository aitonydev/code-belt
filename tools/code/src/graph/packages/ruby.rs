//! Ruby loads a constant from the file that defines it, by a `require` or an autoloader, so a file
//! that spells the constant depends on that file. A constant reopened in several files is all of them.

use super::super::Graph;
use super::{Links, declaring, link};
use crate::question::Ending;

pub(super) fn add(links: &Links<'_>, graph: &mut Graph) -> Result<(), Ending> {
    let constants = declaring(links, |_, _, name| name);
    for (text, found) in links.values() {
        for (name, at) in &found.names {
            let files = constants.get(name.as_str()).into_iter().flatten().copied();
            link(graph, text, at, files)?;
        }
    }
    Ok(())
}
