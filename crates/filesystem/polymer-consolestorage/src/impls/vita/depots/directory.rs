use std::fs::File;
use std::path::{Path, PathBuf};

use super::super::VitaRif;
use crate::Error;
use crate::impls::sony::{TitleId, metadata::SonyMetadata};
use crate::installable::artifacts::{Artifact, ArtifactEntrypoint};
use crate::installable::{
    Depot, DepotFile, DepotType, DirectoryInstall, IconHint, InPlaceDepot, InstallContext,
    Installable,
};
use crate::keys::{KeyReader, KeyRecord};
use crate::nand::VirtualNand;

use super::VitaPfs;

/// A Vita application, patch, or add-on directory, either decrypted or a PFS dump with its license.
pub struct VitaDirectoryDepot {
    root: PathBuf,
    _staging: Option<tempfile::TempDir>,
    title_id: String,
    content_id: String,
    kind: DepotType,
    destination: String,
}

impl VitaDirectoryDepot {
    pub(super) fn from_sfo(root: PathBuf, sfo: &orbis_unpkg::Psf) -> Result<Self, Error> {
        let title_id = sfo.get_string("TITLE_ID").unwrap_or_default();
        if TitleId::parse(title_id).is_none() {
            return Err(Error::malformed(
                "sce_sys/param.sfo",
                "invalid Vita TITLE_ID",
            ));
        }
        let content_id = sfo.get_string("CONTENT_ID").unwrap_or_default();
        let (kind, destination) = match sfo.get_string("CATEGORY") {
            Some("gd") => (DepotType::App, format!("ux0/app/{title_id}")),
            Some("gp") => (DepotType::AppUpdate, format!("ux0/patch/{title_id}")),
            Some("ac") => {
                let suffix = Self::content_suffix(content_id, title_id)?;
                (
                    DepotType::AppContent,
                    format!("ux0/addcont/{title_id}/{suffix}"),
                )
            }
            category => {
                return Err(Error::Unsupported(format!(
                    "Vita depot category {category:?}"
                )));
            }
        };
        Ok(Self {
            root,
            _staging: None,
            title_id: title_id.to_owned(),
            content_id: content_id.to_owned(),
            kind,
            destination,
        })
    }

    pub(super) fn staged(mut self, staging: tempfile::TempDir) -> Self {
        self.root = staging.path().to_owned();
        self._staging = Some(staging);
        self
    }

    pub(super) const LICENSE: &str = "sce_sys/package/work.bin";

    fn content_suffix<'a>(content_id: &'a str, title_id: &str) -> Result<&'a str, Error> {
        match TitleId::from_content_id(content_id) == Some(title_id) {
            true => Ok(&content_id[20..]),
            false => Err(Error::malformed(
                "sce_sys/param.sfo",
                "invalid DLC CONTENT_ID",
            )),
        }
    }

    pub fn title_id(&self) -> &str {
        &self.title_id
    }

    pub fn install_path(&self) -> &str {
        &self.destination
    }

    fn artifact(
        self,
        storage: &dyn crate::Storage,
        manifest: Vec<DepotFile>,
    ) -> Result<Artifact, Error> {
        let root = &self.destination;
        let path = format!("{root}/sce_sys/param.sfo");
        let sfo = SonyMetadata::read(storage.open_read(&path)?, &path)?;
        if sfo.get_string("TITLE_ID") != Some(self.title_id.as_str())
            || sfo.get_string("CONTENT_ID").unwrap_or_default() != self.content_id
        {
            return Err(Error::malformed(path, "installed Vita identity changed"));
        }
        let category = match self.kind {
            DepotType::App => "gd",
            DepotType::AppUpdate => "gp",
            DepotType::AppContent => "ac",
            _ => unreachable!("Vita directory depot category"),
        };
        if sfo.get_string("CATEGORY") != Some(category) {
            return Err(Error::malformed(path, "installed Vita category changed"));
        }
        let icon = if storage.exists(&format!("{root}/sce_pfs/files.db")) {
            IconHint::Builtin(self.kind)
        } else {
            IconHint::read(storage, &format!("{root}/sce_sys/icon0.png"), self.kind)?
        };
        Artifact::new(
            format!("{}:{}", root, self.content_id),
            self.kind,
            manifest,
            SonyMetadata::title(&sfo)
                .unwrap_or(&self.title_id)
                .to_owned(),
            sfo.get_string("APP_VER")
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned),
            vec![icon],
            (self.kind == DepotType::App).then(|| ArtifactEntrypoint {
                root: root.clone(),
                path: "eboot.bin".to_owned(),
                package: root.clone(),
            }),
        )
    }
}

