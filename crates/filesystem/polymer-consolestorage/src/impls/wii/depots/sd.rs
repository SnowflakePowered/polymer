use crate::installable::mods::ModHandler;
use std::path::Path;
use tempfile::TempDir;

pub(crate) struct SdPack;

impl ModHandler for SdPack {
    fn entrypoint(&self, path: &Path) -> Option<String> {
        for (root, depth) in [(path.to_owned(), 1), (path.join("apps"), 2)] {
            if !root.is_dir() {
                continue;
            }
            let mut launchers = walkdir::WalkDir::new(root)
                .min_depth(1)
                .max_depth(depth)
                .into_iter()
                .flatten()
                .filter(|e| {
                    e.file_type().is_file()
                        && matches!(e.file_name().to_str(), Some("boot.dol" | "boot.elf"))
                })
                .filter_map(|e| {
                    e.path()
                        .strip_prefix(path)
                        .ok()
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                })
                .collect::<Vec<_>>();
            launchers.sort();
            if let Some(name) = launchers.into_iter().next() {
                return Some(name);
            }
        }
        None
    }

    fn unpack(&self, path: &Path) -> std::io::Result<Option<TempDir>> {
        if !path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("sd.raw"))
        {
            return Ok(None);
        }
        crate::savegame::sdcard::CardImage::unpack(std::fs::File::open(path)?).map(Some)
    }
}
