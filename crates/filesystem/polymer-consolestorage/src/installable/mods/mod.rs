mod format;
pub use format::{ModFormat, ModStack, ModStorage};
mod registry;
pub use registry::{ModDepot, ModDepots};

use crate::{
    Error, Storage,
    nand::{ModLayer, NandLayout},
    savegame::Package,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

#[derive(Debug, Clone)]
pub struct ModPack {
    pub entrypoint: Option<String>,
    pub format: String,
    pub platform: Option<String>,
    pub title: Option<String>,
    pub root: PathBuf,
}

impl ModPack {
    fn title_id(path: &Path) -> Option<String> {
        path.ancestors()
            .take(5)
            .filter_map(|p| p.file_name()?.to_str())
            .find(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
    }
    pub(crate) fn nand_title<L: NandLayout>(path: &Path) -> Result<Option<String>, Error> {
        Self::title_id(path)
            .map(|id| {
                L::addon_title(&Package::new(None, Some(id.clone())))
                    .ok_or_else(|| Error::Unsupported(format!("invalid title {id}")))
            })
            .transpose()
    }
}

pub struct ModPreparation {
    pub device: &'static str,
    pub source: &'static str,
    pub target: &'static str,
    pub overlay: fn(&Path, &str, &dyn Storage) -> Result<polymer_patch::PatchOverlay, String>,
}

pub enum ModMount {
    Prepare(ModPreparation),
    Layer {
        device: &'static str,
        prefix: Option<&'static str>,
        layer: ModLayer,
    },
}

pub enum ModOverride {
    Replace(String),
    Hide(String),
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct ModDefinition {
    pub path: String,
    pub target: serde_json::Value,
    pub settings: Vec<serde_json::Value>,
}

pub trait ModHandler: Sync {
    fn entrypoint(&self, _path: &Path) -> Option<String> {
        None
    }
    fn probe(&self, _path: &Path) -> bool {
        true
    }
    fn unpack(&self, _path: &Path) -> std::io::Result<Option<TempDir>> {
        Ok(None)
    }
    fn title(&self, _path: &Path) -> Result<Option<String>, Error> {
        Ok(None)
    }
    fn target(&self, package: &Package) -> Option<String> {
        package.serial().map(str::to_owned)
    }
    fn overrides(&self, _name: &str) -> Option<ModOverride> {
        None
    }
    fn prepare_file(
        &self,
        _name: &str,
        _data: &mut Vec<u8>,
    ) -> Result<Option<ModDefinition>, Error> {
        Ok(None)
    }
    fn matches(&self, _title: &str, _target: serde_json::Value) -> bool {
        true
    }
    fn validate(&self, _manifest: &BTreeMap<String, String>) -> Result<(), Error> {
        Ok(())
    }
    fn mount(
        &self,
        _title: &str,
        _root: &Arc<TempDir>,
        _hidden: &BTreeSet<String>,
    ) -> Option<ModMount> {
        None
    }
}

impl ModDepot {
    pub fn mount(
        &'static self,
        title: &str,
        root: &Arc<TempDir>,
        hidden: &BTreeSet<String>,
    ) -> Option<ModMount> {
        if let Some(device) = self.device.as_deref() {
            return Some(ModMount::Layer {
                device,
                prefix: None,
                layer: ModLayer {
                    lease: root.clone(),
                    mount: crate::TitleMount {
                        host: root.path().to_owned(),
                        install_path: String::new(),
                    },
                    hidden: hidden.clone(),
                },
            });
        }
        self.handler.mount(title, root, hidden)
    }
}
