use std::sync::Arc;

pub mod canonical;
pub mod composition;

pub use canonical::{CanonicalNand, NandLayout};

use async_trait::async_trait;
use uuid::Uuid;

use crate::ScratchStorage;
use crate::installable::artifacts::Artifact;
use crate::installable::{DepotType, InPlaceTitle};
use crate::keys::KeyReader;
use crate::savegame::Package;
use crate::storage::manifest::{ArtifactComponent, ArtifactSummary, VolumeInfo};
use crate::storage::{ComposedLayer, VolumeStorage};
use crate::{ComposedStorage, ExternalTitleStorage, TitleMount};
use crate::{Error, MountableStorage, Permissions, SaveRepo, Storage};

/// An update or DLC for a game, and where it lives in the NAND.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleAddon {
    pub id: String,
    pub depot_type: DepotType,
    pub version: Option<String>,
    pub path: String,
}

pub enum NandCompletion {
    /// The NAND is complete as far as minimally required to run a game.
    Minimal,
    /// The NAND is complete
    Full,
    /// The NAND is verified against an mtree
    Verified,
}

#[derive(Clone, Debug)]
pub struct ModLayer {
    pub lease: Arc<tempfile::TempDir>,
    pub mount: TitleMount,
    pub hidden: std::collections::BTreeSet<String>,
}

#[async_trait]
pub trait VirtualNand: Send + Sync {
    /// Lay out an empty NAND on `storage`. The label is optional and can be
    /// set later with [`Self::set_label`].
    async fn new_empty<St: VolumeStorage + 'static>(
        storage: St,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Self, Error>
    where
        Self: Sized;

    async fn open<St: VolumeStorage + 'static>(storage: St) -> Result<Self, Error>
    where
        Self: Sized;

    fn root(&self) -> Arc<dyn VolumeStorage>;

    fn is_dirty(&self) -> Result<bool, Error> {
        self.root().is_dirty()
    }

    /// Discard uncommitted NAND contents, preserving its committed artifacts.
    fn recover(&self) -> Result<(), Error> {
        self.root().recover()
    }

