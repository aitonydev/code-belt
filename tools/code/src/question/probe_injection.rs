//! Places string-token injection evidence in the probe's admitted files.

use code_contract::{Limit, ProbeClass, SitePlace, WorkspacePath};

use super::Ending;
use super::probe::Judged;
use crate::Code;
use crate::probe::injection::{self, Finding};

impl Code {
    pub(super) fn judge_injection(&self, scope: Option<&WorkspacePath>) -> Result<Judged, Ending> {
        let mut judged = self.judge_typescript(scope, sites)?;
        judged.limits.push(Limit::OtherInjectionStyles);
        Ok(judged)
    }
}

fn sites(judged: &mut Judged, file: &WorkspacePath, text: &str) {
    let Some(observed) = injection::read(file, text) else {
        judged.unparsed(file);
        return;
    };
    judged.examined.push(file.clone());
    for site in observed {
        let (start, end) = site.range;
        match site.finding {
            Finding::Token(token) => judged.site(
                file,
                text,
                (start, end),
                |span, line_text| SitePlace::Expression { span, line_text },
                ProbeClass::InjectionToken { token: ait_core::redact::redact(&token).text().to_owned() },
            ),
            Finding::Unknown(reason) => judged.unclassified(file, text, site.range, reason),
        }
    }
}
