//! The pinned basedpyright version and its separate language server.
use crate::session::NotStarted;

use super::javascript_bundle::{self, Bundle, BundlePin};

pub(crate) const VERSION_PROGRAM: &str = "basedpyright";
pub(crate) const LANGUAGE_SERVER: &str = "basedpyright-langserver";
pub(super) const RELEASE: &str = "1.40.3";
pub(super) const SERVER: &str = "langserver.index.js";

const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_BASEDPYRIGHT_DIR",
    package: Some(("basedpyright", RELEASE)),
    files: 5419,
    bytes: 27_906_231,
    digest: [
        0x11, 0x48, 0x52, 0x21, 0x27, 0x1e, 0x0c, 0x22, 0xb4, 0xbb, 0xb0, 0x8e, 0x84, 0x93, 0x4b, 0xd2, 0x00, 0x7a, 0xb5, 0x52,
        0x3a, 0x14, 0xbb, 0x8f, 0x20, 0xe5, 0xb1, 0x60, 0xc9, 0x95, 0xfc, 0xe5,
    ],
};

pub(super) fn runner() -> Result<Bundle, NotStarted> {
    Bundle::resolve(&PIN)
}

pub(crate) fn look() -> Result<String, NotStarted> {
    javascript_bundle::look(&PIN, RELEASE)
}

/// The pinned basedpyright command line, without its arguments: the type checker that verifies a
/// change of Python source.
pub(crate) fn checker() -> Result<[std::path::PathBuf; 2], NotStarted> {
    runner().map(|runner| [runner.node.clone(), runner.entry("index.js")])
}
