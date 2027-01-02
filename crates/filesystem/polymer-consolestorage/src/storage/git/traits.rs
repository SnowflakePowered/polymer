use super::*;

impl Storage for GitVolumeStorage {
    fn exists(&self, path: &str) -> bool {
        self.ensure_checkout().is_ok() && self.inner.checkout.exists(path)
    }

    fn metadata(&self, path: &str) -> Result<Metadata, Error> {
        validate_storage_path(path, true)?;
        self.ensure_checkout()?;
        self.inner.checkout.metadata(path)
    }

    fn read_dir(&self, path: &str, recursive: bool) -> Result<ReadDir<'_>, Error> {
        validate_storage_path(path, true)?;
        self.ensure_checkout()?;
        self.inner.checkout.read_dir(path, recursive)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), Error> {
        validate_storage_path(path, true)?;
        self.ensure_checkout()?;
        self.inner.checkout.create_dir_all(path)?;
        if path.is_empty() {
            return Ok(());
        }
        let mut working = self.inner.working.write();
        for directory in Utf8UnixPath::new(path).ancestors() {
            if directory.as_str().is_empty() {
                continue;
            }
            working
                .entries
                .insert(directory.as_str().to_owned(), OverlayEntry::Directory);
        }
        drop(working);
        self.inner.touch(path)
    }

    fn create(&self, path: &str) -> Result<Arc<dyn StorageFile>, Error> {
        validate_storage_path(path, true)?;
        if path.is_empty() {
            return Err(Error::InvalidPath(path.to_owned()));
        }
        self.ensure_checkout()?;
        let file = self.inner.checkout.create(path)?;
        self.inner
            .working
            .write()
            .entries
            .insert(path.to_owned(), OverlayEntry::File);
        self.inner.touch(path)?;
        self.inner.changes.notify_one();
        Ok(Arc::new(GitVolumeFile {
            file,
            volume: self.inner.clone(),
            path: path.to_owned(),
        }))
    }

    fn open(&self, path: &str, write: bool) -> Result<Arc<dyn StorageFile>, Error> {
        validate_storage_path(path, true)?;
        self.ensure_checkout()?;
        let file = self.inner.checkout.open(path, write)?;
        if write {
            self.inner
                .working
                .write()
                .entries
                .insert(path.to_owned(), OverlayEntry::File);
        }
        if write {
            Ok(Arc::new(GitVolumeFile {
                file,
                volume: self.inner.clone(),
                path: path.to_owned(),
            }))
        } else {
            Ok(file)
        }
    }

    fn remove(&self, path: &str) -> Result<(), Error> {
        validate_storage_path(path, true)?;
        if path.is_empty() {
            return Err(Error::InvalidPath(path.to_owned()));
        }
        self.ensure_checkout()?;
        self.inner.checkout.remove(path)?;
        self.inner
            .working
            .write()
            .entries
            .insert(path.to_owned(), OverlayEntry::Deleted);
        self.inner.touch(path)?;
        self.inner.changes.notify_one();
        Ok(())
    }

    fn watch(&self) -> Result<Option<Box<dyn ChangeSignal>>, Error> {
        self.ensure_checkout()?;
        Ok(Some(Box::new(self.inner.changes.clone())))
    }

    fn install_bytes(&self, bytes: &[u8], dest: &str) -> Result<InstallResult, Error> {
        validate_storage_path(dest, true)?;
        self.ensure_checkout()?;
        let result = self.inner.checkout.install_bytes(bytes, dest)?;
        self.inner
            .working
            .write()
            .entries
            .insert(dest.to_owned(), OverlayEntry::File);
        self.inner.touch(dest)?;
        self.inner.changes.notify_one();
        Ok(result)
    }

    fn install_file<'a>(
        &'a self,
        source: Box<dyn AsyncRead + Send + Unpin>,
        dest: &str,
    ) -> BoxFuture<'a, Result<InstallResult, Error>> {
        let dest = dest.to_owned();
        Box::pin(async move {
            validate_storage_path(&dest, true)?;
            self.ensure_checkout()?;
            let result = self.inner.checkout.install_file(source, &dest).await?;
            self.inner
                .working
                .write()
                .entries
                .insert(dest.clone(), OverlayEntry::File);
            self.inner.touch(&dest)?;
            self.inner.changes.notify_one();
            Ok(result)
        })
    }
}

impl MountableStorage for GitVolumeStorage {
    fn rename(&self, from: &str, to: &str) -> Result<(), Error> {
        validate_storage_path(from, true)?;
        validate_storage_path(to, true)?;
        self.ensure_checkout()?;
        let metadata = self.metadata(from)?;
        let descendants = if metadata.kind == EntryKind::Directory {
            self.inner
                .checkout
                .read_dir(from, true)?
                .map(|entry| (entry.path, entry.metadata.kind))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        self.inner.checkout.rename(from, to)?;
        let mut working = self.inner.working.write();
        working
            .entries
            .insert(from.to_owned(), OverlayEntry::Deleted);
        if metadata.kind == EntryKind::File {
            working.entries.insert(to.to_owned(), OverlayEntry::File);
        } else {
            working
                .entries
                .insert(to.to_owned(), OverlayEntry::Directory);
            for (path, kind) in descendants {
                let target = Utf8UnixPath::new(to)
                    .join(
                        Utf8UnixPath::new(&path)
                            .strip_prefix(from)
                            .expect("descendant begins with its requested root"),
                    )
                    .into_string();
                working.entries.insert(path, OverlayEntry::Deleted);
                working.entries.insert(
                    target,
                    match kind {
                        EntryKind::Directory => OverlayEntry::Directory,
                        EntryKind::File => OverlayEntry::File,
                    },
                );
            }
        }
        drop(working);
        self.inner.touch(from)?;
        self.inner.touch(to)?;
        self.inner.changes.notify_one();
        Ok(())
    }

    fn truncate(&self, path: &str, len: u64) -> Result<(), Error> {
        self.open(path, true)?.set_len(len)
    }

    fn sync(&self, path: &str) -> Result<(), Error> {
        self.open(path, true)?.sync()
    }

    fn finish(&self, _path: &str) -> Result<(), Error> {
        // Commits and explicit recovery define the persistent state. Unmounting
        // must leave uncommitted NAND changes available for inspection.
        Ok(())
    }
}

pub(super) struct GitVolumeFile {
    file: Arc<dyn StorageFile>,
    volume: Arc<GitVolumeInner>,
    path: String,
}

struct WriteCall<'a>(&'a GitVolumeFile);

