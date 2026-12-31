//! The pinned Fallow, found in the shared program store, which vouches for its bytes. It is never
//! fetched here, and nothing is started to find it. Fallow 3 and 4 refuse each other's settings,
//! so a workspace whose Gates lock names an accepted release is read with that release.

use std::path::{Path, PathBuf};

use ait_core::program::{Platform, ToolPin, accepted_pins, pins};
use ait_process::program::{ProgramError, Store};
use code_contract::{EvidenceAvailability, EvidenceSource, Gap, Provider};

const NAME: &str = "fallow";
const LOCK: &str = "config/quality.lock.json";
pub(super) const INSTALL: &str = "`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`";

/// The installed Fallow, and how an answer names it.
pub(super) struct Fallow {
    pub(super) path: PathBuf,
    pub(super) provider: Provider,
}

/// Whether the release takes the commands of Fallow 4 and prints its reports.
pub(super) fn is_release_4(provider: &Provider) -> bool {
    provider.version.starts_with("4.")
}

/// The installed Fallow for the workspace at `root`, or the gap that names what is missing and
/// how to get it.
pub(super) fn resolve(root: &Path) -> Result<Fallow, Gap> {
    let pin = locked(root).map_err(|reason| unavailable(format!("{NAME} ({LOCK}: {reason})")))?;
    find(pin).map_err(|(program, error)| match error {
        ProgramError::Absent => unavailable(program),
        other => unavailable(format!(
            "{program} (its store entry is not usable: {other})"
        )),
    })
}

pub(crate) fn availability() -> EvidenceAvailability {
    match find(listed()) {
        Ok(fallow) => EvidenceAvailability::Available { program: fallow.provider },
        Err((program, ProgramError::Absent)) => EvidenceAvailability::Missing { program, install: INSTALL.to_owned() },
        Err((program, reason)) => {
            EvidenceAvailability::Unavailable { program, reason: reason.to_string(), install: INSTALL.to_owned() }
        }
    }
}

fn listed() -> Option<&'static ToolPin> {
    pins().iter().find(|pin| pin.name().as_str() == NAME)
}

/// The release that the lock of the workspace names, else the listed one.
fn locked(root: &Path) -> Result<Option<&'static ToolPin>, String> {
    #[derive(serde::Deserialize)]
    struct Lock {
        tools: Vec<ToolPin>,
    }
    let bytes = match std::fs::read(root.join(LOCK)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(listed()),
        Err(error) => return Err(error.to_string()),
    };
    let lock: Lock = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    let Some(named) = lock.tools.iter().find(|pin| pin.name().as_str() == NAME) else {
        return Ok(listed());
    };
    accepted_pins()
        .find(|pin| *pin == named)
        .map(Some)
        .ok_or_else(|| {
            format!(
                "it pins {NAME} {}, which this Code Belt does not accept",
                named.version()
            )
        })
}

fn find(pin: Option<&ToolPin>) -> Result<Fallow, (String, ProgramError)> {
    let Some(pin) = pin else {
        return Err((NAME.to_owned(), ProgramError::Absent));
    };
    let provider = Provider { name: NAME.to_owned(), version: pin.version().to_owned() };
    let Some((platform, store)) = Platform::current().zip(Store::default_location()) else {
        return Err((super::name_of(&provider), ProgramError::Absent));
    };
    match store.verified_path(pin, platform) {
        Ok(path) => Ok(Fallow { path, provider }),
        Err(error) => Err((super::name_of(&provider), error)),
    }
}

fn unavailable(program: String) -> Gap {
    Gap::EvidenceSourceUnavailable { source: EvidenceSource::ConventionSource, program, install: INSTALL.to_owned() }
}
