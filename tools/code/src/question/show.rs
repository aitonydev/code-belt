//! What a symbol is, what a file holds, or what a folder holds, read from the syntax of each file. A file answer adds the inlined meaning that
//! the index holds for each declaration, and a folder answer the outline of each of its files. A
//! snippet is read from its own text, and no file of the workspace is opened for it.

mod answer;
mod continuation;
mod directory;
mod file;
mod files;
mod folder;
pub(crate) mod meaning;
#[cfg(test)]
#[path = "../../tests/process/internal/show.rs"]
mod process;
mod regions;
#[cfg(test)]
mod seam;
mod snippet;
mod store;
mod subject;

#[cfg(test)]
pub(crate) use seam::show_text;
pub(crate) use subject::Subject;
