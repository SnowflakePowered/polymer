mod crypto;
mod files;
mod handle;
mod overlay;
mod unicv;

use crate::impls::vita::VitaRif;
use crate::{Error, Storage};
use crypto::PfsCipher;
use files::FilesDb;
pub(crate) use overlay::PfsOverlay;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use unicv::UnicvDb;

/// A file listed in a PFS image's files.db, relative to the image root.
#[derive(Clone)]
pub struct PfsFile {
    pub path: String,
    pub size: u64,
    pub encrypted: bool,
    signed: bool,
    table: u32,
}

impl PfsFile {
    fn protected(&self) -> bool {
        self.encrypted || self.signed
    }
}

/// A read-only gamedata PFS image (app, patch, or add-on content) as dumped by NoNpDrm.
pub struct VitaPfs {
    cipher: PfsCipher,
    unicv: UnicvDb,
    directories: HashSet<String>,
    files: HashMap<String, PfsFile>,
}

impl VitaPfs {
    pub fn authenticate(root: &Path, klicensee: [u8; 16]) -> io::Result<()> {
        let db = FilesDb::read(fs::read(root.join("sce_pfs/files.db"))?)?;
        db.authenticate(&PfsCipher::new(klicensee, db.salt()))
    }

    pub(in crate::impls::vita) fn open_package(
        storage: &dyn Storage,
        license: &VitaRif,
    ) -> Result<std::sync::Arc<Self>, Error> {
        let files = "sce_pfs/files.db";
        let db = FilesDb::read(storage.read_bytes(files)?)
            .map_err(|e| Error::io(Path::new(files), e))?;
        let cipher = PfsCipher::new(license.klicensee, db.salt());
        db.authenticate(&cipher)
            .map_err(|_| Error::Unsupported("Vita license does not match the theme".into()))?;
        let table = "sce_pfs/unicv.db";
        Self::build(db, cipher, storage.read_bytes(table)?)
            .map(std::sync::Arc::new)
            .map_err(|e| Error::io(Path::new(table), e))
    }

    pub(in crate::impls::vita) fn reader(
        self: &std::sync::Arc<Self>,
        storage: &dyn Storage,
        path: &str,
    ) -> Result<crate::StorageReader, Error> {
        let file = self
            .files
            .get(path)
            .ok_or_else(|| Error::InvalidPath(path.to_owned()))?;
        Ok(crate::StorageReader::new(handle::PfsHandle::open(
            storage.open(path, false)?,
            self,
            file,
        )?))
    }

    fn open(
        storage: &dyn Storage,
        licenses: &dyn Storage,
        root: &str,
        title: &str,
    ) -> Result<Self, Error> {
        let license_dir = format!("ux0/license/{title}");
        let missing = || {
            Error::io(
                Path::new(root),
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("No matching Vita license for {root}"),
                ),
            )
        };
        let mut entries = licenses
            .read_dir(&license_dir, false)
            .map_err(|_| missing())?;
        let db = FilesDb::read(storage.read_bytes(&format!("{root}/sce_pfs/files.db"))?)
            .map_err(|e| Error::io(Path::new(root), e))?;
        let cipher = entries
            .find_map(|entry| {
                let id = entry.name.strip_suffix(".rif")?;
                let bytes = licenses.read_bytes(&entry.path).ok()?;
                let key = VitaRif::parse(&bytes)
                    .filter(|rif| rif.id() == Some(id))?
                    .klicensee;
                let cipher = PfsCipher::new(key, db.salt());
                db.authenticate(&cipher).ok().map(|_| cipher)
            })
            .ok_or_else(missing)?;
        let data = storage.read_bytes(&format!("{root}/sce_pfs/unicv.db"))?;
        Self::build(db, cipher, data).map_err(|e| Error::io(Path::new(root), e))
    }

    fn build(db: FilesDb, cipher: PfsCipher, data: Vec<u8>) -> io::Result<Self> {
        let unicv = UnicvDb::read(data)?;
        let (directories, files) = db.tree()?;
        files
            .iter()
            .filter(|file| file.size != 0 && file.protected())
            .try_for_each(|file| unicv.table_for(file).map(drop))?;
        Ok(Self {
            cipher,
            unicv,
            directories: directories.into_iter().collect(),
            files: files
                .into_iter()
                .map(|file| (file.path.clone(), file))
                .collect(),
        })
    }
}
