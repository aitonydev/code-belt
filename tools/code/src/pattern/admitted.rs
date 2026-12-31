//! The matches of one pattern in one scope. Search reads them into an answer, and a rewrite plans
//! its edits from them. Only the admission of `pattern` builds these values, so each match holds
//! bytes of a file whose digest is recorded here.

use std::collections::BTreeMap;
use std::ops::Range;

use code_contract::{CaptureName, Gap, LineText, ModulePath, Span, WorkspacePath};

/// The matches of a pattern: the digest of each file that was searched, the matches in document
/// order, the members that could not be searched, and every file of the population.
#[derive(Debug, Default)]
pub(crate) struct AdmittedMatches {
    pub(super) files: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(super) matches: Vec<AdmittedMatch>,
    pub(super) gaps: Vec<Gap>,
    pub(super) examined: Vec<WorkspacePath>,
    pub(super) unread: usize,
    pub(super) resolution: Option<crate::workspace::Digests>,
}

impl AdmittedMatches {
    /// Each file that was searched with the digest of the bytes that were read. A rewrite checks
    /// these digests again before it writes.
    pub(crate) fn files(&self) -> impl Iterator<Item = (&WorkspacePath, &blake3::Hash)> {
        self.files.iter()
    }

    pub(crate) fn matches(&self) -> &[AdmittedMatch] {
        &self.matches
    }

    pub(crate) fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    pub(crate) const fn resolution(&self) -> Option<&crate::workspace::Digests> {
        self.resolution.as_ref()
    }

    /// The members of the population: each examined file, and each member that could not be read
    /// at all. A gap that is an examined file is counted once, as examined.
    pub(crate) const fn population(&self) -> usize {
        self.examined.len() + self.unread
    }
}

/// One match: its file, its bytes in that file, the span and the line that the answer prints, and
/// the captures it bound.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AdmittedMatch {
    pub(super) file: WorkspacePath,
    pub(super) bytes: Range<usize>,
    pub(super) span: Span,
    pub(super) line: LineText,
    pub(super) text: String,
    pub(super) captures: Vec<AdmittedCapture>,
    pub(super) unmatched_ruby_block: bool,
}

impl AdmittedMatch {
    /// The bytes of the match in its file, as the search read it.
    pub(crate) const fn bytes(&self) -> &Range<usize> {
        &self.bytes
    }

    pub(crate) const fn span(&self) -> &Span {
        &self.span
    }

    pub(crate) const fn line(&self) -> &LineText {
        &self.line
    }

    pub(crate) fn captures(&self) -> &[AdmittedCapture] {
        &self.captures
    }

    pub(crate) const fn unmatched_ruby_block(&self) -> bool {
        self.unmatched_ruby_block
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

/// One capture of a match. `module` is set only for a capture that the pattern requires to resolve.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AdmittedCapture {
    pub(super) name: CaptureName,
    pub(super) bytes: Range<usize>,
    pub(super) span: Span,
    pub(super) text: String,
    pub(super) module: Option<ModulePath>,
}

impl AdmittedCapture {
    pub(crate) const fn name(&self) -> &CaptureName {
        &self.name
    }

    pub(crate) const fn span(&self) -> &Span {
        &self.span
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn module(&self) -> Option<&ModulePath> {
        self.module.as_ref()
    }
}
