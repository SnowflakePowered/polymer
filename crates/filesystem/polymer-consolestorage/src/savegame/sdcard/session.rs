use super::CardImage;
use crate::{EntryKind, SaveRepo, nand::ModLayer};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

#[derive(serde::Serialize, serde::Deserialize)]
struct Snapshot {
    files: BTreeMap<String, u32>,
    lower: BTreeSet<String>,
    deleted: BTreeSet<String>,
}

pub struct CardSession {
    repo: Arc<dyn SaveRepo>,
    pub tree: Arc<TempDir>,
    pub capacity: u64,
    pub(super) state: PathBuf,
    lower: BTreeSet<String>,
    deleted: BTreeSet<String>,
    _lease: File,
    pub(super) image: Arc<parking_lot::Mutex<super::storage::SessionImage>>,
}

impl CardSession {
    pub fn prepare(
        repo: Arc<dyn SaveRepo>,
        state: PathBuf,
        layers: &[ModLayer],
    ) -> io::Result<Self> {
        if let Some(parent) = state.parent() {
            fs::create_dir_all(parent)?;
        }
        let lease = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(state.with_extension("session.lock"))?;
        lease.try_lock().map_err(io::Error::other)?;
        fs::create_dir_all(&state)?;

        let mut card = Self {
            repo,
            tree: Arc::new(tempfile::tempdir_in(&state)?),
            state,
            capacity: 2 << 30,
            lower: BTreeSet::new(),
            deleted: BTreeSet::new(),
            _lease: lease,
            image: Default::default(),
        };
        card.recover()?;
        if card.repo.exists("card/deleted.json") {
            card.deleted = serde_json::from_reader(
                card.repo
                    .open_read("card/deleted.json")
                    .map_err(io::Error::other)?,
            )?;
        }
        for layer in layers {
            card.overlay(layer)?;
        }
        card.restore()?;
        let bytes = walkdir::WalkDir::new(card.tree.path())
            .into_iter()
            .try_fold(0u64, |sum, entry| -> io::Result<u64> {
                Ok(sum + entry?.metadata()?.len().div_ceil(32768) * 32768)
            })?;
        card.capacity = card.capacity.max((bytes + (128 << 20)).next_power_of_two());
        if card.capacity > CardImage::MAX {
            return Err(io::Error::other("card too large"));
        }
        Ok(card)
    }

    fn overlay(&mut self, layer: &ModLayer) -> io::Result<()> {
        let root = &layer.mount.host;
        let prefix = &layer.mount.install_path;
        for hidden in &layer.hidden {
            let name = Path::new(prefix)
                .join(hidden)
                .to_string_lossy()
                .replace('\\', "/");
            if self.lower.remove(&name) {
                fs::remove_file(self.tree.path().join(name))?;
            }
        }
        for entry in walkdir::WalkDir::new(root).min_depth(1) {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let path = Path::new(prefix).join(entry.path().strip_prefix(root).unwrap());
            let name = path.to_string_lossy().replace('\\', "/");
            if !entry.file_type().is_file() || name.split('/').any(|n| !CardImage::valid(n)) {
                return Err(io::Error::other("invalid SD layer path"));
            }
            if self.deleted.contains(&name) {
                continue;
            }
            let dest = self.tree.path().join(&name);
            if !self.lower.insert(name) {
                fs::remove_file(&dest)?;
            }
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::hard_link(entry.path(), &dest)
                .or_else(|_| fs::copy(entry.path(), &dest).map(drop))?;
        }
        Ok(())
    }

    fn restore(&self) -> io::Result<()> {
        if !self.repo.exists("card/files") {
            return Ok(());
        }
        for entry in self
            .repo
            .read_dir("card/files", true)
            .map_err(io::Error::other)?
        {
            if entry.metadata.kind != EntryKind::File {
                continue;
            }
            let name = entry
                .path
                .strip_prefix("card/files/")
                .ok_or_else(|| io::Error::other("unexpected card path"))?;
            if name.split('/').any(|n| !CardImage::valid(n)) {
                return Err(io::Error::other("invalid SD profile path"));
            }
            let dest = self.tree.path().join(name);
            if dest.is_file() {
                fs::remove_file(&dest)?;
            }
            fs::create_dir_all(dest.parent().unwrap())?;
            io::copy(
                &mut self.repo.open_read(&entry.path).map_err(io::Error::other)?,
                &mut File::create_new(dest)?,
            )?;
        }
        Ok(())
    }

    pub fn mount(&self) -> io::Result<super::RawImage> {
        let staged = tempfile::tempdir_in(&self.state)?;
        let files = CardImage::build(self.tree.path(), staged.path(), self.capacity)?;
        let snapshot = File::create_new(staged.path().join("snapshot"))?;
        let mut writer = io::BufWriter::new(snapshot);
        serde_json::to_writer(
            &mut writer,
            &Snapshot {
                files,
                lower: self.lower.clone(),
                deleted: self.deleted.clone(),
            },
        )?;
        let snapshot = writer.into_inner().map_err(|e| e.into_error())?;
        snapshot.sync_all()?;
        drop(snapshot);
        let pending = self.state.join("dirty");
        fs::rename(staged.path(), &pending)?;
        super::RawImage::open(&pending)
    }

    pub fn recover(&self) -> io::Result<()> {
        let pending = self.state.join("dirty");
        if !pending.try_exists()? {
            return Ok(());
        }
        let mut snapshot: Snapshot =
            serde_json::from_reader(io::BufReader::new(File::open(pending.join("snapshot"))?))?;
        let mut deleted = snapshot.deleted.clone();
        let changes = CardImage::replay(&pending, &mut snapshot.files)?;
        for entry in walkdir::WalkDir::new(changes.path()).min_depth(1) {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry
                .path()
                .strip_prefix(changes.path())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            deleted.remove(&name);
            self.save(&name, File::open(entry.path())?)?;
        }
        for name in snapshot.files.keys() {
            let target = format!("card/files/{name}");
            if self.repo.exists(&target) {
                self.repo.remove(&target).map_err(io::Error::other)?;
            }
            if snapshot.lower.contains(name) {
                deleted.insert(name.clone());
            }
        }
        if deleted != snapshot.deleted {
            if deleted.is_empty() {
                if self.repo.exists("card/deleted.json") {
                    self.repo
                        .remove("card/deleted.json")
                        .map_err(io::Error::other)?;
                }
            } else {
                let file = self
                    .repo
                    .create("card/deleted.json")
                    .map_err(io::Error::other)?;
                file.write_all_at(0, &serde_json::to_vec(&deleted)?)
                    .map_err(io::Error::other)?;
                file.sync().map_err(io::Error::other)?;
            }
        }
        let completed = tempfile::tempdir_in(&self.state)?;
        fs::rename(pending, completed.path().join("committed"))
    }

    fn save(&self, name: &str, mut source: File) -> io::Result<()> {
        let target = format!("card/files/{name}");
        let file = self.repo.create(&target).map_err(io::Error::other)?;
        let mut buffer = vec![0; 128 * 1024];
        let mut offset = 0;
        loop {
            let size = source.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            file.write_all_at(offset, &buffer[..size])
                .map_err(io::Error::other)?;
            offset += size as u64;
        }
        file.sync().map_err(io::Error::other)?;
        Ok(())
    }
}
