use super::SwitchNand;
use crate::installable::{
    ComponentStage, Depot, DepotFile, DepotType, EmbeddedKeys, IconHint, InstallContext,
    InstallDepot, InstallPhase, Installable, artifacts::Artifact,
};
use crate::nand::VirtualNand;
use crate::{ArtifactComponent, Error, Storage};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

const ROOT: &str = "system/Contents/registered";
const MARKER: &str = "system/Contents/registered/.polymer-firmware";

pub struct SwitchFirmware {
    file: File,
    version: String,
    digest: String,
}

struct FirmwareInstall {
    files: Option<Vec<DepotFile>>,
    version: String,
}

impl SwitchFirmware {
    pub fn complete(storage: &dyn Storage) -> bool {
        let Ok(bytes) = storage.read_bytes(MARKER) else {
            return false;
        };
        let Ok(entries) = serde_json::from_slice::<Vec<(String, u64)>>(&bytes) else {
            return false;
        };
        !entries.is_empty()
            && entries.iter().all(|(name, len)| {
                Self::content_id(name).is_some()
                    && *len > 0
                    && storage
                        .metadata(&format!("{ROOT}/{name}/00"))
                        .is_ok_and(|m| m.len == *len)
            })
    }

    fn content_id(name: &str) -> Option<&str> {
        let id = name
            .strip_suffix(".cnmt.nca")
            .or_else(|| name.strip_suffix(".nca"))?;
        (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
    }

    fn extract(
        mut self,
        stage: ComponentStage,
        context: &InstallContext,
    ) -> Result<(ComponentStage, FirmwareInstall), Error> {
        let mut hash = Sha256::new();
        std::io::copy(&mut self.file, &mut hash)
            .map_err(|e| Error::malformed("firmware", e.to_string()))?;
        if format!("{:x}", hash.finalize()) != self.digest {
            return Err(Error::IntegrityMatchFailed {
                failed: "firmware ZIP".into(),
            });
        }
        self.file
            .rewind()
            .map_err(|e| Error::malformed("firmware", e.to_string()))?;
        let mut zip = zip::ZipArchive::new(BufReader::new(self.file))
            .map_err(|e| Error::malformed("firmware", e.to_string()))?;
        if !(2..=4096).contains(&zip.len()) {
            return Err(Error::malformed("firmware", "invalid archive size"));
        }
        let mut names = BTreeSet::new();
        let mut manifest = Vec::new();
        let mut entries = Vec::new();
        let mut metadata = 0;
        let mut remaining = 1024 * 1024 * 1024u64;
        context.phase(InstallPhase::Installing, zip.len() as u64);
        for index in 0..zip.len() {
            let file = zip
                .by_index(index)
                .map_err(|e| Error::malformed("firmware", e.to_string()))?;
            let name = file
                .name()
                .map_err(|e| Error::malformed("firmware", e.to_string()))?
                .to_ascii_lowercase();
            let id = Self::content_id(&name).ok_or_else(|| Error::InvalidPath(name.clone()))?;
            let size = file.size();
            if !file.is_file()
                || file.is_symlink()
                || !names.insert(id.to_owned())
                || !(512..=remaining.min(256 << 20)).contains(&size)
            {
                return Err(Error::InvalidPath(name));
            }
            remaining -= size;
            let mut bytes = Vec::new();
            file.take(size + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| Error::malformed("firmware", e.to_string()))?;
            if bytes.len() as u64 != size
                || !format!("{:x}", Sha256::digest(&bytes)).starts_with(id)
            {
                return Err(Error::IntegrityMatchFailed { failed: name });
            }
            metadata += usize::from(name.ends_with(".cnmt.nca"));
            let name = format!("{id}.nca");
            let path = format!("{ROOT}/{name}/00");
            let result = stage.storage.install_bytes(&bytes, &path)?;
            manifest.push(DepotFile::new(path.into(), result.blake3, size));
            entries.push((name, size));
            context.advance(1);
        }
        if metadata == 0 || metadata == entries.len() {
            return Err(Error::malformed(
                "firmware",
                "missing system content or metadata",
            ));
        }
        let bytes = serde_json::to_vec(&entries)
            .map_err(|e| Error::malformed("firmware", e.to_string()))?;
        let result = stage.storage.install_bytes(&bytes, MARKER)?;
        manifest.push(DepotFile::new(
            MARKER.into(),
            result.blake3,
            bytes.len() as u64,
        ));
        Ok((
            stage,
            FirmwareInstall {
                files: Some(manifest),
                version: self.version,
            },
        ))
    }
}

impl EmbeddedKeys for SwitchFirmware {}

impl Depot for SwitchFirmware {
    type Context = ();

    fn open(path: &Path, _: ()) -> Result<Self, Error> {
        let (version, digest) = path
            .file_name()
            .and_then(|v| v.to_str())
            .and_then(|name| name.strip_prefix("Firmware."))
            .and_then(|v| v.strip_suffix(".zip"))
            .and_then(|v| v.split_once('-'))
            .ok_or_else(|| Error::malformed("firmware", "expected a verified firmware download"))?;
        if version.split('.').count() != 3
            || !version.split('.').all(|s| s.parse::<u16>().is_ok())
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::malformed("firmware", "invalid version or digest"));
        }
        Ok(Self {
            file: File::open(path).map_err(|e| Error::io(path, e))?,
            version: version.into(),
            digest: digest.into(),
        })
    }
}

impl InstallDepot for SwitchFirmware {
    fn satisfies<N: VirtualNand + ?Sized>(&self, nand: &N) -> Result<(), Error> {
        if nand.platform() != SwitchNand::PLATFORM || !SwitchNand::has_structure(&*nand.root()) {
            return Err(Error::IncompatibleNand);
        }
        Ok(())
    }
    fn depot_type(&self) -> DepotType {
        DepotType::System
    }
    async fn install<N: VirtualNand + ?Sized>(
        self,
        _: &N,
        _: &dyn crate::keys::KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let (stage, install) = context
            .spawn_blocking(move |ctx| self.extract(ComponentStage::new()?, ctx))
            .await
            .map_err(|e| Error::Unsupported(e.to_string()))??;
        Ok(stage.install(
            install,
            ArtifactComponent {
                id: ROOT.into(),
                title: "firmware".into(),
                root: ROOT.into(),
            },
            serde_json::Value::Null,
        ))
    }
}

impl Installable for FirmwareInstall {
    async fn next_batch(&mut self, _: &InstallContext) -> Result<Option<Vec<DepotFile>>, Error> {
        Ok(self.files.take())
    }
    async fn finish(self, files: Vec<DepotFile>) -> Result<Artifact, Error> {
        Artifact::new(
            "firmware".into(),
            DepotType::System,
            files,
            "Nintendo Switch system software".into(),
            Some(self.version),
            vec![IconHint::Builtin(DepotType::System)],
            None,
        )
    }
}
