use std::{fs, io, path::PathBuf};

use polymer_bluetooth::DeviceAddr;
use polymer_library::Directories;

pub(crate) struct BluetoothAssignment(PathBuf);

impl BluetoothAssignment {
    pub(crate) fn open(directories: &Directories) -> Self {
        Self(directories.storage().join("bluetooth-adapter"))
    }

    pub(crate) fn adapter(&self) -> Option<DeviceAddr> {
        fs::read_to_string(&self.0).ok()?.trim().parse().ok()
    }

    pub(crate) fn assign(&self, adapter: Option<DeviceAddr>) -> io::Result<()> {
        match adapter {
            Some(adapter) => fs::write(&self.0, adapter.to_string()),
            None => match fs::remove_file(&self.0) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            },
        }
    }
}
