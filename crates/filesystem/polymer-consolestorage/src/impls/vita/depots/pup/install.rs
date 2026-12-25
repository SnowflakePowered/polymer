use super::VitaPupDepot;
use super::reader::Pup;
use crate::installable::artifacts::Artifact;
use crate::installable::{
    DepotFile, DepotType, IconHint, InstallContext, InstallPhase, Installable, StorageWriter,
};
use crate::{Error, Storage};
use parking_lot::Mutex;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) struct PupInstall {
    extraction: Arc<Mutex<PupExtraction>>,
    depot: VitaPupDepot,
}

struct PupExtraction {
    pup: Pup,
    manifest: Vec<DepotFile>,
    paths: BTreeSet<String>,
    index: usize,
    storage: Arc<dyn Storage>,
}

impl PupInstall {
    pub async fn new(
        depot: &VitaPupDepot,
        storage: Arc<dyn Storage>,
        context: &InstallContext,
    ) -> Result<Self, Error> {
        let path = depot.path.clone();
        let extraction = context
            .spawn_blocking(move |context| {
                let pup = Pup::open(&path).map_err(|e| Error::io(&path, e))?;
                context.phase(
                    InstallPhase::Installing,
                    pup.partitions
                        .iter()
                        .flat_map(|partition| &partition.packages)
                        .map(|(_, size)| size)
                        .sum(),
                );
                Ok::<_, Error>(PupExtraction {
                    pup,
                    manifest: Vec::new(),
                    paths: BTreeSet::new(),
                    index: 0,
                    storage,
                })
            })
            .await
            .map_err(|e| Error::Unsupported(format!("PUP worker failed: {e}")))??;
        Ok(Self {
            extraction: Arc::new(Mutex::new(extraction)),
            depot: depot.clone(),
        })
    }
}

impl PupExtraction {
    fn image(&mut self, context: &InstallContext) -> Result<(&'static str, File), Error> {
        let partition = &self.pup.partitions[self.index];
        let (name, packages) = (partition.name, partition.packages.clone());
        let mut image = tempfile::tempfile().map_err(|e| Error::io(&std::env::temp_dir(), e))?;
        for package in packages {
            let bytes = self
                .pup
                .package(package)
                .map_err(|e| Error::malformed("PUP", e.to_string()))?;
            image
                .write_all(&bytes)
                .map_err(|e| Error::io(&std::env::temp_dir(), e))?;
            context.advance(package.1);
        }
        image
            .seek(SeekFrom::Start(0))
            .map_err(|e| Error::io(&std::env::temp_dir(), e))?;
        Ok((name, image))
    }

    fn next_partition(&mut self, context: &InstallContext) -> Result<(), Error> {
        let (name, image) = self.image(context)?;
        let malformed = |e: &dyn std::fmt::Display| Error::malformed(name, e.to_string());
        if name == "pd0" {
            let volume = exfat::ExFat::open(image).map_err(|e| malformed(&e))?;
            self.exfat(name, volume.into_iter().collect())?;
        } else {
            let volume = fatfs::FileSystem::new(image, fatfs::FsOptions::new())
                .map_err(|e| malformed(&e))?;
            self.fat(name, volume.root_dir())?;
        }
        self.index += 1;
        Ok(())
    }

    fn fat(&mut self, root: &str, dir: fatfs::Dir<'_, File>) -> Result<(), Error> {
        for entry in dir.iter() {
            let entry = entry.map_err(|e| Error::malformed(root, e.to_string()))?;
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let path = Self::child(root, &name)?;
            if entry.is_dir() {
                self.storage.create_dir_all(&path)?;
                self.fat(&path, entry.to_dir())?;
            } else {
                self.write(path, entry.to_file(), entry.len())?;
            }
        }
        Ok(())
    }

    fn exfat(&mut self, root: &str, items: Vec<exfat::directory::Item<File>>) -> Result<(), Error> {
        for item in items {
            match item {
                exfat::directory::Item::Directory(dir) => {
                    let path = Self::child(root, dir.name())?;
                    self.storage.create_dir_all(&path)?;
                    let items = dir
                        .open()
                        .map_err(|e| Error::malformed(root, e.to_string()))?;
                    self.exfat(&path, items)?;
                }
                exfat::directory::Item::File(mut file) => {
                    let path = Self::child(root, file.name())?;
                    let len = file.len();
                    match file
                        .open()
                        .map_err(|e| Error::malformed(root, e.to_string()))?
                    {
                        Some(reader) => self.write(path, reader, len)?,
                        None => self.write(path, io::empty(), len)?,
                    }
                }
            }
        }
        Ok(())
    }

    fn child(root: &str, name: &str) -> Result<String, Error> {
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
            return Err(Error::InvalidPath(format!("{root}/{name}")));
        }
        Ok(format!("{root}/{name}"))
    }

    fn write(&mut self, path: String, mut reader: impl Read, len: u64) -> Result<(), Error> {
        if !self.paths.insert(path.to_lowercase()) {
            return Err(Error::malformed("PUP", "duplicate firmware file"));
        }
        let mut writer = StorageWriter {
            file: self.storage.create(&path)?,
            position: 0,
            hash: blake3::Hasher::new(),
        };
        io::copy(&mut reader, &mut writer)
            .and_then(|_| writer.flush())
            .map_err(|e| Error::io(&PathBuf::from(&path), e))?;
        if writer.position != len {
            return Err(Error::malformed("PUP", "truncated firmware file"));
        }
        self.manifest.push(DepotFile::new(
            PathBuf::from(path),
            *writer.hash.finalize().as_bytes(),
            writer.position,
        ));
        Ok(())
    }
}

impl Installable for PupInstall {
    async fn next_batch(
        &mut self,
        context: &InstallContext,
    ) -> Result<Option<Vec<DepotFile>>, Error> {
        let extraction = self.extraction.clone();
        context
            .spawn_blocking(move |context| {
                let mut extraction = extraction.lock();
                if extraction.index == extraction.pup.partitions.len() {
                    return Ok(None);
                }
                extraction.next_partition(context)?;
                Ok(Some(std::mem::take(&mut extraction.manifest)))
            })
            .await
            .map_err(|error| Error::Unsupported(format!("PUP worker failed: {error}")))?
    }

    async fn finish(self, manifest: Vec<DepotFile>) -> Result<Artifact, Error> {
        if manifest.is_empty() {
            return Err(Error::malformed("PUP", "empty firmware image"));
        }
        let component = self.depot.component.clone();
        Artifact::new(
            component.id,
            DepotType::System,
            manifest,
            self.depot.label().into(),
            Some(self.depot.version.clone()),
            vec![IconHint::Builtin(DepotType::System)],
            None,
        )
    }
}
