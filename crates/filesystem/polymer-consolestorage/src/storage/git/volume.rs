use super::*;

#[derive(Clone, Copy)]
pub(super) enum OverlayEntry {
    File,
    Directory,
    Deleted,
}

#[derive(Default)]
pub(super) struct PendingMetadata {
    pub(super) volume: Option<VolumeInfo>,
    pub(super) artifacts: BTreeMap<String, Option<ArtifactRecord>>,
    pub(super) save_tips: BTreeMap<u64, Option<gix::ObjectId>>,
}

#[derive(Default)]
pub(super) struct WorkingState {
    pub(super) entries: BTreeMap<String, OverlayEntry>,
    pub(super) metadata: PendingMetadata,
}

impl PendingMetadata {
    pub(super) fn is_empty(&self) -> bool {
        self.volume.is_none() && self.artifacts.is_empty() && self.save_tips.is_empty()
    }
}

impl WorkingState {
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.metadata.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PathActivity {
    pub(super) writing: usize,
    pub(super) generation: u64,
}

impl PathActivity {
    pub(crate) fn settled(self) -> bool {
        self.writing == 0
    }
}

pub(super) struct GitVolumeInner {
    pub(super) platform: PlatformRepository,
    pub(super) kind: StorageKind,
    pub(super) id: Uuid,
    pub(super) working: RwLock<WorkingState>,
    pub(super) checkout: DirectoryStorage,
    pub(super) index_path: PathBuf,
    nand_dirty: Mutex<bool>,
    pub(super) cache_ready: Mutex<bool>,
    pub(super) changes: Arc<Notify>,
    pub(super) activity: Mutex<BTreeMap<String, PathActivity>>,
    pub(super) passes: std::sync::atomic::AtomicUsize,
}

pub(crate) struct WritePass(Arc<GitVolumeInner>);

impl Drop for WritePass {
    fn drop(&mut self) {
        self.0
            .passes
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        self.0.changes.notify_one();
    }
}

impl GitVolumeInner {
    pub(super) fn set_nand_dirty(&self, dirty: bool) -> Result<(), Error> {
        if self.kind != StorageKind::Nand {
            return Ok(());
        }
        let mut recorded = self.nand_dirty.lock();
        if *recorded == dirty {
            return Ok(());
        }
        let path = self.platform.nand_dirty_marker(self.id);
        if dirty {
            if let Err(error) = fs::File::create_new(&path)
                && error.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(Error::io(&path, error));
            }
        } else if let Err(error) = fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Error::io(&path, error));
        }
        *recorded = dirty;
        Ok(())
    }

    pub(super) fn touch(&self, path: &str) -> Result<(), Error> {
        self.activity
            .lock()
            .entry(path.to_owned())
            .or_default()
            .generation += 1;
        self.set_nand_dirty(true)
    }

    pub(super) fn activity(&self, root: &str) -> PathActivity {
        PendingScope::Within(root)
            .entries(&self.activity.lock())
            .fold(
                PathActivity {
                    writing: self.passes.load(std::sync::atomic::Ordering::SeqCst),
                    generation: 0,
                },
                |total, (_, activity)| PathActivity {
                    writing: total.writing + activity.writing,
                    generation: total.generation + activity.generation,
                },
            )
    }
}

#[derive(Clone)]
pub struct GitVolumeStorage {
    pub(super) inner: Arc<GitVolumeInner>,
    pub(super) artifacts: GitArtifactRegistry,
    pub(super) owner: Option<String>,
    pub(super) battery_profile: Option<String>,
}

impl fmt::Debug for GitVolumeStorage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GitVolumeStorage")
            .field("platform", &self.inner.platform.platform())
            .field("kind", &self.inner.kind)
            .field("id", &self.inner.id)
            .finish_non_exhaustive()
    }
}

impl GitVolumeStorage {
    pub(super) fn new(platform: PlatformRepository, kind: StorageKind, id: Uuid) -> Self {
        static VOLUMES: std::sync::OnceLock<
            dashmap::DashMap<(PathBuf, StorageKind, Uuid), std::sync::Weak<GitVolumeInner>>,
        > = std::sync::OnceLock::new();
        let key = (platform.git_dir().to_owned(), kind, id);
        let mut entry = VOLUMES
            .get_or_init(dashmap::DashMap::new)
            .entry(key)
            .or_default();
        let inner = entry.upgrade().unwrap_or_else(|| {
            let checkout_root = platform.checkout_path(kind, id);
            let index_path = platform.repository().git_dir().join("index");
            let dirty = kind == StorageKind::Nand && platform.nand_dirty_marker(id).is_file();
            let inner = Arc::new(GitVolumeInner {
                platform,
                kind,
                id,
                working: RwLock::new(WorkingState::default()),
                checkout: DirectoryStorage::unmanaged(checkout_root),
                index_path,
                nand_dirty: Mutex::new(dirty),
                cache_ready: Mutex::new(false),
                changes: Arc::new(Notify::new()),
                activity: Mutex::new(BTreeMap::new()),
                passes: std::sync::atomic::AtomicUsize::new(0),
            });
            *entry = Arc::downgrade(&inner);
            inner
        });
        drop(entry);
        Self {
            artifacts: GitArtifactRegistry(inner.clone()),
            owner: None,
            battery_profile: None,
            inner,
        }
    }

