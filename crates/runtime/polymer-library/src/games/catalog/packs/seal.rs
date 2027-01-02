use super::*;
use object_store::PutMode;
use polymer_consolestorage::installable::{FileDepot, ModFile};

impl GameCatalog {
    const MAX_FILE: u64 = 512 * 1024 * 1024;
    const MAX_TREE: u64 = 8 * 1024 * 1024 * 1024;

    pub(super) fn pack_key(hash: &str) -> ObjectPath {
        ObjectPath::from(format!("mods/files/{hash}"))
    }

    pub(super) async fn publish_pack(
        &self,
        pack: ModPack,
        descriptor: Option<&ModFormat>,
        source: &Path,
        edition: Option<String>,
    ) -> Result<Json, Error> {
        let depot = ModDepots::get(&pack.format);
        let mut manifest = Manifest::new();
        let mut settings = Vec::new();
        let mut folded = std::collections::HashSet::new();
        let mut size = 0u64;
        let single = pack.root.is_file();
        let parent = if single {
            pack.root.parent().unwrap()
        } else {
            &pack.root
        };
        let external = descriptor.is_some_and(|d| d.storage == ModStorage::File);
        let mut file_source = None;
        for entry in walkdir::WalkDir::new(&pack.root)
            .follow_links(false)
            .min_depth(usize::from(!single))
        {
            let entry = entry.map_err(std::io::Error::other)?;
            let name = entry
                .path()
                .strip_prefix(parent)
                .unwrap()
                .to_str()
                .ok_or_else(|| Error::InvalidData("invalid path".into()))?
                .replace('\\', "/");
            if name.contains(':')
                || name
                    .split('/')
                    .any(|p| !polymer_unarchive::Archive::valid_component(p))
                || !folded.insert(name.to_lowercase())
                || folded.len() > 50000
            {
                return Err(Error::InvalidData(format!(
                    "ambiguous or unsafe pack path {name}"
                )));
            }
            if entry.file_type().is_dir() {
                continue;
            }
            if !entry.file_type().is_file() || depot.is_some_and(|d| !d.accepts(&name)) {
                return Err(Error::InvalidData(format!(
                    "unsupported pack component {name}"
                )));
            }
            if external {
                let path = std::path::absolute(entry.path())?;
                let file = ModFile::load(&path, ())
                    .await
                    .map_err(|e| Error::InvalidData(e.to_string()))?;
                size = file.size;
                let digest = file.digest.to_hex().to_string();
                manifest.insert(name, digest.clone());
                file_source = Some((path, digest));
                continue;
            }
            use tokio::io::AsyncReadExt;
            let file = tokio::fs::File::open(entry.path()).await?;
            if single && file.metadata().await?.len() > 8 * 1024 * 1024 {
                return Err(Error::InvalidData("code file exceeds size budget".into()));
            }
            let mut data = Vec::new();
            file.take(Self::MAX_FILE + 1).read_to_end(&mut data).await?;
            size += data.len() as u64;
            if data.len() as u64 > Self::MAX_FILE || size > Self::MAX_TREE {
                return Err(Error::InvalidData("pack exceeds size budget".into()));
            }
            if let Some(depot) = depot {
                settings.extend(
                    depot
                        .handler
                        .prepare_file(&name, &mut data)
                        .map_err(|e| Error::InvalidData(e.to_string()))?,
                );
            }
            let digest = blake3::hash(&data).to_hex().to_string();
            let key = Self::pack_key(&digest);
            match self
                .objects
                .put_opts(&key, data.into(), PutMode::Create.into())
                .await
            {
                Ok(_) | Err(object_store::Error::AlreadyExists { .. }) => {}
                Err(e) => return Err(e.into()),
            }
            manifest.insert(name, digest);
        }
        if manifest.is_empty() {
            return Err(Error::InvalidData("empty pack".into()));
        }
        if pack
            .entrypoint
            .as_ref()
            .is_some_and(|path| !manifest.contains_key(path))
        {
            return Err(Error::InvalidData("missing pack entrypoint".into()));
        }
        if let Some(depot) = depot {
            depot
                .handler
                .validate(&manifest)
                .map_err(|e| Error::InvalidData(e.to_string()))?;
        }
        let encoded = json!(manifest).to_string();
        let hash = blake3::hash(
            json!(["polymer:pack:v1", pack.title, manifest])
                .to_string()
                .as_bytes(),
        );
        let name = source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let name = edition.map_or_else(|| name.clone(), |edition| format!("{name} Â· {edition}"));
        let mut db = self.connection().await?;
        let tx = db
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let digest = Value::from(hash.as_bytes().to_vec());
        let format = Value::from(pack.format.clone());
        tx.execute("INSERT INTO mods VALUES(?1,?1,?2,?3,?4,?5,unixepoch()) ON CONFLICT(format,content_blake3) DO NOTHING",vec![GameCatalog::id(Uuid::now_v7()),format.clone(),digest.clone(),Value::from(name.clone()),Value::from(size as i64)]).await?;
        let mut rows = tx
            .query(
                "SELECT id FROM mods WHERE format=?1 AND content_blake3=?2",
                vec![format, digest],
            )
            .await?;
        let id = GameCatalog::uuid(
            rows.next()
                .await?
                .ok_or_else(|| Error::NotFound(name.clone()))?
                .get_value(0)?,
        )?;
        drop(rows);
        tx.execute(
            "INSERT INTO mod_packs VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(mod_id) DO NOTHING",
            vec![
                GameCatalog::id(id),
                pack.platform.map_or(Value::Null, Value::from),
                pack.title.map_or(Value::Null, Value::from),
                Value::from(encoded),
                Value::from(json!(settings).to_string()),
                descriptor.map_or(Value::Null, |d| Value::from(json!(d).to_string())),
                pack.entrypoint.map_or(Value::Null, Value::from),
            ],
        )
        .await?;
        if let Some((path, digest)) = file_source {
            tx.execute("INSERT INTO mod_files(mod_id,path,digest) VALUES(?1,?2,?3) ON CONFLICT(mod_id,path) DO NOTHING",
                vec![Self::id(id), Value::from(path.to_string_lossy().into_owned()), Value::from(digest)]).await?;
        }
        tx.commit().await?;
        Ok(json!({"id":id,"name":name,"format":pack.format}))
    }
}
