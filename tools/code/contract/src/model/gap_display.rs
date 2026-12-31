use super::gap::Gap;
use std::fmt;

impl fmt::Display for Gap {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SnippetNotRead { lines, reason } => write!(
                out,
                "the snippet is not read at lines {}–{}: {reason}",
                lines.first, lines.last
            ),
            Self::UnownedFile { file } => write!(
                out,
                "{file} was checked with standalone compiler options because no project owns it"
            ),
            Self::ScanInterrupted { reason } => write!(
                out,
                "the scan of the workspace stopped before every file was read: {reason}"
            ),
            Self::UnparsedFile { .. } | Self::UnknownSqlDialect { .. } => self.fmt_parser(out),
            Self::EvidenceSourceUnavailable { source, program, install } => {
                write!(
                    out,
                    "{source} could not use {program}. To get it: {install}"
                )
            }
            Self::CapabilityUnavailable { provider, capability, reason } => {
                write!(out, "{provider} does not offer {capability}: {reason}")
            }
            Self::HierarchyNotPlaced { file, reason } => {
                let place = file
                    .as_ref()
                    .map_or_else(String::new, |file| format!(" in {file}"));
                write!(
                    out,
                    "a type of the hierarchy{place} is not placed: {reason}"
                )
            }
            Self::ChainStep { depth, file, name, line, reason } => write!(
                out,
                "the step at depth {depth} that asks {name} at {file}:{line} is not answered in full: {reason}"
            ),
            attempted => attempted.fmt_attempt(out),
        }
    }
}