    pub fn with_owner(mut self, key: &str) -> Self {
        self.owner = Some(key.to_owned());
        self
    }

    pub fn with_battery_profile(mut self, profile: Option<&str>) -> Self {
        self.battery_profile = profile.map(str::to_owned);
        self
    }

    pub fn id(&self) -> Uuid {
        self.inner.id
    }

    pub fn kind(&self) -> StorageKind {
        self.inner.kind
    }

    pub fn platform_repository(&self) -> &PlatformRepository {
        &self.inner.platform
    }

    pub fn checkout_path(&self) -> &Path {
        self.inner.checkout.root()
    }

    pub fn artifact_summary(&self, id: &str) -> Result<Option<ArtifactSummary>, Error> {
        self.recover_components()?;
        let repo = self.inner.platform.repository().to_thread_local();
        let reference = self.ref_name();
        ArtifactRepository::new(&repo, &reference)
            .get(id)?
            .map(|tree| tree.summary())
            .transpose()
    }

    pub fn index_path(&self) -> &Path {
        &self.inner.index_path
    }

    pub fn needs_recovery(&self) -> bool {
        !self.inner.working.read().is_empty()
            || *self.inner.nand_dirty.lock()
            || !self.checkout_path().is_dir()
            || !self.index_path().is_file()
    }

    pub(crate) fn ref_name(&self) -> String {
        self.inner.kind.ref_name(self.inner.id)
    }
}

impl GitVolumeStorage {
    pub(super) fn read_value(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        let repo = self.inner.platform.repository().to_thread_local();
        let tree = Self::root_tree(&repo, GitOps::tip(&repo, &self.ref_name())?)?;
        Self::tree_value(&tree, path)
    }

    fn tree_value(tree: &gix::Tree<'_>, path: &str) -> Result<Option<Vec<u8>>, Error> {
        GitOps::read_blob(tree, path, "read metadata value")
    }

    pub(crate) fn hold_writes(&self) -> WritePass {
        self.inner
            .passes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        WritePass(self.inner.clone())
    }

    pub(crate) fn activity(&self, root: &str) -> PathActivity {
        self.inner.activity(root)
    }

    pub(crate) fn pending_within(&self, root: &str) -> Vec<crate::ChangedEntry> {
        PendingScope::Within(root)
            .entries(&self.inner.working.read().entries)
            .map(|(path, entry)| crate::ChangedEntry {
                path: path.clone(),
                kind: match entry {
                    OverlayEntry::File => crate::ChangeKind::File,
                    OverlayEntry::Directory => crate::ChangeKind::Directory,
                    OverlayEntry::Deleted => crate::ChangeKind::Removed,
                },
            })
            .collect()
    }

    pub(crate) fn set_save_tip(&self, depot: u64, tip: Option<gix::ObjectId>) {
        self.inner
            .working
            .write()
            .metadata
            .save_tips
            .insert(depot, tip);
    }

    pub(super) fn volume_info_sync(&self) -> Result<Option<VolumeInfo>, Error> {
        let repo = self.inner.platform.repository().to_thread_local();
        let tree = Self::root_tree(&repo, GitOps::tip(&repo, &self.ref_name())?)?;
        let Some(id) = Self::tree_value(&tree, "meta/volume/id")? else {
            return Ok(None);
        };
        let text = |value: Option<Vec<u8>>, name: &str| -> Result<String, Error> {
            String::from_utf8(value.ok_or_else(|| {
                Error::HistoryConflict(format!("volume metadata has no `{name}`"))
            })?)
            .map_err(|error| Error::git("decode volume metadata", error))
        };
        let id = text(Some(id), "id")?
            .parse::<Uuid>()
            .map_err(|error| Error::git("parse volume id", error))?;
        let platform = text(Self::tree_value(&tree, "meta/volume/platform")?, "platform")?;
        let created = text(Self::tree_value(&tree, "meta/volume/created")?, "created")?
            .parse::<i64>()
            .map_err(|error| Error::git("parse volume creation time", error))?;
        let label = Self::tree_value(&tree, "meta/volume/label")?
            .map(String::from_utf8)
            .transpose()
            .map_err(|error| Error::git("decode volume label", error))?;
        let kind = text(Self::tree_value(&tree, "meta/volume/kind")?, "kind")?;
        if id != self.inner.id
            || platform != self.inner.platform.platform()
            || kind != self.inner.kind.metadata_name()
        {
            return Err(Error::HistoryConflict(format!(
                "volume metadata does not match {} {} {}",
                self.inner.platform.platform(),
                self.inner.kind.metadata_name(),
                self.inner.id
            )));
        }
        Ok(Some(VolumeInfo {
            id,
            platform,
            label,
            owner: Self::tree_value(&tree, "meta/volume/owner")?
                .map(String::from_utf8)
                .transpose()
                .map_err(|e| Error::git("read variant owner", e))?,
            battery_profile: Self::tree_value(&tree, "meta/volume/battery-profile")?
                .map(String::from_utf8)
                .transpose()
                .map_err(|error| Error::git("decode battery profile", error))?,
            created: Timestamp::from_second(created)?,
        }))
    }
}
