//! The pinned YAML language server and its Node bundle.
use super::javascript_bundle::BundlePin;

pub(crate) const LANGUAGE_SERVER: &str = "yaml-language-server";
pub(super) const RELEASE: &str = "2.0.0";
pub(super) const SERVER: &str = "node_modules/yaml-language-server/bin/yaml-language-server";

pub(super) const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_YAML_SERVER_DIR",
    package: None,
    files: 1474,
    bytes: 17_165_830,
    digest: [
        0x25, 0x07, 0x9d, 0x1b, 0x7b, 0xac, 0xbc, 0x70, 0x47, 0xba, 0xe6, 0xb1, 0x20, 0x2d, 0x10, 0xe1, 0x18, 0xe3, 0x45, 0xdb,
        0xf1, 0x8c, 0x0c, 0xc0, 0xd7, 0x54, 0x1b, 0x38, 0x71, 0x16, 0x10, 0x73,
    ],
};
