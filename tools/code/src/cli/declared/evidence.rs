//! The evidence part of `describe`: which source answers for each language and format, with the
//! program and its version, or the command that installs what is missing.

use code_contract::{EvidenceAvailability, ProviderProfile, ProviderSelection, SourceAvailability};

/// The evidence matrix that the host adds to `describe`.
pub(crate) fn evidence() -> (serde_json::Value, String) {
    let answer = crate::Code::evidence_matrix();
    let mut text = "evidence sources by language and format".to_owned();
    for row in &answer.matrix {
        use std::fmt::Write as _;
        let cells: Vec<_> = row.sources.iter().map(source_status).collect();
        let _ = write!(text, "\n  {:?} · {}", row.language, cells.join(" · "));
    }
    text.push_str("\noptional component profiles (prerequisites, not workspace readiness)");
    for profile in &answer.profiles {
        use std::fmt::Write as _;
        let _ = write!(text, "\n  {}", profile_status(profile));
    }
    text.push_str(concat!(
        "\nformat symbols in HTML, CSS, SQL, JSON, YAML and Markdown",
        "\n  A dot separates name parts.",
        "\n  Encode dots, whitespace, control characters and literal percent signs within each part",
        " as uppercase percent-encoded UTF-8 bytes.",
        "\n  Use a lone % for an empty key.",
        "\n  a.b becomes a%2Eb, and a%2Eb becomes a%252Eb.",
        "\n  Show gives the original spelling in the source.",
    ));
    (serde_json::json!(answer), text)
}

fn source_status(entry: &SourceAvailability) -> String {
    format!("{} = {}", entry.source, availability_status(&entry.status))
}

fn profile_status(profile: &ProviderProfile) -> String {
    let (name, selection) = match profile {
        ProviderProfile::AngularTemplates { selection } => ("Angular templates", selection),
        ProviderProfile::SvelteScriptDefinitions { selection } => ("Svelte script definitions", selection),
        ProviderProfile::VueScriptDefinitions { selection } => ("Vue script definitions", selection),
        ProviderProfile::ComponentRenames { selection } => (
            "JS/TS extractions and Vue, Astro and MDX renames",
            selection,
        ),
    };
    format!("{name} · {}", selection_status(selection))
}

fn selection_status(selection: &ProviderSelection) -> String {
    match selection {
        ProviderSelection::Unselected { configuration, setup } => format!("unselected ({configuration}). Setup: {setup}"),
        ProviderSelection::Selected { availability } => format!("selected · {}", availability_status(availability)),
    }
}

fn availability_status(availability: &EvidenceAvailability) -> String {
    match availability {
        EvidenceAvailability::Available { program } => crate::cli::text::installed(program),
        EvidenceAvailability::Missing { program, install } => {
            format!("{program} is missing. To get it: {install}")
        }
        EvidenceAvailability::Unavailable { program, reason, install } => {
            format!("{program} is unavailable ({reason}). To get it: {install}")
        }
        EvidenceAvailability::Unsupported {} => "unsupported".to_owned(),
    }
}
