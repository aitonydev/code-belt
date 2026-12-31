//! `setup`: the languages of a workspace with their servers, and the guidance for its agents.

use std::io::Write;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    ChangeRefusal, GuidanceState, LanguageName, Refusal, Setup, SetupAnswer, SetupGuidance, SetupLanguage, SetupOutcome,
    WorkspacePath,
};

use crate::provider::Language;
use crate::{Code, describe, workspace};

const GUIDANCE: &str = include_str!("setup.md");
const START: &str = "<!-- code-belt:start -->";
const END: &str = "<!-- code-belt:end -->\n";
const AGENTS: &str = "AGENTS.md";
/// The files that an agent reads in place of `AGENTS.md`, each with the text that imports it.
const READ_INSTEAD: [(&str, &str); 1] = [("CLAUDE.md", "@AGENTS.md")];

impl Code {
    pub(crate) fn setup(&self, request: &Setup) -> SetupOutcome {
        match self.guidance(request.apply) {
            Ok(guidance) => {
                let answer = SetupAnswer { languages: languages(&self.workspace), guidance };
                Outcome::settle(answer, 1, Vec::new())
            }
            Err(refusal) => Outcome::Refused { refusal },
        }
    }

    fn guidance(&self, apply: bool) -> Result<SetupGuidance, Refusal> {
        let root = &self.workspace;
        let file = named(AGENTS)?;
        let before = existing(root, &file)?;
        let (state, after) = joined(&before).map_err(|reason| unsafe_target(&file, reason))?;
        let not_imported_by = not_importing(root)?;
        let written = apply && state != GuidanceState::Current;
        if written {
            write(root, &file, &after).map_err(|error| unsafe_target(&file, error.to_string()))?;
        }
        let state = if written {
            GuidanceState::Written
        } else {
            state
        };
        Ok(SetupGuidance { file, state, text: GUIDANCE.to_owned(), not_imported_by })
    }
}

/// The files that an agent reads in place of `AGENTS.md`, and that are missing or do not import it.
fn not_importing(root: &Path) -> Result<Vec<WorkspacePath>, Refusal> {
    let mut files = Vec::new();
    for (name, import) in READ_INSTEAD {
        let reader = named(name)?;
        let text = existing(root, &reader)?;
        if !text.contains(import) {
            files.push(reader);
        }
    }
    Ok(files)
}

/// How `text` stands to the guidance, and the text with the guidance in place of the one it held,
/// or after all it holds.
fn joined(text: &str) -> Result<(GuidanceState, String), String> {
    let Some(start) = text.find(START) else {
        let gap = match text {
            "" => "",
            text if text.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        return Ok((GuidanceState::Absent, format!("{text}{gap}{GUIDANCE}")));
    };
    let end = text[start..]
        .find(END)
        .map(|at| start + at + END.len())
        .ok_or_else(|| format!("it holds `{START}` with no `{}` after it", END.trim_end()))?;
    if text[start..end] == *GUIDANCE {
        return Ok((GuidanceState::Current, text.to_owned()));
    }
    let after = format!("{}{GUIDANCE}{}", &text[..start], &text[end..]);
    Ok((GuidanceState::Different, after))
}

/// Every language of the workspace that has a language server, in the order of the contract.
fn languages(root: &Path) -> Vec<SetupLanguage> {
    let mut held: Vec<Language> = Vec::new();
    for entry in workspace::entries(root).into_iter().filter_map(Result::ok) {
        let language = Language::of(entry.path()).filter(|language| workspace::is_source(entry.path(), *language));
        held.extend(language.filter(|language| !held.contains(language)));
    }
    LanguageName::ALL
        .into_iter()
        .filter(|name| *name != LanguageName::JavaScript)
        .filter_map(|name| Some((name, Language::for_name(name)?)))
        .filter(|(_, language)| held.contains(language))
        .map(|(name, language)| SetupLanguage { language: name, server: describe::language_server(language) })
        .collect()
}

fn named(name: &str) -> Result<WorkspacePath, Refusal> {
    WorkspacePath::parse(name).map_err(|error| Refusal::WorkspaceNotRead { reason: error.to_string() })
}

/// The text of a file, or none when there is no file.
fn existing(root: &Path, file: &WorkspacePath) -> Result<String, Refusal> {
    let missing = workspace::missing_file(root, file).map_err(|error| unsafe_target(file, error.to_string()))?;
    if missing {
        Ok(String::new())
    } else {
        workspace::target_text(root, file)
    }
}

/// Puts the text in place in one step, and keeps the permissions of a file that it replaces.
fn write(root: &Path, file: &WorkspacePath, text: &str) -> std::io::Result<()> {
    let place = workspace::admitted_path(root, file).unwrap_or_else(|_| root.join(file.as_str()));
    let mut staged = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))
        .tempfile_in(root)?;
    staged.write_all(text.as_bytes())?;
    if let Ok(replaced) = std::fs::metadata(&place) {
        staged.as_file().set_permissions(replaced.permissions())?;
    }
    staged.persist(place).map(drop).map_err(|error| error.error)
}

fn unsafe_target(file: &WorkspacePath, reason: String) -> Refusal {
    Refusal::ChangeRefused { why: ChangeRefusal::UnsafeTarget { file: file.clone(), reason } }
}

#[cfg(test)]
mod tests {
    use super::{GUIDANCE, joined};
    use code_contract::GuidanceState;

    #[test]
    fn the_guidance_joins_a_file_once_and_leaves_the_rest_as_it_was() {
        let (state, first) = joined("# Mine\n").expect("a text without marks");
        assert_eq!(state, GuidanceState::Absent);
        assert_eq!(first, format!("# Mine\n\n{GUIDANCE}"));
        assert_eq!(joined(&first), Ok((GuidanceState::Current, first.clone())));
        let older = format!(
            "# Mine\n\n{}Previous guidance\n{}after\n",
            super::START,
            super::END
        );
        let newer = format!("{first}after\n");
        assert_eq!(joined(&older), Ok((GuidanceState::Different, newer)));
        assert_eq!(joined("").map(|(_, text)| text), Ok(GUIDANCE.to_owned()));
    }

    #[test]
    fn a_mark_without_its_end_is_refused() {
        assert!(joined("a\n<!-- code-belt:start -->\nb\n").is_err());
    }
}
