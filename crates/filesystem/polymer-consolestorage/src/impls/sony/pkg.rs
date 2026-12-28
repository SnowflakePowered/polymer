use crate::Error;
use crate::installable::{IconHint, InstallContext, Reporting};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct SonyPkg {
    pub path: PathBuf,
    pub digest: [u8; 20],
}

impl SonyPkg {
    pub fn read(path: &Path, file: &mut File) -> Result<Self, Error> {
        let mut digest = [0; 20];
        file.seek(SeekFrom::End(-32))
            .and_then(|_| file.read_exact(&mut digest))
            .map_err(|error| Error::io(path, error))?;
        Ok(Self {
            path: path.to_owned(),
            digest,
        })
    }

    pub fn preview_icon(bytes: &[u8]) -> Option<String> {
        let image = image::load_from_memory(bytes).ok()?;
        match IconHint::image(image.into_rgba8()).ok()? {
            IconHint::Embedded(icon) => Some(icon.data_url()),
            _ => None,
        }
    }

    pub(crate) fn validate_path(path: &str) -> Result<(), Error> {
        if path.split('/').any(|part| {
            matches!(part, "" | "." | "..")
                || part.eq_ignore_ascii_case(".git")
                || part.ends_with(['.', ' '])
                || part.contains(['\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        }) {
            return Err(Error::InvalidPath(path.to_owned()));
        }
        Ok(())
    }

    pub(crate) fn validate_entries<'a>(
        entries: impl Iterator<Item = (&'a str, bool)>,
    ) -> Result<(), Error> {
        let mut paths = BTreeMap::new();
        for (name, is_file) in entries {
            Self::validate_path(name)?;
            if paths.insert(name.to_lowercase(), is_file).is_some() {
                return Err(Error::InvalidPath(format!("duplicate PKG path `{}`", name)));
            }
        }
        for path in paths.keys() {
            let mut ancestor = path.as_str();
            while let Some((parent, _)) = ancestor.rsplit_once('/') {
                if paths.get(parent) == Some(&true) {
                    return Err(Error::InvalidPath(format!(
                        "PKG file `{parent}` is also a directory"
                    )));
                }
                ancestor = parent;
            }
        }
        Ok(())
    }

    /// Check the package footer digest, also detecting replacement after open().
    pub fn verified_file(&self, context: &InstallContext) -> Result<File, Error> {
        let mut file = File::open(&self.path).map_err(|error| Error::io(&self.path, error))?;
        let size = file
            .metadata()
            .map_err(|error| Error::io(&self.path, error))?
            .len();
        let body_size = size
            .checked_sub(32)
            .ok_or_else(|| Error::malformed("PKG", "missing package digest"))?;
        context.phase(crate::installable::InstallPhase::Verifying, body_size);
        let mut hash = Sha1::new();
        let mut reader = Reporting {
            inner: (&mut file).take(body_size),
            context: context.clone(),
        };
        let mut buffer = [0; 64 * 1024];
        loop {
            let len = reader
                .read(&mut buffer)
                .map_err(|error| Error::io(&self.path, error))?;
            if len == 0 {
                break;
            }
            hash.update(&buffer[..len]);
        }
        let mut digest = [0; 20];
        file.read_exact(&mut digest)
            .map_err(|error| Error::io(&self.path, error))?;
        if digest != self.digest || hash.finalize().as_slice() != digest {
            return Err(Error::IntegrityMatchFailed {
                failed: self.path.display().to_string(),
            });
        }
        Ok(file)
    }
}
