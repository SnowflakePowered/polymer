use std::fs::File;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::impls::sony::{TitleId, metadata::SonyMetadata};
use crate::installable::artifacts::{Artifact, ArtifactEntrypoint};
use crate::installable::{
    Depot, DepotFile, DepotType, DirectoryInstall, IconHint, InPlaceDepot, InstallContext,
    Installable,
};
use crate::nand::VirtualNand;

/// An already-decrypted Vita application, patch, or add-on directory.
/// PKG/PFS decryption and license installation are deliberately separate.
pub struct VitaDirectoryDepot {
    root: PathBuf,
    title_id: String,
    content_id: String,
    kind: DepotType,
    destination: String,
}

impl VitaDirectoryDepot {
    fn content_suffix<'a>(content_id: &'a str, title_id: &str) -> Result<&'a str, Error> {
        let valid = content_id.len() == 36
            && content_id.get(7..16) == Some(title_id)
            && content_id.as_bytes()[6] == b'-'
            && content_id.as_bytes()[16] == b'_'
            && content_id.as_bytes()[19] == b'-'
            && content_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
        if !valid {
            return Err(Error::malformed(
                "sce_sys/param.sfo",
                "invalid DLC CONTENT_ID",
            ));
        }
        Ok(&content_id[20..])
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
        if self.root.join("sce_pfs").exists() {
            invalid.push("sce_pfs (encrypted content requires PFS decryption)".to_owned());
        }
        // DirectoryInstall must never follow an input link outside the depot.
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
        _keys: &dyn crate::keys::KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let stage = crate::installable::ComponentStage::new()?;
        let storage = stage.storage.clone();
        let component = crate::ArtifactComponent {
            id: self.destination.clone(),
            title: self.title_id.clone(),
            root: self.destination.clone(),
        };
        let inner = DirectoryInstall::new(
            self.root.clone(),
            self.destination.clone(),
            storage.clone(),
            context,
            move |manifest| self.artifact(&*storage, manifest),
        );
        Ok(stage.install(inner, component, serde_json::Value::Null))
    }
}
