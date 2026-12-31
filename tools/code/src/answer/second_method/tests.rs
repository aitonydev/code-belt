use super::*;

fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a workspace path")
}

fn provider(name: &str) -> Provider {
    Provider { name: name.to_owned(), version: "3.40.0".to_owned() }
}

/// What Fallow lists, with the given unused files and unused exports.
fn listing(files: &[&str], exports: &[(&str, &str)]) -> DeadCode {
    DeadCode {
        files: files.iter().map(|file| path(file)).collect(),
        exports: exports
            .iter()
            .map(|(file, name)| (path(file), (*name).to_owned()))
            .collect(),
        entries: BTreeMap::new(),
        hidden: Vec::new(),
        origin: Origin { source: EvidenceSource::ConventionSource, program: provider("fallow") },
    }
}

fn qualify(listing: &DeadCode, file: &WorkspacePath, line: &str, unused: Option<bool>) -> Qualification {
    let native = provider("tsrs");
    let verdict = Verdict { file, name: "f", line, at: Vec::new(), native: &native, unused };
    listing.qualify(&verdict)
}

fn disagrees(listing: &DeadCode, file: &WorkspacePath, line: &str, unused: Option<bool>) -> bool {
    matches!(
        qualify(listing, file, line, unused).gaps.as_slice(),
        [Gap::SourcesDisagree { .. }]
    )
}

#[test]
fn an_export_that_fallow_lists_agrees_with_an_unused_verdict_and_a_used_one_is_not_compared() {
    let listed = listing(&[], &[("src/a.ts", "f")]);
    let file = path("src/a.ts");
    assert!(!disagrees(
        &listed,
        &file,
        "export function f() {}",
        Some(true)
    ));
    // A used declaration is not deletable already, so Fallow's word cannot make a yes.
    assert!(!disagrees(
        &listed,
        &file,
        "export function f() {}",
        Some(false)
    ));
}

#[test]
fn a_used_declaration_in_a_file_that_nothing_imports_is_not_a_disagreement() {
    // Fallow lists a file that nothing imports, and a class in it may still implement an interface
    // of the same file, so the use stands.
    let unreached = listing(&["src/shape.ts"], &[]);
    let file = path("src/shape.ts");
    assert!(!disagrees(
        &unreached,
        &file,
        "export class Square {}",
        Some(false)
    ));
}

#[test]
fn an_export_that_fallow_does_not_list_disagrees_when_the_native_method_finds_it_unused() {
    // The Astro case: the export is used by a page that the native method cannot read.
    let silent = listing(&[], &[]);
    let file = path("src/lib/format.ts");
    let line = "export function formatTitle(text: string): string {";
    assert!(disagrees(&silent, &file, line, Some(true)));
    assert!(!disagrees(&silent, &file, line, Some(false)));
}

#[test]
fn a_local_declaration_that_fallow_does_not_list_is_not_compared() {
    let silent = listing(&[], &[]);
    let file = path("src/a.ts");
    assert!(!disagrees(
        &silent,
        &file,
        "function helper() {}",
        Some(true)
    ));
}

#[test]
fn a_native_answer_with_no_verdict_is_not_compared() {
    let listed = listing(&["src/a.ts"], &[]);
    let file = path("src/a.ts");
    assert!(!disagrees(&listed, &file, "export const f = 1;", None));
}

#[test]
fn a_default_export_is_listed_under_default_and_a_whole_unused_file_lists_its_exports() {
    let listed = listing(&["src/orphan.ts"], &[("src/page.tsx", "default")]);
    let page = path("src/page.tsx");
    let route = "export default function Home() {";
    assert!(!disagrees(&listed, &page, route, Some(true)));
    let orphan = path("src/orphan.ts");
    assert!(!disagrees(
        &listed,
        &orphan,
        "export const x = 1;",
        Some(true)
    ));
    assert!(!disagrees(
        &listed,
        &orphan,
        "export const x = 1;",
        Some(false)
    ));
}

#[path = "unavailable_tests.rs"]
mod unavailable;

#[test]
fn a_hidden_folder_that_fallow_skipped_holds_only_the_unused_verdicts_whose_name_it_spells() {
    let gap = Gap::NoVerdict {
        missing_target: None,
        file: path(".hygen/new/dto.ejs.t"),
        at: Vec::new(),
        reason: "skipped".to_owned(),
    };
    let mut listed = listing(&[], &[("src/a.ts", "f"), ("src/a.ts", "spelled")]);
    listed.hidden = vec![Hidden { gap: gap.clone(), text: Some("export class <%= name %>Dto { spelled }".to_owned()) }];
    let file = path("src/a.ts");
    let native = provider("tsrs");
    let verdict =
        |name, unused| Verdict { file: &file, name, line: "export function f() {}", at: Vec::new(), native: &native, unused };
    assert_eq!(listed.qualify(&verdict("f", Some(true))).gaps, []);
    assert_eq!(
        listed.qualify(&verdict("spelled", Some(true))).gaps,
        std::slice::from_ref(&gap)
    );
    // A used declaration is not deletable already, so the folder cannot make a yes.
    assert_eq!(listed.qualify(&verdict("spelled", Some(false))).gaps, []);
    listed.hidden[0].text = None;
    assert_eq!(listed.qualify(&verdict("f", Some(true))).gaps, [gap]);
}

#[test]
fn fallows_silence_on_a_type_in_a_file_that_a_framework_runs_is_not_a_disagreement() {
    let kept_by = |file: &str, sources: &[&str]| {
        let mut listing = listing(&[], &[]);
        let sources = sources.iter().map(|source| (*source).to_owned()).collect();
        listing
            .entries
            .insert(path(file), Entry { sources, owner: None });
        listing
    };
    let schema = "db/schema.ts";
    let run = kept_by(schema, &["drizzle"]);
    let row = "export type Row = typeof rows.$inferSelect;";
    assert!(!disagrees(&run, &path(schema), row, Some(true)));
    // The framework may read a value, and a package's own export may give the type to another.
    assert!(disagrees(
        &run,
        &path(schema),
        "export const rows = table();",
        Some(true)
    ));
    let shared = kept_by(schema, &["drizzle", "package.json exports"]);
    assert!(disagrees(&shared, &path(schema), row, Some(true)));
    let ambient = "env.d.ts";
    let declared = kept_by(ambient, &["drizzle"]);
    assert!(disagrees(
        &declared,
        &path(ambient),
        "export interface Env {}",
        Some(true)
    ));
}
