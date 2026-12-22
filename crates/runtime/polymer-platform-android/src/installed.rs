use crate::java::Java;
use std::{io, path::PathBuf};

/// An emulator installed on the device, from a store or sideloaded.
pub struct InstalledPackage {
    pub name: String,
    pub version: String,
    /// The base APK; its splits and libraries are found from the package when it launches.
    pub apk: PathBuf,
}

impl InstalledPackage {
    /// The first of `packages` that is installed.
    pub fn find(packages: &[String]) -> io::Result<Option<Self>> {
        if packages.is_empty() {
            return Ok(None);
        }
        Java::installed(packages)
    }
}
