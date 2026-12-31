//! The targets of a platform without descriptor-relative no-follow writes. Opening a target always
//! refuses there, so no change reaches a write. `Target` has no value on this platform.

use std::path::Path;

use code_contract::WorkspacePath;

use super::{Replace, TargetFault};

const REASON: &str = "descriptor-relative writes that do not follow links are available only on Unix";

pub(in crate::change) struct Root;

impl Root {
    pub(in crate::change) fn open(_path: &Path) -> Result<Self, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn unlink_staged(
        &self,
        _file: &WorkspacePath,
        _name: &str,
        _known: &[blake3::Hash],
    ) -> Result<(), TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn require_absent(&self, _file: &WorkspacePath) -> Result<(), TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn is_absent(&self, _file: &WorkspacePath) -> Result<bool, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn read_state(&self, _file: &WorkspacePath) -> Result<Option<(Vec<u8>, u32)>, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn missing_folders(&self, _file: &WorkspacePath) -> Result<Vec<WorkspacePath>, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn make_folders(&self, folders: &[WorkspacePath]) -> Result<(), (WorkspacePath, Replace)> {
        match folders.first() {
            Some(folder) => Err((folder.clone(), Replace::Unsupported(REASON.to_owned()))),
            None => Ok(()),
        }
    }

    pub(in crate::change) fn remove_folder(&self, _folder: &WorkspacePath) -> Result<bool, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn create(
        &self,
        _file: &WorkspacePath,
        _bytes: &[u8],
        _mode: u32,
        _staging: &str,
    ) -> Result<(), Replace> {
        Err(Replace::Unsupported(REASON.to_owned()))
    }
}

pub(in crate::change) enum Target {}

impl Target {
    pub(in crate::change) fn open(_root: &Root, _file: &WorkspacePath) -> Result<Self, TargetFault> {
        Err(TargetFault::Unsupported(REASON.to_owned()))
    }

    pub(in crate::change) fn text(&self) -> &str {
        match *self {}
    }

    pub(in crate::change) fn mode(&self) -> u32 {
        match *self {}
    }

    pub(in crate::change) fn replace(
        &self,
        _bytes: &[u8],
        _staging: &str,
        _expected: &blake3::Hash,
        _before_publish: &dyn Fn(),
    ) -> Result<(), Replace> {
        match *self {}
    }

    pub(in crate::change) fn remove(
        &self,
        _staging: &str,
        _expected: &blake3::Hash,
        _expected_mode: u32,
        _before_publish: &dyn Fn(),
    ) -> Result<(), Replace> {
        match *self {}
    }
}
