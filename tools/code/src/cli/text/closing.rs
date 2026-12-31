//! The lines that end every answer: each evidence gap, what a change must take care of, the
//! limits, the providers, the snapshot and the next call.

use code_contract::{Consideration, Gap, Limit, Provider, RefsAnswer, Selector, Show};

use super::lines::{gap_lines, line};

/// What a change of the symbol must take care of (rule R13), one line each.
fn take_care(text: &mut String, answer: &RefsAnswer) {
    if answer.take_care.is_empty() {
        return;
    }
    line(text, "a change must take care of:");
    for consideration in &answer.take_care {
        line(text, &care_words(consideration));
    }
}

fn care_words(consideration: &Consideration) -> String {
    match consideration {
        Consideration::ReExport { at } => {
            format!("  the re-export at {at}: callers may reach the symbol through it")
        }
        Consideration::Alias { name, at } => {
            format!("  the alias {name}, bound at {at}: a rename leaves it as it is")
        }
        Consideration::GeneratedFile { file } => {
            format!("  the generated file {file}: change its generator, not the file")
        }
        Consideration::SharedDeclaration { names, at } => format!(
            "  the statement at {at} also declares {}: deleting the statement takes them too",
            names.join(", ")
        ),
    }
}

/// The lines that end every answer: each evidence gap as a sentence, what to take care of when
/// the answer of `refs` lists it, the limits and the providers. The snapshot stays in the JSON form: a reader of the text does not
/// act on it.
pub(super) fn closing(text: &mut String, gaps: &[Gap], care: Option<&RefsAnswer>, limits: &[Limit], providers: &[&Provider]) {
    gap_lines(text, gaps);
    if let Some(answer) = care {
        take_care(text, answer);
    }
    let limits: Vec<_> = limits.iter().map(limit_words).collect();
    line(text, &format!("limits: {}", limits.join(" · ")));
    for provider in providers {
        line(
            text,
            &format!("provider: {} {}", provider.name, provider.version),
        );
    }
}

const LIMIT_WORDS: [(Limit, &str); 16] = [
    (
        Limit::UnlocatedRunnablesNotLinked,
        "native workspace actions without a declaration association",
    ),
    (Limit::ComputedPropertyName, "computed property names"),
    (Limit::NameBuiltFromStrings, "names built from strings"),
    (
        Limit::ConsumerOutsideTheWorkspace,
        "consumers outside this workspace",
    ),
    (Limit::OtherLanguage, "other languages"),
    (
        Limit::FileIgnoredByGit,
        "files ignored by Git that the provider does not name",
    ),
    (Limit::DynamicDispatch, "dynamic dispatch"),
    (Limit::StringKeyedRegistry, "registries keyed by text"),
    (Limit::InjectionByToken, "injection by token"),
    (
        Limit::OtherInjectionStyles,
        "other dependency injection styles",
    ),
    (Limit::MacroBody, "macro bodies"),
    (
        Limit::OtherGeneratedProjections,
        "only the two Convex API module-map blocks are covered",
    ),
    (
        Limit::EmbeddedLanguageWithoutProvider,
        "embedded languages without a provider",
    ),
    (
        Limit::FileOutsideTheModuleGraph,
        "whole files of languages outside the module graph (ask can-delete of the file)",
    ),
    (
        Limit::FrameworkExportsNotListed,
        "framework exports beyond the entry points",
    ),
    (
        Limit::FrameworkConventionsNotRead,
        "files that a framework loads by its conventions (needs `./code-belt-setup fallow`)",
    ),
];

pub(super) fn limit_words(limit: &Limit) -> std::borrow::Cow<'static, str> {
    if let Limit::RetainedByPackageExports { package, export } = limit {
        return format!("kept by the export {export} of the package {package}").into();
    }
    if let Limit::RetainedByEntry { file, source } = limit {
        return format!("kept by Fallow as the entry {file} ({source})").into();
    }
    LIMIT_WORDS
        .iter()
        .find(|(named, _)| named == limit)
        .map_or_else(|| format!("{limit:?}").into(), |(_, words)| (*words).into())
}

/// The call that closes what the answer leaves out, in one line that a shell or the MCP
/// command runs as it stands.
pub(crate) fn next(text: &mut String, next: &code_contract::Next) {
    line(text, &format!("next: {}  ({})", spelled(next), next.gap));
}

/// The command of a next call as a person spells it. A request that carries more than a
/// symbol, a file or a folder (a page cursor, a snippet) keeps its JSON on standard input, so
/// nothing of it is lost.
fn spelled(next: &code_contract::Next) -> String {
    let command = next
        .command
        .iter()
        .take_while(|word| !word.starts_with("--"))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let plain = Show {
        target: next.request.target.clone(),
        text: None,
        hierarchy: false,
        budget: None,
        after_line: None,
        after_file: None,
        continuation: None,
    };
    match (&next.request.target, plain == next.request) {
        (Selector::Symbol { file, name, line: Some(line) }, true) => format!("{command} {file}#{name} --line {line}"),
        (Selector::Symbol { file, name, line: None }, true) => format!("{command} {file}#{name}"),
        (Selector::File { file }, true) => format!("{command} {file}"),
        (Selector::Folder { folder }, true) => format!("{command} {folder}"),
        _ => format!(
            "{} with the request on stdin {}",
            next.command.join(" "),
            ait_cli::Call::json_value(serde_json::json!(next.request))
        ),
    }
}
