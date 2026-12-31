//! The words of `match` on the command line: its language, its pattern, the captures that must
//! resolve to a module, and its scope. Each word is read by a parser of `parse`, and the pattern
//! is admitted by the contract before any file is read.

use clap::Args;
use code_contract::{
    CaptureRequirement, LanguageName, Match, MatchOutcome, MatchRefusal, Pattern, PatternError, WorkspacePath,
};

use super::grammar::Folder;
use super::parse::{declaration_requirement, language, requirement, scope};

/// The pattern and the scope of `match`, as the command line writes them.
#[derive(Args)]
pub(crate) struct Matching {
    /// The language of the pattern: rust, typescript, javascript, python, go, java, ruby, bash, html, css, sql, json, yaml or markdown.
    #[arg(long, value_name = "LANGUAGE", value_parser = language)]
    pub(crate) language: LanguageName,
    /// The pattern: one node of the language, with $NAME for each capture.
    #[arg(long, value_name = "PATTERN")]
    pattern: String,
    /// A capture that must resolve to a module, as `CAPTURE=MODULE`, for example `FUNC=crate::cli::store`.
    #[arg(long = "require", value_name = "CAPTURE=MODULE", value_parser = requirement)]
    requires: Vec<CaptureRequirement>,
    /// A TypeScript or JavaScript capture that must resolve to a declaration in CAPTURE=FILE.
    #[arg(long = "require-declaration", value_name = "CAPTURE=FILE", value_parser = declaration_requirement)]
    declarations: Vec<CaptureRequirement>,
    /// Treat the pattern as the context of the match: the match is only the node of this kind inside
    /// it, for a place that is no statement alone, such as `--selector generic_type` for a type.
    #[arg(long, value_name = "NODE_KIND")]
    selector: Option<String>,
    /// A source file or a folder of the workspace. Left out: every file of the language.
    #[arg(long, value_name = "PATH", value_parser = scope)]
    pub(crate) scope: Option<WorkspacePath>,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

impl Matching {
    /// The request that these words make. A pattern that the contract refuses is named here, so
    /// that the caller learns why before any file is read.
    pub(crate) fn request(&self) -> Result<Match, PatternError> {
        let pattern = Pattern::new(
            self.language,
            &self.pattern,
            self.requires
                .iter()
                .chain(&self.declarations)
                .cloned()
                .collect(),
        )?;
        Ok(Match {
            expect: None,
            pattern: match &self.selector {
                Some(selector) => pattern.selecting(selector)?,
                None => pattern,
            },
            scope: self.scope.clone(),
        })
    }
}

/// A list question adds an expectation to the pattern options shared with rewrites.
#[derive(Args)]
pub(crate) struct MatchingList {
    #[command(flatten)]
    pub(crate) matching: Matching,
    #[command(flatten)]
    expectation: super::grammar::Expectation,
}

impl MatchingList {
    pub(crate) fn request(&self) -> Result<Match, Box<MatchOutcome>> {
        let mut request = self.matching.request().map_err(|error| {
            Box::new(MatchOutcome::Refused { refusal: MatchRefusal::InvalidPattern { reason: error.to_string() } })
        })?;
        request.expect = self.expectation.expect;
        Ok(request)
    }
}