impl<'a> WriteCall<'a> {
    fn begin(file: &'a GitVolumeFile) -> Result<Self, Error> {
        let mut working = file.volume.working.write();
        file.volume.set_nand_dirty(true)?;
        working
            .entries
            .entry(file.path.clone())
            .or_insert(OverlayEntry::File);
        file.volume
            .activity
            .lock()
            .entry(file.path.clone())
            .or_default()
            .writing += 1;
        drop(working);
        Ok(Self(file))
    }
}

impl Drop for WriteCall<'_> {
    fn drop(&mut self) {
        if let Some(activity) = self.0.volume.activity.lock().get_mut(&self.0.path) {
            activity.writing -= 1;
            activity.generation += 1;
        }
        self.0.volume.changes.notify_one();
    }
}

impl StorageFile for GitVolumeFile {
    fn metadata(&self) -> Result<Metadata, Error> {
        self.file.metadata()
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, Error> {
        self.file.read_at(offset, buffer)
    }

    fn write_at(&self, offset: u64, buffer: &[u8]) -> Result<usize, Error> {
        let _call = WriteCall::begin(self)?;
        self.file.write_at(offset, buffer)
    }

    fn set_len(&self, len: u64) -> Result<(), Error> {
        let _call = WriteCall::begin(self)?;
        self.file.set_len(len)
    }

    fn flush(&self) -> Result<(), Error> {
        self.file.flush()?;
        self.volume.changes.notify_one();
        Ok(())
    }

    fn sync(&self) -> Result<(), Error> {
        self.file.sync()?;
        self.volume.changes.notify_one();
        Ok(())
    }
}

impl VolumeStorage for GitVolumeStorage {
    fn is_dirty(&self) -> Result<bool, Error> {
        let _guard = self.inner.platform.0.operation.lock();
        let repo = self.inner.platform.repository().to_thread_local();
        if self.has_component_histories() {
            component::ComponentHistory::new(self, &repo).recover()?;
        }
        let tip = GitOps::tip(&repo, &self.ref_name())?;
        let root = Self::root_tree(&repo, tip)?;
        if !self.inner.working.read().is_empty() {
            return Ok(true);
        }
        let dirty = !self.checkout_matches_index(&repo, &root)?;
        self.inner.set_nand_dirty(dirty)?;
        Ok(dirty)
    }

    fn recover(&self) -> Result<(), Error> {
        if self.inner.kind != StorageKind::Nand {
            return Err(Error::Unsupported("Only NANDs support recovery".into()));
        }
        let _guard = self.inner.platform.0.operation.lock();
        let repo = self.inner.platform.repository().to_thread_local();
        if self.has_component_histories() {
            component::ComponentHistory::new(self, &repo).recover()?;
        }
        let mut state = self.inner.working.write();
        let tip = GitOps::tip(&repo, &self.ref_name())?.ok_or(Error::UnclaimedNand)?;
        self.refresh_checkout_locked(&repo, Some(tip))?;
        *self.inner.cache_ready.lock() = true;
        *state = WorkingState::default();
        Ok(())
    }

    fn label(&self) -> BoxFuture<'_, Result<Option<String>, Error>> {
        Box::pin(async move { Ok(self.volume_info_sync()?.and_then(|info| info.label)) })
    }

    fn set_label<'a>(&'a self, label: Option<&'a str>) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            self.recover_components()?;
            let mut info = self.volume_info_sync()?.ok_or(Error::UnclaimedNand)?;
            if info.label.as_deref() == label {
                return Ok(());
            }
            info.label = label.map(str::to_owned);
            self.inner.working.write().metadata.volume = Some(info);
            self.commit_pending("Polymer volume label changed")?;
            Ok(())
        })
    }

    fn artifacts(&self) -> &dyn ArtifactRegistry {
        &self.artifacts
    }

    fn volumeinfo(&self) -> BoxFuture<'_, Result<Option<VolumeInfo>, Error>> {
        Box::pin(async move {
            self.recover_components()?;
            self.volume_info_sync()
        })
    }

    fn brand<'a>(
        &'a self,
        id: Uuid,
        platform: &'a str,
        label: Option<&'a str>,
    ) -> BoxFuture<'a, Result<VolumeInfo, Error>> {
        Box::pin(async move {
            if let Some(info) = self.volume_info_sync()? {
                return Ok(info);
            }
            if id != self.inner.id || platform != self.inner.platform.platform() {
                return Err(Error::HistoryConflict(
                    "volume identity does not match its ref".to_owned(),
                ));
            }
            let info = VolumeInfo {
                id,
                platform: platform.to_owned(),
                label: label.map(str::to_owned),
                owner: self.owner.clone(),
                battery_profile: self.battery_profile.clone(),
                created: Timestamp::from_second(Timestamp::now().as_second())?,
            };
            self.inner.working.write().metadata.volume = Some(info.clone());
            self.commit_pending("Polymer volume created")?;
            Ok(info)
        })
    }
}