    /// Construct an installation from a compatible depot without starting extraction.
    fn try_install<'a>(
        &'a self,
        _path: &std::path::Path,
        _keys: &'a dyn KeyReader,
    ) -> Result<crate::installable::Installation<'a>, Error> {
        Err(Error::Unsupported(
            "This NAND has no depot constructors".into(),
        ))
    }

    /// Compose this system NAND with its writable save repository. The returned
    /// storage is fixed for the lifetime of the emulating instance.
    async fn compose(
        &self,
        saves: Option<Arc<dyn SaveRepo>>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Arc<dyn MountableStorage>, Error> {
        self.compose_layers(saves, keys, Vec::new(), Vec::new())
            .await
    }

    async fn compose_layers(
        &self,
        saves: Option<Arc<dyn SaveRepo>>,
        keys: Arc<dyn KeyReader>,
        mounts: Vec<TitleMount>,
        mods: Vec<ModLayer>,
    ) -> Result<Arc<dyn MountableStorage>, Error>;

    /// Layer optional `keys`, the save repository and a scratch overlay of this
    /// NAND, with `scratch_directories` created in the scratch layer.
    fn compose_standard(
        &self,
        keys: Option<Arc<dyn MountableStorage>>,
        saves: Option<Arc<dyn SaveRepo>>,
        scratch_directories: &[&str],
        mounts: Vec<TitleMount>,
        mods: Vec<ModLayer>,
    ) -> Result<Arc<dyn MountableStorage>, Error> {
        let mut layers = Vec::new();
        if let Some(keys) = keys {
            layers.push(ComposedLayer::volatile("keys", keys));
        }
        if let Some(saves) = saves {
            layers.push(ComposedLayer::saves("saves", saves));
        }
        let root = self.root();
        for (n, layer) in mods.into_iter().enumerate().rev() {
            let prefix = &layer.mount.install_path;
            if prefix.is_empty()
                || prefix.split('/').any(|p| matches!(p, "" | "." | ".."))
                || self.permissions(prefix).contains(Permissions::WRITE)
            {
                return Err(Error::Unsupported(format!("invalid mod layer at {prefix}")));
            }
            let storage = ExternalTitleStorage::overlay(layer, &*root as &dyn Storage);
            layers.push(ComposedLayer::volatile(
                &format!("mod-{n}"),
                Arc::new(storage),
            ));
        }
        let mounts = mounts
            .into_iter()
            .filter(|m| !root.exists(&m.install_path))
            .collect::<Vec<_>>();
        if !mounts.is_empty() {
            let external = ExternalTitleStorage::new(mounts, &*root as &dyn Storage);
            layers.push(ComposedLayer::volatile("external", Arc::new(external)));
        }
        let scratch = ScratchStorage::new(root);
        for path in scratch_directories {
            scratch.create_dir_all(path)?;
        }
        layers.push(ComposedLayer::volatile("scratch", Arc::new(scratch)));
        Ok(Arc::new(ComposedStorage::with_layers(layers)?))
    }

    /// [`Self::compose`] with host title directories mounted read-only at their
    /// install paths. Mounts whose install path is already in this NAND are
    /// skipped, so a managed installation always wins.
    async fn compose_mounted(
        &self,
        saves: Option<Arc<dyn SaveRepo>>,
        keys: Arc<dyn KeyReader>,
        mounts: Vec<TitleMount>,
    ) -> Result<Arc<dyn MountableStorage>, Error> {
        self.compose_layers(saves, keys, mounts, Vec::new()).await
    }

    /// The consolespec platform ID this NAND was created for.
    fn platform(&self) -> &str;

    fn is_complete(&self, completion_criteria: NandCompletion) -> bool;

    /// What the guest may do with `path`, relative to the NAND root. Static
    /// layout policy, so it does not touch the storage.
    fn permissions(&self, path: &str) -> Permissions;

    async fn metadata(&self) -> Result<VolumeInfo, Error> {
        self.root().require_volumeinfo().await
    }

    /// Distinguishes this NAND from the user's others, e.g. for scoping saves.
    async fn id(&self) -> Result<Uuid, Error> {
        Ok(self.metadata().await?.id)
    }

    async fn label(&self) -> Result<Option<String>, Error> {
        Ok(self.metadata().await?.label)
    }

    async fn set_label(&self, label: Option<&str>) -> Result<(), Error> {
        self.root().set_label(label).await
    }

    /// The title a game's updates and DLC are installed under.
    fn addon_title(&self, _package: &Package) -> Option<String> {
        None
    }

    /// The updates and DLC for a game, installed here or among `mounts`.
    async fn addons(
        &self,
        package: &Package,
        mounts: &[TitleMount],
    ) -> Result<Vec<TitleAddon>, Error> {
        let Some(title) = self.addon_title(package) else {
            return Ok(Vec::new());
        };
        let addon = |kind| matches!(kind, DepotType::AppUpdate | DepotType::AppContent);
        let root = self.root();
        let installed = root.artifacts().components().await?.into_iter().filter_map(
            |(component, summary): (ArtifactComponent, ArtifactSummary)| {
                (component.title == title && addon(summary.depot_type)).then_some(TitleAddon {
                    id: summary.id,
                    depot_type: summary.depot_type,
                    version: summary.version,
                    path: component.root,
                })
            },
        );
        let mounted = mounts
            .iter()
            .filter(|mount| !root.exists(&mount.install_path))
            .filter_map(|mount| InPlaceTitle::locate(&mount.host).ok())
            .filter(|located| located.title == title && addon(located.kind))
            .map(|located| TitleAddon {
                id: located.id,
                depot_type: located.kind,
                version: None,
                path: located.install_path,
            });
        Ok(installed.chain(mounted).collect())
    }

    /// Everything installed, without reading any manifest.
    async fn artifacts(&self) -> Result<Vec<ArtifactSummary>, Error> {
        self.root().artifacts().summaries().await
    }

    /// Add the artifact to the nand manifest.
    async fn record(&self, artifact: &Artifact) -> Result<(), Error> {
        self.root()
            .artifacts()
            .record(artifact, &crate::installable::InstallContext::default())
            .await
    }

    /// Uninstall the provided artifacts. The list of artifacts must uninstall cleanly,
    /// if there are forward dependencies, the uninstall will fail with an error.
    async fn uninstall(&self, ids: &[&str]) -> Result<(), Error> {
        self.root().artifacts().uninstall(ids).await
    }
}

macro_rules! nand_depots {
    ($($depot:ty),+ $(,)?) => {
        fn try_install<'a>(
            nand: &'a dyn crate::nand::VirtualNand,
            path: &std::path::Path,
            keys: &'a dyn crate::keys::KeyReader,
        ) -> Result<crate::installable::Installation<'a>, crate::Error> {
            use crate::installable::Depot;
            let mut errors = Vec::new();
            $(
                match <$depot>::open(path, ()) {
                    Ok(depot) => {
                        return crate::installable::Installation::new(depot, path, nand, keys);
                    }
                    Err(error) => errors.push(error.to_string()),
                }
            )+
            Err(crate::Error::Unsupported(format!("No compatible depot: {}", errors.join("; "))))
        }
    };
}
pub(crate) use nand_depots;
