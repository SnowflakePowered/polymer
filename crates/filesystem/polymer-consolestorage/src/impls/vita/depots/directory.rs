use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::impls::sony::{TitleId, metadata::SonyMetadata};
use crate::installable::artifacts::{Artifact, ArtifactEntrypoint};
use crate::installable::{
    Depot, DepotFile, DepotType, DirectoryInstall, IconHint, InPlaceDepot, InstallContext,
    Installable,
};
use crate::keys::{KeyIdentity, KeyQuery, KeyReader, KeyRecord};
use crate::nand::VirtualNand;

use super::VitaPfs;
use super::pfs::PfsInstall;

/// A Vita application, patch, or add-on directory, either decrypted or a PFS dump with its license.
pub struct VitaDirectoryDepot {
    root: PathBuf,
    title_id: String,
    content_id: String,
    kind: DepotType,
    destination: String,
}

impl VitaDirectoryDepot {
    const LICENSE: &str = "sce_sys/package/work.bin";

    fn content_suffix<'a>(content_id: &'a str, title_id: &str) -> Result<&'a str, Error> {
        match TitleId::from_content_id(content_id) == Some(title_id) {
            true => Ok(&content_id[20..]),
            false => Err(Error::malformed(
                "sce_sys/param.sfo",
                "invalid DLC CONTENT_ID",
            )),
        }
    }

    fn license(&self) -> Option<(Vec<u8>, [u8; 16])> {
        let path = self.root.join(Self::LICENSE);
        let regular = std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
            metadata.is_file() && metadata.len() == VitaPfs::LICENSE_SIZE as u64
        });
        let rif = regular.then(|| std::fs::read(&path).ok()).flatten()?;
        let klicensee = VitaPfs::klicensee(&rif, &self.content_id)?;
        Some((rif, klicensee))
    }

    fn identity(&self) -> KeyIdentity {
        KeyIdentity {
            namespace: "content".into(),
            id: self.content_id.clone(),
        }
    }

    async fn klicensees(&self, keys: &dyn KeyReader) -> Vec<[u8; 16]> {
        let query = KeyQuery {
            namespace: Some("content".into()),
            title_id: Some(self.title_id.clone()),
        };
        let mut identities = vec![self.identity()];
        for key in keys.list(&query).await.unwrap_or_default() {
            if !identities.contains(&key.identity) {
                identities.push(key.identity);
            }
        }
        let mut candidates: Vec<[u8; 16]> =
            self.license().map(|(_, key)| key).into_iter().collect();
        for identity in identities {
            if let Ok(key) = keys.read(&identity).await
                && let Some(klicensee) = VitaPfs::klicensee(&key.bytes, &identity.id)
                && !candidates.contains(&klicensee)
            {
                candidates.push(klicensee);
            }
        }
        candidates
    }

    async fn pfs(
        &self,
        keys: &dyn KeyReader,
        context: &InstallContext,
    ) -> Result<Option<VitaPfs>, Error> {
        if !self.root.join("sce_pfs").exists() {
            return Ok(None);
        }
        let candidates = self.klicensees(keys).await;
        let root = self.root.clone();
        let missing = Error::Unsupported(format!(
            "{} has no matching license; install its application first",
            self.destination
        ));
        context
            .spawn_blocking(move |_| {
                for klicensee in candidates {
                    match VitaPfs::open(&root, klicensee) {
                        Ok(pfs) => return Ok(Some(pfs)),
                        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
                        Err(error) => return Err(Error::io(&root, error)),
                    }
                }
                Err(missing)
            })
            .await
            .map_err(|error| Error::Unsupported(format!("PFS worker failed: {error}")))?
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
        let icon = IconHint::read(storage, &format!("{root}/sce_sys/icon0.png"), self.kind)?;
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
        let named = TitleId::from_content_id(&self.content_id) == Some(self.title_id.as_str());
        let encrypted = self.root.join("sce_pfs").exists();
        Ok(self
            .license()
            .filter(|_| named)
            .filter(|(_, klicensee)| {
                !encrypted || VitaPfs::authenticate(&self.root, *klicensee).is_ok()
            })
            .map(|(bytes, _)| KeyRecord {
                identity: self.identity(),
                title_id: Some(self.title_id.clone()),
                bytes,
            })
            .into_iter()
            .collect())
    }

    fn open(root: &Path) -> Result<Self, Error> {
        let path = root.join("sce_sys/param.sfo");
        let sfo = SonyMetadata::read(
            File::open(&path).map_err(|error| Error::io(&path, error))?,
            &path.to_string_lossy(),
        )?;
        let title_id = sfo.get_string("TITLE_ID").unwrap_or_default();
        if TitleId::parse(title_id).is_none() {
            return Err(Error::malformed(
                path.to_string_lossy(),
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
            root: root.to_owned(),
            title_id: title_id.to_owned(),
            content_id: content_id.to_owned(),
            kind,
            destination,
        })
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
        keys: &dyn KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let stage = crate::installable::ComponentStage::new()?;
        let storage = stage.storage.clone();
        let component = crate::ArtifactComponent {
            id: self.destination.clone(),
            title: self.title_id.clone(),
            root: self.destination.clone(),
        };
        let pfs = self.pfs(keys, context).await?;
        let (root, destination) = (self.root.clone(), self.destination.clone());
        let artifacts = storage.clone();
        let finish = move |manifest| self.artifact(&*artifacts, manifest);
        let inner = match pfs {
            Some(pfs) => {
                VitaInstall::Pfs(PfsInstall::new(pfs, destination, storage, context, finish))
            }
            None => VitaInstall::Directory(Box::new(
                DirectoryInstall::new(root, destination, storage, context, finish)
                    .excluding(Self::LICENSE),
            )),
        };
        Ok(stage.install(inner, component, serde_json::Value::Null))
    }
}

enum VitaInstall<F> {
    Directory(Box<DirectoryInstall<F>>),
    Pfs(PfsInstall<F>),
}

impl<F: FnOnce(Vec<DepotFile>) -> Result<Artifact, Error>> Installable for VitaInstall<F> {
    async fn next_batch(
        &mut self,
        context: &InstallContext,
    ) -> Result<Option<Vec<DepotFile>>, Error> {
        match self {
            Self::Directory(install) => install.next_batch(context).await,
            Self::Pfs(install) => install.next_batch(context).await,
        }
    }

    async fn finish(self, manifest: Vec<DepotFile>) -> Result<Artifact, Error> {
        match self {
            Self::Directory(install) => install.finish(manifest).await,
            Self::Pfs(install) => install.finish(manifest).await,
        }
    }
}
