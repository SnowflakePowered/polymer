use super::raw::{Layout, RawImage};
use fatfs::{FileSystem, FsOptions};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, Read, Seek},
    path::Path,
};

pub struct CardImage;

impl CardImage {
    pub const MAX: u64 = 16 << 30;
    pub(super) fn build(tree: &Path, dir: &Path, size: u64) -> io::Result<BTreeMap<String, u32>> {
        let mut files = BTreeMap::new();
        let mut image = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(dir.join("sd.raw"))?;
        image.set_len(size)?;
        image.rewind()?;
        fatfs::format_volume(
            &mut image,
            fatfs::FormatVolumeOptions::new().bytes_per_cluster(16384),
        )?;
        image.rewind()?;
        let current = std::rc::Rc::new(std::cell::Cell::new((0u32, 0u64)));
        let mut image = Layout::new(image, current.clone());
        {
            let fs = FileSystem::new(&mut image, FsOptions::new())?;
            let mut id = 0u32;
            for entry in walkdir::WalkDir::new(tree).sort_by_file_name().min_depth(1) {
                let entry = entry?;
                let path = entry
                    .path()
                    .strip_prefix(tree)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if entry.file_type().is_dir() {
                    fs.root_dir().create_dir(&path)?;
                } else if entry.file_type().is_file() {
                    let file = fs.root_dir().create_file(&path)?;
                    let target = dir.join(id.to_string());
                    std::fs::hard_link(entry.path(), &target)
                        .or_else(|_| std::fs::copy(entry.path(), &target).map(drop))?;
                    current.set((id, 0));
                    let len = entry.metadata()?.len();
                    Layout::allocate(file, len)?;
                    if current.get().1 != len {
                        return Err(io::Error::other("incomplete SD mapping"));
                    }
                    files.insert(path, id);
                    id += 1;
                } else {
                    return Err(io::Error::other("invalid card entry"));
                }
            }
            fs.unmount()?;
        }
        image.finish(dir)?;
        Ok(files)
    }

    pub fn unpack(image: File) -> io::Result<tempfile::TempDir> {
        Self::decode(image, None)
    }
    pub(super) fn replay(
        root: &Path,
        files: &mut BTreeMap<String, u32>,
    ) -> io::Result<tempfile::TempDir> {
        Self::decode(RawImage::open(root)?, Some((root, files)))
    }
    fn decode(
        mut image: impl Read + Seek + io::Write,
        mut baseline: Option<(&Path, &mut BTreeMap<String, u32>)>,
    ) -> io::Result<tempfile::TempDir> {
        let mut budget = image.seek(io::SeekFrom::End(0))?;
        if !(1024 * 1024..=Self::MAX).contains(&budget) {
            return Err(io::Error::other("unsupported card size"));
        }
        image.rewind()?;
        let fs = FileSystem::new(image, FsOptions::new())?;
        let tree = tempfile::tempdir()?;
        let mut pending = vec![String::new()];
        let mut seen = HashSet::new();
        while let Some(prefix) = pending.pop() {
            let root = fs.root_dir();
            let dir = if prefix.is_empty() {
                root
            } else {
                root.open_dir(&prefix)?
            };
            for (index, entry) in dir.iter().enumerate() {
                if index >= 50002 {
                    return Err(io::Error::other("too many directory entries"));
                }
                let entry = entry?;
                let name = entry.file_name();
                if matches!(name.as_str(), "." | "..") {
                    continue;
                }
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                if !Self::valid(&name)
                    || path.len() > 768
                    || !seen.insert(path.to_lowercase())
                    || seen.len() > 50000
                {
                    return Err(io::Error::other("unsafe or duplicate FAT entry"));
                }
                let dest = tree.path().join(&path);
                if entry.is_dir() {
                    std::fs::create_dir(dest)?;
                    pending.push(path);
                } else {
                    budget = budget
                        .checked_sub(entry.len())
                        .ok_or_else(|| io::Error::other("invalid FAT file sizes"))?;
                    if let Some((dir, files)) = baseline.as_mut()
                        && let Some(id) = files.remove(&path)
                        && Self::unchanged(
                            dir.join(id.to_string()).as_path(),
                            entry.to_file(),
                            entry.len(),
                        )?
                    {
                        continue;
                    }
                    let mut output = File::create_new(dest)?;
                    if io::copy(&mut entry.to_file().take(entry.len()), &mut output)? != entry.len()
                    {
                        return Err(io::Error::other("short FAT file"));
                    }
                }
            }
        }
        Ok(tree)
    }

    fn unchanged(original: &Path, mut current: impl Read, len: u64) -> io::Result<bool> {
        let mut source = File::open(original)?;
        if source.metadata()?.len() != len {
            return Ok(false);
        }
        let mut before = vec![0; 65536];
        let mut after = vec![0; 65536];
        let mut remaining = len;
        while remaining != 0 {
            let size = remaining.min(before.len() as u64) as usize;
            source.read_exact(&mut before[..size])?;
            current.read_exact(&mut after[..size])?;
            if before[..size] != after[..size] {
                return Ok(false);
            }
            remaining -= size as u64;
        }
        Ok(true)
    }

    pub(super) fn valid(name: &str) -> bool {
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        !name.is_empty()
            && !name.contains(['/', '\\', ':', '\0'])
            && !name.ends_with(['.', ' '])
            && !matches!(stem.as_str(), "CON" | "AUX" | "NUL" | "PRN")
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit())
    }
}
