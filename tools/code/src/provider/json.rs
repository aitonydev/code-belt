//! The pinned JSON language server and its Node bundle.
use super::javascript_bundle::BundlePin;

pub(crate) const LANGUAGE_SERVER: &str = "vscode-json-language-server";
pub(super) const RELEASE: &str = "4.10.0";
pub(super) const SERVER: &str = "node_modules/vscode-langservers-extracted/bin/vscode-json-language-server";

pub(super) const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_JSON_SERVER_DIR",
    package: None,
    files: 4973,
    bytes: 80_933_945,
    digest: [
        0x5a, 0xc6, 0xf9, 0xde, 0xf5, 0x53, 0xf1, 0x4f, 0xd0, 0x17, 0x0a, 0xe8, 0x3a, 0x32, 0xfb, 0xe1, 0xa8, 0x4c, 0x26, 0x4e,
        0xfe, 0xb9, 0x56, 0x8b, 0xec, 0xdd, 0x9e, 0x39, 0xbb, 0x3a, 0xa7, 0x2b,
    ],
};
