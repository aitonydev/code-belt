//! The format references that the links of a file make, and those that name a target.

use std::ops::Range;

use code_contract::{FileTarget, FormatReference, Gap, WorkspacePath};

use crate::Ending;
use crate::shown::Text;
use crate::syntax::formats::Link;

use super::catalog::Catalog;
use super::domain::Domain;
use super::matching::matches_target;

impl Catalog<'_> {
    pub(super) fn outgoing(&self, source: &WorkspacePath, within: Option<&[Range<usize>]>) -> (Vec<FormatReference>, Vec<Gap>) {
        let Some(file) = self.file(source) else {
            return (Vec::new(), Vec::new());
        };
        let text = Text::new(source, &file.source);
        self.edges(&text, file.links(within), |_| true)
    }

    pub(super) fn incoming(
        &self,
        target: &FileTarget,
        domain: Domain,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<FormatReference>, Vec<Gap>), Ending> {
        if super::style::named(target).is_some() {
            return self.style_incoming(target, stop);
        }
        let mut gaps = Vec::new();
        let mut edges = Vec::new();
        for (path, file) in &self.ready {
            Ending::check_stop(stop)?;
            let text = Text::new(path, &file.source);
            let (incoming, limits) = self.edges(&text, file.links_named(path, domain, target), |observed| {
                matches_target(observed, target)
            });
            edges.extend(incoming);
            gaps.extend(limits);
        }
        Ok((edges, gaps))
    }

    fn edges<'b>(
        &self,
        text: &Text<'_>,
        links: impl Iterator<Item = &'b Link>,
        contains: impl Fn(&FileTarget) -> bool,
    ) -> (Vec<FormatReference>, Vec<Gap>) {
        let mut gaps = Vec::new();
        let mut edges = Vec::new();
        for link in links {
            match self.edge(text, link) {
                Ok(found) => edges.extend(found.into_iter().filter(|edge| contains(&edge.to))),
                Err(gap) => gaps.push(gap),
            }
        }
        (edges, gaps)
    }

    fn edge(&self, text: &Text<'_>, link: &Link) -> Result<Vec<FormatReference>, Gap> {
        let no_verdict = |failure: super::resolve::Unresolved| Gap::NoVerdict {
            file: text.file.clone(),
            at: text.position(link.at.start).ok().into_iter().collect(),
            reason: failure.reason,
            missing_target: failure.missing_target,
        };
        let targets = self.resolve(text.file, &link.target).map_err(no_verdict)?;
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let span = text
            .span(link.at.start, link.at.end)
            .map_err(|reason| no_verdict(reason.into()))?;
        let origin = link.format.meaning_origin();
        Ok(targets
            .into_iter()
            .map(|to| FormatReference { from: span.clone(), to, origin: origin.clone() })
            .collect())
    }
}
