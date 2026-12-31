//! Direct-provider floor for a supplied real source file and its hand-counted call population.
//! Only counts and elapsed time are printed; source text and definition paths are not retained.

use super::{LOAD_BOUND, Language, Provider};
use crate::clock::Monotonic;
use crate::syntax::{outline, usage};
use crate::workspace::{self, Occurrence};
use code_contract::{SymbolName, Usage, WorkspacePath};
use std::path::PathBuf;
use std::time::Instant;

struct Case {
    root: PathBuf,
    file: WorkspacePath,
    text: String,
    calls: Vec<Occurrence>,
    expected: usize,
}

impl Case {
    fn provider(&self) -> Provider {
        let mut provider = Provider::start(
            &self.root,
            Language::TypeScript.profile(),
            LOAD_BOUND,
            &|| false,
            &Monotonic,
        )
        .unwrap_or_else(|_| panic!("the pinned floor provider did not start"));
        provider
            .open(&self.file, &self.text, &|| false)
            .unwrap_or_else(|_| panic!("the floor source could not be opened"));
        provider
    }

    fn read() -> Result<Self, Box<dyn std::error::Error>> {
        let root = std::fs::canonicalize(std::env::var("CODE_BELT_USES_FLOOR_ROOT")?)?;
        let file = WorkspacePath::parse(&std::env::var("CODE_BELT_USES_FLOOR_FILE")?)?;
        let name = SymbolName::new(
            std::env::var("CODE_BELT_USES_FLOOR_NAME")?
                .split('.')
                .map(str::to_owned)
                .collect(),
        )?;
        let expected = std::env::var("CODE_BELT_USES_FLOOR_CALLS")?.parse()?;
        let text = workspace::text(&root, &file)?;
        let outline = outline::outline(&text, &file).ok_or("the floor source did not parse")?;
        let items = outline.walk();
        let spans: Vec<_> = items
            .iter()
            .filter(|(parts, _)| {
                parts
                    .iter()
                    .copied()
                    .eq(name.parts().iter().map(String::as_str))
            })
            .map(|(_, item)| item.node)
            .collect();
        let mut calls = usage::usages(&text, &file)
            .ok_or("the floor source did not parse")?
            .into_iter()
            .filter(|(at, usage)| *usage == Usage::Call && spans.iter().any(|(start, end)| *start <= *at && *at < *end))
            .map(|(at, _)| {
                let size = text
                    .get(at..)
                    .and_then(|rest| rest.chars().next())
                    .ok_or("the call has no source character")?
                    .len_utf8();
                workspace::occurrence_at(&text, at, at + size)
            })
            .collect::<Result<Vec<_>, _>>()?;
        calls.sort_by_key(|call| call.start_byte);
        Ok(Self { root, file, text, calls, expected })
    }
}

#[test]
fn direct_callee_requests_match_the_supplied_population() {
    let case = Case::read().unwrap_or_else(|_| {
        panic!("supply a valid real-source floor case with CODE_BELT_USES_FLOOR_ROOT, FILE, NAME and CALLS")
    });
    assert_eq!(
        case.calls.len(),
        case.expected,
        "the hand-counted call population changed"
    );
    assert!(
        case.expected > 0,
        "a floor must ask at least one real question"
    );
    let start = Instant::now();
    let mut provider = case.provider();
    for call in &case.calls {
        let definitions = provider
            .definitions(&case.file, call, &|| false)
            .unwrap_or_else(|_| panic!("a direct floor request failed"));
        assert!(
            !definitions.is_empty(),
            "a hand-keyed floor call has no compiler definition"
        );
    }
    let elapsed = start.elapsed();
    drop(provider);
    eprintln!("FLOOR_MICROS {}", elapsed.as_micros());
    println!("\nFLOOR_COMPLETE {}", case.calls.len());
}

#[test]
fn direct_refs_and_implementation_requests_complete_on_real_source() {
    use lsp_types::request::GotoImplementation;
    let case = Case::read().expect("a supplied real floor case");
    let outline = outline::outline(&case.text, &case.file).expect("valid source");
    let wanted = std::env::var("CODE_BELT_USES_FLOOR_NAME").unwrap();
    let item = outline
        .items
        .iter()
        .find(|item| item.name == wanted)
        .expect("the keyed declaration");
    let at = workspace::occurrence_at(&case.text, item.start, item.end).unwrap();
    let start = Instant::now();
    let mut provider = case.provider();
    let mut listed = super::Listed::default();
    provider
        .list(&case.file, &at, &mut listed, &|| false)
        .unwrap_or_else(|_| panic!("direct references"));
    assert!(
        !listed.0.is_empty(),
        "references include the keyed declaration"
    );
    provider
        .navigate::<GotoImplementation>(&case.file, &at, &|| false)
        .unwrap_or_else(|_| panic!("direct implementations"));
    let elapsed = start.elapsed();
    drop(provider);
    eprintln!("REFS_FLOOR_MICROS {}", elapsed.as_micros());
    println!("\nREFS_FLOOR_COMPLETE");
}
