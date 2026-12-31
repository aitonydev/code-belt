//! The pinned Svelte script definition runner.
use crate::session::NotStarted;

use super::javascript_bundle::{Bundle, BundlePin};

pub(crate) const LANGUAGE_SERVER: &str = "svelteserver";
pub(super) const RELEASE: &str = "0.19.1";
pub(super) const SERVER: &str = "node_modules/svelte-language-server/bin/server.js";

const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_SVELTE_SERVER_DIR",
    package: None,
    files: 2335,
    bytes: 52_882_064,
    digest: [
        0x61, 0x5b, 0xd8, 0xeb, 0x66, 0x2c, 0xc7, 0x9f, 0x6f, 0xcf, 0xe9, 0x69, 0x54, 0x95, 0x2b, 0xf1, 0x01, 0x94, 0xf9, 0xf9,
        0x40, 0xbb, 0x6a, 0x03, 0xc9, 0xf8, 0xf0, 0xbe, 0x66, 0x5c, 0x61, 0x2d,
    ],
};

pub(super) fn runner() -> Result<Bundle, NotStarted> {
    Bundle::resolve(&PIN)
}

pub(crate) fn inspect() -> super::BundleSelection {
    super::javascript_bundle::inspect(&PIN, RELEASE)
}
