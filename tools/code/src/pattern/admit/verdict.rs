//! The verdict on one match of the pattern: it is kept, it is excluded because a required capture
//! resolves to another module, or it is a gap where a required capture cannot be resolved.

use code_contract::{CaptureName, CaptureRequirement, Gap};

use crate::pattern::admitted::{AdmittedCapture, AdmittedMatch};
use crate::pattern::engine::{Bound, Hit};
use crate::pattern::imports::Imports;
use crate::pattern::place::Places;
use crate::pattern::semantic::Semantic;

/// The verdict on one match.
pub(super) enum Verdict {
    Kept(AdmittedMatch),
    Excluded,
    Unresolved(Gap),
}

pub(super) fn admit_hit(
    places: &Places<'_>,
    imports: &Imports,
    semantic: Option<&Semantic<'_>>,
    requires: &[CaptureRequirement],
    hit: Hit,
) -> Verdict {
    match admit_parts(places, imports, semantic, requires, hit) {
        Ok(Some(found)) => Verdict::Kept(found),
        Ok(None) => Verdict::Excluded,
        Err(gap) => Verdict::Unresolved(gap),
    }
}

/// The parts of one match that can end in a verdict. `Ok(None)` excludes the match, and `Err`
/// leaves it a gap at the place where the answer cannot decide it.
fn admit_parts(
    places: &Places<'_>,
    imports: &Imports,
    semantic: Option<&Semantic<'_>>,
    requires: &[CaptureRequirement],
    hit: Hit,
) -> Result<Option<AdmittedMatch>, Gap> {
    let (Some(span), Some(line)) = (places.span(&hit.bytes), places.line_of(&hit.bytes)) else {
        return Err(no_verdict(
            places,
            hit.bytes.start,
            "the match has no span or line to print".to_owned(),
        ));
    };
    let mut captures = bound_captures(places, hit.captures)?;
    for requirement in requires {
        if !resolves_to_required(
            places,
            imports,
            semantic,
            &mut captures,
            requirement,
            hit.bytes.start,
        )? {
            return Ok(None);
        }
    }
    Ok(Some(AdmittedMatch {
        file: places.file.clone(),
        bytes: hit.bytes.clone(),
        span,
        line,
        text: places.text[hit.bytes].to_owned(),
        captures,
        unmatched_ruby_block: hit.unmatched_ruby_block,
    }))
}

/// The gaps of one file with the gaps that differ only in where they are made one: a pattern that
/// asks of a name that the file does not import has a gap at each of its occurrences, and a file
/// of a hundred of them reports one gap that lists a hundred places.
pub(super) fn merged(gaps: Vec<Gap>) -> Vec<Gap> {
    let mut kept: Vec<Gap> = Vec::new();
    for gap in gaps {
        let Gap::NoVerdict { file, at, reason, missing_target: None } = &gap else {
            kept.push(gap);
            continue;
        };
        let same = kept.iter_mut().find_map(|earlier| match earlier {
            Gap::NoVerdict { file: kept_file, at: places, reason: kept_reason, missing_target: None }
                if kept_file == file && kept_reason == reason =>
            {
                Some(places)
            }
            _ => None,
        });
        match same {
            Some(places) => places.extend(at.iter().copied()),
            None => kept.push(gap),
        }
    }
    kept
}

fn no_verdict(places: &Places<'_>, offset: usize, reason: String) -> Gap {
    crate::answer::no_verdict(places.file.clone(), vec![places.position(offset)], reason)
}

fn bound_captures(places: &Places<'_>, captures: Vec<Bound>) -> Result<Vec<AdmittedCapture>, Gap> {
    captures
        .into_iter()
        .map(|bound| {
            let (Ok(name), Some(span)) = (CaptureName::parse(&bound.name), places.span(&bound.bytes)) else {
                return Err(no_verdict(
                    places,
                    bound.bytes.start,
                    format!("${} has no span to print", bound.name),
                ));
            };
            Ok(AdmittedCapture {
                name,
                text: places.text[bound.bytes.clone()].to_owned(),
                bytes: bound.bytes,
                span,
                module: None,
            })
        })
        .collect()
}

/// Whether the capture of `requirement` resolves to its module. It records the module on the
/// capture when it does. A capture that the file does not import is a gap, never a match.
fn resolves_to_required(
    places: &Places<'_>,
    imports: &Imports,
    semantic: Option<&Semantic<'_>>,
    captures: &mut [AdmittedCapture],
    requirement: &CaptureRequirement,
    match_start: usize,
) -> Result<bool, Gap> {
    let Some(capture) = captures.iter_mut().find(|c| c.name == requirement.capture) else {
        return Err(no_verdict(
            places,
            match_start,
            format!("the match does not bind ${}", requirement.capture.as_str()),
        ));
    };
    if let Some(semantic) = semantic.filter(|_| requirement.declaration) {
        return semantic.requires(places.text, capture, &requirement.module);
    }
    let name = capture.text.trim();
    if imports.module_of(name).is_none() && imports.declares(name) {
        return Ok(false);
    }
    let module = imports.module_of(name).ok_or_else(|| {
        no_verdict(
            places,
            capture.bytes.start,
            format!(
                "${} is not imported in this file, so it cannot be shown to resolve to {}",
                requirement.capture.as_str(),
                requirement.module.as_str()
            ),
        )
    })?;
    let resolves = module == requirement.module.as_str();
    if resolves {
        capture.module = Some(requirement.module.clone());
    }
    Ok(resolves)
}
