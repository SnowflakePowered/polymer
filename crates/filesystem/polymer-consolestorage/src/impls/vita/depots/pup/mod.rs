mod install;
mod reader;
mod sce;

use super::super::VitaNand;
use super::super::composer::VitaComposer;
use crate::installable::{
    Depot, DepotType, EmbeddedKeys, InstallContext, InstallDepot, Installable,
};
use crate::nand::VirtualNand;
use crate::{ArtifactComponent, Error};
use std::path::{Path, PathBuf};

/// Vita system software, its font package, or its preinstalled content, as a PUP.
#[derive(Clone)]
pub struct VitaPupDepot {
    path: PathBuf,
    version: String,
    component: ArtifactComponent,
}

impl VitaPupDepot {
    pub fn version(&self) -> &str {
        &self.version
    }

    fn label(&self) -> &'static str {
        match self.component.root.as_str() {
            "vs0" => "PlayStation Vita system software",
            "sa0" => "PlayStation Vita font package",
            _ => "PlayStation Vita preinstalled content",
        }
    }
}

impl EmbeddedKeys for VitaPupDepot {}

impl Depot for VitaPupDepot {
    type Context = ();

    fn open(path: &Path, _: ()) -> Result<Self, Error> {
        let pup = reader::Pup::open(path).map_err(|e| Error::io(path, e))?;
        let partitions: Vec<_> = pup
            .partitions
            .iter()
            .map(|partition| partition.name)
            .collect();
        let component = VitaComposer::system(&partitions).ok_or_else(|| {
            Error::malformed(
                path.display().to_string(),
                "PUP mixes system software, font, and preinstall partitions",
            )
        })?;
        Ok(Self {
            path: path.to_owned(),
            version: pup.version,
            component,
        })
    }
}

impl InstallDepot for VitaPupDepot {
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
        let component = self.component.clone();
        Ok(stage.install(inner, component, serde_json::Value::Null))
    }
}
