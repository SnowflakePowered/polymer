pub(in crate::impls::vita) mod archive;

use super::VitaDirectoryDepot;
use crate::Error;
use crate::impls::sony::{TitleId, metadata::SonyMetadata, pkg::SonyPkg};
use crate::installable::{
    Depot, DepotType, EmbeddedKeys, InstallContext, InstallDepot, InstallPreview, Installable,
};
use crate::keys::KeyReader;
use crate::nand::VirtualNand;
use archive::{Archive, PackageKind};
use std::fs::File;
use std::path::Path;

pub struct VitaPkgDepot {
    source: SonyPkg,
    directory: VitaDirectoryDepot,
    preview: InstallPreview,
}

impl VitaPkgDepot {
    pub fn title_id(&self) -> &str {
        self.directory.title_id()
    }
}

impl EmbeddedKeys for VitaPkgDepot {}

impl Depot for VitaPkgDepot {
    type Context = ();

    fn open(path: &Path, _: ()) -> Result<Self, Error> {
        let mut file = File::open(path).map_err(|e| Error::io(path, e))?;
        let mut archive = Archive::read(&mut file, PackageKind::Title)?;
        let bytes = archive.metadata("sce_sys/param.sfo")?;
        let sfo = SonyMetadata::read(bytes.as_slice(), "sce_sys/param.sfo")?;
        let directory = VitaDirectoryDepot::from_sfo(path.to_owned(), &sfo)?;
        let content = sfo.get_string("CONTENT_ID").unwrap_or_default();
        if archive.content_id() != content
            || TitleId::from_content_id(content) != Some(directory.title_id())
        {
            return Err(Error::malformed(
                "Vita PKG",
                "content ID differs from param.sfo",
            ));
        }
        if directory.depot_type() != DepotType::AppContent && !archive.contains("eboot.bin") {
            return Err(Error::malformed("Vita PKG", "missing eboot.bin"));
        }
        if archive.contains("sce_pfs/files.db") != archive.contains("sce_pfs/unicv.db") {
            return Err(Error::malformed("Vita PKG", "incomplete PFS metadata"));
        }
        let icon = archive
            .metadata("sce_sys/icon0.png")
            .ok()
            .as_deref()
            .and_then(SonyPkg::preview_icon);
        let preview = InstallPreview {
            id: format!("{}:{content}", directory.install_path()),
            label: SonyMetadata::title(&sfo)
                .unwrap_or(directory.title_id())
                .to_owned(),
            depot_type: directory.depot_type(),
            icon,
        };
        Ok(Self {
            source: SonyPkg::read(path, &mut file)?,
            directory,
            preview,
        })
    }
}

impl InstallDepot for VitaPkgDepot {
    fn preview(&self) -> Option<InstallPreview> {
        Some(self.preview.clone())
    }

    fn satisfies<N: VirtualNand + ?Sized>(&self, nand: &N) -> Result<(), Error> {
        self.directory.satisfies(nand)
    }

    fn depot_type(&self) -> DepotType {
        self.directory.depot_type()
    }

    async fn install<N: VirtualNand + ?Sized>(
        self,
        nand: &N,
        keys: &dyn KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let directory = context
            .spawn_blocking(move |context| {
                let mut file = self.source.verified_file(context)?;
                let stage = tempfile::tempdir().map_err(|e| Error::io(&std::env::temp_dir(), e))?;
                Archive::read(&mut file, PackageKind::Title)?
                    .extract(stage.path(), context)
                    .map_err(|e| Error::io(&self.source.path, e))?;
                Ok::<_, Error>(self.directory.staged(stage))
            })
            .await
            .map_err(|e| Error::Unsupported(format!("Vita PKG worker failed: {e}")))??;
        directory.install(nand, keys, context).await
    }
}
