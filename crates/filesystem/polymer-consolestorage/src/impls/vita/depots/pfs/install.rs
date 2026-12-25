use super::VitaPfs;
use crate::installable::artifacts::Artifact;
use crate::installable::{DepotFile, InstallContext, InstallPhase, Installable, StorageWriter};
use crate::{Error, Storage};
use parking_lot::Mutex;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) struct PfsInstall<F> {
    extraction: Arc<Mutex<PfsExtraction>>,
    finish: F,
}

struct PfsExtraction {
    pfs: VitaPfs,
    index: usize,
    base: String,
    storage: Arc<dyn Storage>,
}

impl<F> PfsInstall<F> {
    pub fn new(
        pfs: VitaPfs,
        base: String,
        storage: Arc<dyn Storage>,
        context: &InstallContext,
        finish: F,
    ) -> Self {
        context.phase(
            InstallPhase::Installing,
            pfs.files().map(|file| file.size).sum(),
        );
        Self {
            extraction: Arc::new(Mutex::new(PfsExtraction {
                pfs,
                index: 0,
                base,
                storage,
            })),
            finish,
        }
    }
}

impl PfsExtraction {
    fn next(&mut self, context: &InstallContext) -> Result<Option<DepotFile>, Error> {
        if self.index == 0 {
            for directory in self.pfs.directories() {
                self.storage
                    .create_dir_all(&format!("{}/{directory}", self.base))?;
            }
        }
        let Some(file) = self.pfs.files().nth(self.index) else {
            return Ok(None);
        };
        self.index += 1;
        let path = format!("{}/{}", self.base, file.path);
        let installed = self.write(path, |writer| self.pfs.decrypt(file, writer))?;
        context.advance(file.size);
        Ok(Some(installed))
    }

    fn write(
        &self,
        path: String,
        fill: impl FnOnce(&mut StorageWriter) -> io::Result<()>,
    ) -> Result<DepotFile, Error> {
        if let Some((parent, _)) = path.rsplit_once('/') {
            self.storage.create_dir_all(parent)?;
        }
        let mut writer = StorageWriter {
            file: self.storage.create(&path)?,
            position: 0,
            hash: blake3::Hasher::new(),
        };
        fill(&mut writer)
            .and_then(|_| writer.flush())
            .map_err(|error| Error::io(&PathBuf::from(&path), error))?;
        Ok(DepotFile::new(
            PathBuf::from(path),
            *writer.hash.finalize().as_bytes(),
            writer.position,
        ))
    }
}

impl<F: FnOnce(Vec<DepotFile>) -> Result<Artifact, Error>> Installable for PfsInstall<F> {
    async fn next_batch(
        &mut self,
        context: &InstallContext,
    ) -> Result<Option<Vec<DepotFile>>, Error> {
        let extraction = self.extraction.clone();
        context
            .spawn_blocking(move |context| {
                extraction
                    .lock()
                    .next(context)
                    .map(|file| file.map(|file| vec![file]))
            })
            .await
            .map_err(|error| Error::Unsupported(format!("PFS worker failed: {error}")))?
    }

    async fn finish(self, manifest: Vec<DepotFile>) -> Result<Artifact, Error> {
        (self.finish)(manifest)
    }
}
