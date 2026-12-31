//! The diagnostics of a compiler that prints them as data, written as the placed lines that the
//! summary and the baseline read: `src/lib.rs:4:17: error[E0425]: cannot find value` for Cargo and
//! `  /p/a.py:3:7 - error: "x" is not defined (reportUndefinedVariable)` for basedpyright. Every
//! error the compiler reports becomes one line, an error without a code included, so none is lost
//! to the shape of a printed message.

use serde::Deserialize;

use crate::provider::Language;

/// How a check prints its diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    /// Lines meant for a person, read as they are.
    Text,
    /// One JSON message a line, from `cargo --message-format=json`.
    Cargo,
    /// One JSON report, from `basedpyright --outputjson`.
    Basedpyright,
}

impl Output {
    /// How the check of a language prints its diagnostics.
    pub(super) const fn of(language: Language) -> Self {
        match language {
            Language::Rust => Self::Cargo,
            Language::Python => Self::Basedpyright,
            Language::TypeScript | Language::Go | Language::Java | Language::Ruby => Self::Text,
        }
    }

    /// Whether a run that ended as a failure reported warnings and no error. basedpyright ends 1
    /// for either, and its default rules warn on most code without types.
    pub(super) fn only_warned(self, code: Option<i32>, stdout: &str) -> bool {
        self == Self::Basedpyright && code == Some(1) && basedpyright(stdout).is_some_and(|errors| errors.is_empty())
    }

    /// The placed error lines of the standard output, followed by the standard error as printed.
    /// Standard output that is not the data the compiler promised is kept as it was, so that the
    /// check finds no error it can compare and fails whole.
    pub(super) fn readable(self, stdout: &str, stderr: &str) -> String {
        let placed = match self {
            Self::Text => None,
            Self::Cargo => cargo(stdout),
            Self::Basedpyright => basedpyright(stdout),
        };
        format!("{}{stderr}", placed.as_deref().unwrap_or(stdout))
    }
}

#[derive(Deserialize)]
struct CargoLine {
    reason: String,
    message: Option<CargoMessage>,
    target: Option<CargoTarget>,
}

#[derive(Deserialize)]
struct CargoMessage {
    level: String,
    message: String,
    code: Option<CargoCode>,
    spans: Vec<CargoSpan>,
}

#[derive(Deserialize)]
struct CargoCode {
    code: String,
}

#[derive(Deserialize)]
struct CargoSpan {
    file_name: String,
    line_start: usize,
    column_start: usize,
    is_primary: bool,
}

#[derive(Deserialize)]
struct CargoTarget {
    src_path: String,
}

/// Each error of the compiler messages, at its primary span, or at the root of its target when
/// it has none.
fn cargo(stdout: &str) -> Option<String> {
    let mut placed = Vec::new();
    for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
        let line: CargoLine = serde_json::from_str(line).ok()?;
        let Some(message) = line
            .message
            .filter(|message| message.level.starts_with("error"))
        else {
            continue;
        };
        if line.reason != "compiler-message" {
            continue;
        }
        let (file, row, column) = message
            .spans
            .iter()
            .find(|span| span.is_primary)
            .map(|span| (span.file_name.clone(), span.line_start, span.column_start))
            .or_else(|| line.target.map(|target| (target.src_path, 1, 1)))?;
        let code = message
            .code
            .map_or_else(String::new, |code| format!("[{}]", code.code));
        placed.push(format!(
            "{file}:{row}:{column}: error{code}: {}\n",
            one_line(&message.message)
        ));
    }
    Some(placed.concat())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PyrightReport {
    general_diagnostics: Vec<PyrightDiagnostic>,
}

#[derive(Deserialize)]
struct PyrightDiagnostic {
    file: String,
    severity: String,
    message: String,
    rule: Option<String>,
    range: Option<PyrightRange>,
}

#[derive(Deserialize)]
struct PyrightRange {
    start: PyrightPosition,
}

#[derive(Deserialize)]
struct PyrightPosition {
    line: usize,
    character: usize,
}

/// Each error of the report, with its rule. A position counts from zero in the report and from one
/// in the line.
fn basedpyright(stdout: &str) -> Option<String> {
    let report: PyrightReport = serde_json::from_str(stdout).ok()?;
    let mut placed = Vec::new();
    for diagnostic in report
        .general_diagnostics
        .into_iter()
        .filter(|diagnostic| diagnostic.severity == "error")
    {
        let (row, column) = diagnostic.range.map_or((1, 1), |range| {
            (range.start.line + 1, range.start.character + 1)
        });
        let rule = diagnostic
            .rule
            .map_or_else(String::new, |rule| format!(" ({rule})"));
        placed.push(format!(
            "  {}:{row}:{column} - error: {}{rule}\n",
            diagnostic.file,
            one_line(&diagnostic.message)
        ));
    }
    Some(placed.concat())
}

/// A message of several lines on one, so that one error is one line.
fn one_line(message: &str) -> String {
    message
        .split('\n')
        .map(|part| part.trim_matches(|c: char| c.is_whitespace()))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "compiler_output_tests.rs"]
mod tests;
