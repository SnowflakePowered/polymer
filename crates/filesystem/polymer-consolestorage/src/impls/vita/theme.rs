use super::{
    VitaRif,
    depots::{
        VitaPfs,
        pkg::archive::{Archive, PackageKind},
    },
};
use crate::impls::sony::{TitleId, pkg::SonyPkg};
use crate::installable::InstallContext;
use crate::keys::{KeyIdentity, KeyReader, KeyRecord};
use crate::{DirectoryStorage, Error, Storage};
use std::{
    fs::{self, File},
    io,
    path::Path,
};
use tempfile::TempDir;

pub struct VitaTheme {
    source: TempDir,
    content: String,
    assets: Vec<String>,
}

impl VitaTheme {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let context = InstallContext::default();
        let mut file = File::open(path).map_err(|e| Error::io(path, e))?;
        let mut verified = SonyPkg::read(path, &mut file)?.verified_file(&context)?;
        let archive = Archive::read(&mut verified, PackageKind::Theme)?;
        if !archive.contains("theme.xml") {
            return Err(Error::Unsupported("Expected a Vita theme PKG".into()));
        }
        let content = archive.content_id().to_owned();
        if TitleId::from_content_id(&content).is_none() {
            return Err(Error::malformed("Vita theme", "invalid content ID"));
        }
        let assets = archive.theme_assets();
        let source = tempfile::tempdir().map_err(|e| Error::io(&std::env::temp_dir(), e))?;
        archive
            .extract(source.path(), &context)
            .map_err(|e| Error::io(path, e))?;
        Ok(Self {
            source,
            content,
            assets,
        })
    }

    pub async fn license(&self, keys: &dyn KeyReader) -> Result<Option<KeyRecord>, Error> {
        if !self.source.path().join("sce_pfs").exists() {
            return Ok(None);
        }
        let identity = KeyIdentity {
            namespace: "content".into(),
            id: self.content.clone(),
        };
        if let Some(record) = VitaRif::read(&self.source.path().join("sce_sys/package/work.bin"))
            .filter(|record| record.identity == identity)
        {
            return Ok(Some(record));
        }
        keys.read(&identity).await.map(Some).map_err(|_| {
            Error::Unsupported(format!(
                "Import the matching Vita license for {} before importing this theme",
                self.content
            ))
        })
    }

    pub fn extract(self, license: Option<KeyRecord>) -> Result<TempDir, Error> {
        let storage = DirectoryStorage::unmanaged(self.source.path());
        let image = if self.source.path().join("sce_pfs").exists() {
            let rif = license
                .as_ref()
                .and_then(|record| VitaRif::parse(&record.bytes))
                .filter(|rif| rif.id() == Some(self.content.as_str()))
                .ok_or_else(|| Error::Unsupported("Missing Vita theme license".into()))?;
            Some(VitaPfs::open_package(&storage, rif)?)
        } else {
            None
        };
        let output = tempfile::tempdir().map_err(|e| Error::io(&std::env::temp_dir(), e))?;
        for name in self.assets {
            let mut input = match &image {
                Some(pfs) => pfs.reader(&storage, &name)?,
                None => storage.open_read(&name)?,
            };
            let path = output.path().join(&name);
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| Error::io(&path, e))?;
            File::create_new(&path)
                .and_then(|mut file| io::copy(&mut input, &mut file))
                .map_err(|e| Error::io(&path, e))?;
        }
        Ok(output)
    }
}