impl InPlaceDepot for VitaDirectoryDepot {
    const PLATFORM: &'static str = super::super::VitaNand::PLATFORM;
    const MARKERS: &'static [&'static str] = &["sce_sys/param.sfo"];

    fn locate(path: &Path) -> Result<Self, Error> {
        let depot = <Self as Depot>::open(path)?;
        if depot.root.join("sce_pfs").exists() {
            return Err(Error::Unsupported(
                "encrypted Vita content requires PFS decryption".to_owned(),
            ));
        }
        Ok(depot)
    }

    fn title_at(install_path: &str) -> Option<String> {
        let rest = ["ux0/app/", "ux0/patch/", "ux0/addcont/"]
            .iter()
            .find_map(|prefix| install_path.strip_prefix(prefix))?;
        rest.split('/').next().map(str::to_owned)
    }

    fn title(&self) -> String {
        self.title_id.clone()
    }

    fn keys(&self) -> Result<Vec<KeyRecord>, Error> {
        self.embedded_keys()
    }

    fn id(&self) -> String {
        format!("{}:{}", self.destination, self.content_id)
    }

    fn kind(&self) -> DepotType {
        self.kind
    }

    fn install_path(&self) -> String {
        self.destination.clone()
    }

    fn entrypoint(&self) -> Result<Option<ArtifactEntrypoint>, Error> {
        if self.kind != DepotType::App {
            return Ok(None);
        }
        let eboot = self.root.join("eboot.bin");
        if !eboot.is_file() {
            return Err(Error::io(&eboot, std::io::ErrorKind::NotFound.into()));
        }
        Ok(Some(ArtifactEntrypoint {
            root: self.destination.clone(),
            path: "eboot.bin".to_owned(),
            package: self.destination.clone(),
        }))
    }
}

impl Depot for VitaDirectoryDepot {
    fn embedded_keys(&self) -> Result<Vec<KeyRecord>, Error> {
        let record = VitaRif::read(&self.root.join(Self::LICENSE))
            .filter(|key| {
                key.identity.id == self.content_id
                    && key.title_id.as_deref() == Some(&self.title_id)
            })
            .filter(|key| {
                !self.root.join("sce_pfs").exists()
                    || VitaRif::parse(&key.bytes)
                        .is_some_and(|rif| VitaPfs::authenticate(&self.root, rif.klicensee).is_ok())
            });
        Ok(record.into_iter().collect())
    }

    fn open(root: &Path) -> Result<Self, Error> {
        let path = root.join("sce_sys/param.sfo");
        let sfo = SonyMetadata::read(
            File::open(&path).map_err(|error| Error::io(&path, error))?,
            &path.to_string_lossy(),
        )?;
        Self::from_sfo(root.to_owned(), &sfo)
    }

    fn satisfies<N: VirtualNand + ?Sized>(&self, nand: &N) -> Result<(), Error> {
        if nand.platform() != super::super::VitaNand::PLATFORM {
            return Err(Error::IncompatibleNand);
        }
        Ok(())
    }

    fn validate_contents(&self, _context: &InstallContext) -> Vec<String> {
        let mut invalid = Vec::new();
        if !self.root.join("sce_sys/param.sfo").is_file() {
            invalid.push("sce_sys/param.sfo".to_owned());
        }
        if matches!(self.kind, DepotType::App | DepotType::AppUpdate)
            && !self.root.join("eboot.bin").is_file()
        {
            invalid.push("eboot.bin".to_owned());
        }
        if self.root.join("sce_pfs").exists() {
            for name in ["sce_pfs/files.db", "sce_pfs/unicv.db"] {
                if !self.root.join(name).is_file() {
                    invalid.push(name.to_owned());
                }
            }
        }
        for entry in walkdir::WalkDir::new(&self.root) {
            match entry {
                Ok(entry) if entry.file_type().is_file() || entry.file_type().is_dir() => {}
                Ok(entry) => invalid.push(entry.path().display().to_string()),
                Err(error) => invalid.push(error.to_string()),
            }
        }
        invalid
    }

    fn depot_type(&self) -> DepotType {
        self.kind
    }

    async fn install<N: VirtualNand + ?Sized>(
        self,
        _nand: &N,
        _keys: &dyn KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let stage = crate::installable::ComponentStage::new()?;
        let storage = stage.storage.clone();
        let component = crate::ArtifactComponent {
            id: self.destination.clone(),
            title: self.title_id.clone(),
            root: self.destination.clone(),
        };

        let (root, destination) = (self.root.clone(), self.destination.clone());
        let artifacts = storage.clone();
        let finish = move |manifest| self.artifact(&*artifacts, manifest);
        let inner = DirectoryInstall::new(root, destination, storage, context, finish)
            .excluding(Self::LICENSE);
        Ok(stage.install(inner, component, serde_json::Value::Null))
    }
}
