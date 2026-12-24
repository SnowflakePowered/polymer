mod install;
mod reader;
mod sce;

use super::super::VitaNand;
use super::super::composer::VitaComposer;
use crate::installable::{Depot, DepotType, InstallContext, Installable};
use crate::nand::VirtualNand;
use crate::{ArtifactComponent, Error};
use std::path::{Path, PathBuf};

/// Vita system software, its font package, or its preinstalled content, as a PUP.
#[derive(Clone)]
pub struct VitaPupDepot {
    path: PathBuf,
    version: String,
    partitions: Vec<&'static str>,
}

impl VitaPupDepot {
    pub fn version(&self) -> &str {
        &self.version
    }

    fn component(&self) -> ArtifactComponent {
        VitaComposer::system(&self.partitions)
    }

    fn label(&self) -> &'static str {
        match self.component().root.as_str() {
            "vs0" => "PlayStation Vita system software",
            "sa0" => "PlayStation Vita font package",
            _ => "PlayStation Vita preinstalled content",
        }
    }
}

impl Depot for VitaPupDepot {
    fn open(path: &Path) -> Result<Self, Error> {
        let pup = reader::Pup::open(path).map_err(|e| Error::io(path, e))?;
        Ok(Self {
            path: path.to_owned(),
            version: pup.version,
            partitions: pup.partitions.iter().map(|partition| partition.name).collect(),
        })
    }

    fn satisfies<N: VirtualNand + ?Sized>(&self, nand: &N) -> Result<(), Error> {
        if !(nand.platform() == VitaNand::PLATFORM && VitaNand::has_structure(&*nand.root())) {
            return Err(Error::IncompatibleNand);
        }
        Ok(())
    }

    fn depot_type(&self) -> DepotType {
        DepotType::System
    }

    async fn install<N: VirtualNand + ?Sized>(
        self,
        _nand: &N,
        _keys: &dyn crate::keys::KeyReader,
        context: &InstallContext,
    ) -> Result<impl Installable, Error> {
        let stage = crate::installable::ComponentStage::new()?;
        let inner = install::PupInstall::new(&self, stage.storage.clone(), context).await?;
        Ok(stage.install(inner, self.component(), serde_json::Value::Null))
    }
}
