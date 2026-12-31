//! The text of `setup`: what is ready, what is missing with its install command, and the guidance.

use ait_core::Outcome;
use code_contract::{EvidenceAvailability, GuidanceState, Provider, SetupAnswer, SetupGuidance, SetupLanguage, SetupOutcome};

use super::lines::line;
use crate::describe::UNKNOWN_VERSION;

pub(crate) fn setup(outcome: &SetupOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => answered(value),
        Outcome::Refused { refusal } => format!("refused: {refusal}\n"),
        _ => "unavailable: this ending is not one of setup\n".to_owned(),
    }
}

fn answered(answer: &SetupAnswer) -> String {
    let (ready, not_ready): (Vec<_>, Vec<_>) = answer
        .languages
        .iter()
        .partition(|held| matches!(held.server, EvidenceAvailability::Available { .. }));
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "answered: {} of {} language servers available; {}",
            ready.len(),
            answer.languages.len(),
            state_words(&answer.guidance)
        ),
    );
    for held in ready.into_iter().chain(not_ready) {
        line(&mut text, &server_line(held));
    }
    if answer
        .languages
        .iter()
        .any(|held| held.language == code_contract::LanguageName::TypeScript)
    {
        line(
            &mut text,
            "JS/TS coverage also depends on Fallow and installed project dependencies. Check `code-belt describe`.",
        );
    }
    let guidance = &answer.guidance;
    for reader in &guidance.not_imported_by {
        line(
            &mut text,
            &format!(
                "Claude Code reads {reader} and not {0}: add the line `@{0}` to {reader}",
                guidance.file
            ),
        );
    }
    if matches!(
        guidance.state,
        GuidanceState::Absent | GuidanceState::Different
    ) {
        line(
            &mut text,
            &format!(
                "`code-belt setup --apply` writes this to {}, and changes nothing else:",
                guidance.file
            ),
        );
        text.push_str(&guidance.text);
    }
    text
}

fn state_words(guidance: &SetupGuidance) -> String {
    let file = &guidance.file;
    match guidance.state {
        GuidanceState::Absent => format!("{file} has no guidance for agents; nothing was written"),
        GuidanceState::Different => format!("{file} has guidance of another version; nothing was written"),
        GuidanceState::Current => format!("{file} already has the guidance for agents"),
        GuidanceState::Written => format!("wrote the guidance for agents to {file}"),
    }
}

/// A program that is there, with its version where one is known without starting it.
pub(crate) fn installed(program: &Provider) -> String {
    if program.version == UNKNOWN_VERSION {
        program.name.clone()
    } else {
        format!("{} {}", program.name, program.version)
    }
}

fn server_line(held: &SetupLanguage) -> String {
    let language = format!("{:?}", held.language);
    match &held.server {
        EvidenceAvailability::Available { program } => format!("  ready    {language}: {}", installed(program)),
        EvidenceAvailability::Missing { program, install } => {
            format!("  missing  {language}: {program}. Get it with: {install}")
        }
        EvidenceAvailability::Unavailable { program, reason, install } => {
            format!("  broken   {language}: {program} ({reason}). Get it with: {install}")
        }
        EvidenceAvailability::Unsupported {} => format!("  none     {language}: no language server"),
    }
}
