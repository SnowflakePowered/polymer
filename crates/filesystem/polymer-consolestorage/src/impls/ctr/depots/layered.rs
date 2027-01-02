use crate::{
    Error, Storage,
    impls::ctr::{CiaDepot, CtrLayout},
    installable::{ModMount, ModOverride, ModPack, ModPreparation, mods::ModHandler},
    nand::NandLayout,
    savegame::Package,
};
use polymer_patch::{Format, PatchOverlay};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};
use tempfile::TempDir;

pub(crate) struct CtrMods;

impl CtrMods {
    fn executable(path: &Path, title: &str, storage: &dyn Storage) -> Result<PatchOverlay, String> {
        let title = u64::from_str_radix(title, 16).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| {
                file.take(Format::MAX_BYTES as u64 + 1)
                    .read_to_end(&mut data)
            })
            .map_err(|e| e.to_string())?;
        let patch = Format::parse(&data).map_err(|e| e.to_string())?;
        drop(data);
        if patch.format() != Format::IPS {
            return Err("invalid executable IPS".into());
        }
        let code = CiaDepot::program(storage, title)?;
        let size = code.len() as u64;
        let view =
            PatchOverlay::from_reader(Cursor::new(code), vec![patch]).map_err(|e| e.to_string())?;
        if view.size() != size {
            return Err("executable patch must preserve size".into());
        }
        Ok(view)
    }
}

impl ModHandler for CtrMods {
    fn title(&self, path: &Path) -> Result<Option<String>, Error> {
        ModPack::nand_title::<CtrLayout>(path)
    }

    fn target(&self, package: &Package) -> Option<String> {
        CtrLayout::addon_title(package)
    }

    fn overrides(&self, name: &str) -> Option<ModOverride> {
        let other = match name {
            "code.ips" => "exefs/code.bin".to_owned(),
            "exefs/code.bin" => "code.ips".to_owned(),
            _ if name.starts_with("romfs_ext/") => format!(
                "romfs/{}",
                name.strip_prefix("romfs_ext/")?.strip_suffix(".stub")?
            ),
            _ => format!("romfs_ext/{}.stub", name.strip_prefix("romfs/")?),
        };
        Some(ModOverride::Replace(other))
    }

    fn validate(&self, manifest: &BTreeMap<String, String>) -> Result<(), Error> {
        if manifest.contains_key("code.ips") && manifest.contains_key("exefs/code.bin") {
            return Err(Error::Unsupported(
                "conflicting executable replacements".into(),
            ));
        }
        Ok(())
    }

    fn mount(&self, _: &str, root: &Arc<TempDir>, _: &BTreeSet<String>) -> Option<ModMount> {
        root.path()
            .join("code.ips")
            .is_file()
            .then_some(ModMount::Prepare(ModPreparation {
                device: CtrLayout::DEFAULT_DEVICE,
                source: "code.ips",
                target: "exefs/code.bin",
                overlay: Self::executable,
            }))
    }
}
