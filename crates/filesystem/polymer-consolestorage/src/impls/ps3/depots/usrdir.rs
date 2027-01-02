use crate::{
    Error,
    impls::ps3::TitleId,
    installable::{ModMount, ModOverride, mods::ModHandler},
    savegame::Package,
};
use std::{collections::BTreeSet, path::Path, sync::Arc};
use tempfile::TempDir;

pub(crate) struct UsrDir;

impl ModHandler for UsrDir {
    fn title(&self, path: &Path) -> Result<Option<String>, Error> {
        Ok(path
            .ancestors()
            .take(5)
            .filter_map(|p| p.file_name()?.to_str())
            .map(str::to_ascii_uppercase)
            .find(|code| TitleId::parse(code).is_some()))
    }

    fn target(&self, package: &Package) -> Option<String> {
        TitleId::code(package)
    }

    fn overrides(&self, name: &str) -> Option<ModOverride> {
        name.strip_suffix(".stub")
            .map(|path| ModOverride::Hide(path.to_owned()))
    }

    fn mount(
        &self,
        title: &str,
        root: &Arc<TempDir>,
        hidden: &BTreeSet<String>,
    ) -> Option<ModMount> {
        Some(ModMount::Layer {
            device: "hdd",
            prefix: Some("PS3_GAME"),
            layer: crate::nand::ModLayer {
                lease: root.clone(),
                mount: crate::TitleMount {
                    host: root.path().join("USRDIR"),
                    install_path: format!("dev_hdd0/game/{title}/USRDIR"),
                },
                hidden: hidden
                    .iter()
                    .filter_map(|s| s.strip_prefix("USRDIR/").map(str::to_owned))
                    .collect(),
            },
        })
    }
}
