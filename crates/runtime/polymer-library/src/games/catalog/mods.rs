use super::{GameCatalog, GameCatalogError, ObjectPath};
use object_store::{ObjectStoreExt, PutMode};
use polymer_patch::{Format, Image};
use std::{io::Read, path::Path};
use turso::Value;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct StoredPatch {
    pub id: Uuid,
    pub name: String,
    pub format: String,
    pub digest: blake3::Hash,
    pub source: Option<Image>,
    pub target: Option<Image>,
}

struct Import {
    format: &'static str,
    name: String,
    digest: blake3::Hash,
    bytes: Vec<u8>,
    source: Option<Image>,
    target: Option<Image>,
}

impl Import {
    fn read(path: &Path) -> Result<Option<Self>, GameCatalogError> {
        let mut file = std::fs::File::open(path)?;
        let mut bytes = Vec::new();
        file.by_ref().take(5).read_to_end(&mut bytes)?;
        if !Format::identify(&bytes) {
            return Ok(None);
        }
        file.take((Format::MAX_BYTES + 1 - bytes.len()) as u64)
            .read_to_end(&mut bytes)?;
        let patch =
            Format::parse(&bytes).map_err(|e| GameCatalogError::InvalidData(e.to_string()))?;
        let digest = blake3::hash(&bytes);
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(Some(Self {
            name,
            format: patch.format().id,
            digest,
            bytes,
            source: patch.source(),
            target: patch.target(),
        }))
    }
}

impl StoredPatch {
    fn key(digest: blake3::Hash) -> ObjectPath {
        ObjectPath::from(format!("mods/patches/{}", digest.to_hex()))
    }

    fn from_row(row: &turso::Row) -> Result<Self, GameCatalogError> {
        let id = Uuid::from_slice(&row.get::<Vec<u8>>(0)?)
            .map_err(|e| GameCatalogError::InvalidData(e.to_string()))?;
        let digest = row
            .get::<Vec<u8>>(2)?
            .try_into()
            .map_err(|_| GameCatalogError::InvalidData("invalid patch digest".into()))?;
        Ok(Self {
            id,
            name: row.get(1)?,
            format: row.get(7)?,
            digest: blake3::Hash::from_bytes(digest),
            source: match (row.get::<Option<i64>>(3)?, row.get::<Option<i64>>(4)?) {
                (Some(size), Some(crc32)) => Some(Image {
                    size: size as usize,
                    crc32: crc32 as u32,
                }),
                _ => None,
            },
            target: match (row.get::<Option<i64>>(5)?, row.get::<Option<i64>>(6)?) {
                (Some(size), Some(crc32)) => Some(Image {
                    size: size as usize,
                    crc32: crc32 as u32,
                }),
                _ => None,
            },
        })
    }
}

const SELECT_PATCH: &str = "SELECT m.id, m.name, m.content_blake3, p.source_size, p.source_crc32,
    p.target_size, p.target_crc32, m.format FROM mods m JOIN patch_targets p ON m.id = p.mod_id";

impl GameCatalog {
    pub(super) async fn mod_lease(
        &self,
        exclusive: bool,
    ) -> Result<std::fs::File, GameCatalogError> {
        let path = self.mod_lock.clone();
        tokio::task::spawn_blocking(move || {
            let file = std::fs::File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(path)?;
            if exclusive {
                file.lock()?
            } else {
                file.lock_shared()?
            }
            Ok(file)
        })
        .await
        .map_err(|e| GameCatalogError::InvalidData(e.to_string()))?
    }

    pub(super) async fn collect_mods(&self) -> Result<(), GameCatalogError> {
        use futures_util::TryStreamExt;
        let _lease = self.mod_lease(true).await?;
        let db = self.connection().await?;
        let mut live = std::collections::HashSet::new();
        let mut rows=db.query("SELECT lower(hex(m.content_blake3)),p.manifest FROM mods m LEFT JOIN mod_packs p ON p.mod_id=m.id",()).await?;
        while let Some(row) = rows.next().await? {
            if let Some(manifest) = row.get::<Option<String>>(1)? {
                let files: std::collections::BTreeMap<String, String> =
                    serde_json::from_str(&manifest)
                        .map_err(|e| GameCatalogError::InvalidData(e.to_string()))?;
                live.extend(files.into_values().map(|hash| format!("mods/files/{hash}")));
            } else {
                live.insert(format!("mods/patches/{}", row.get::<String>(0)?));
            }
        }
        drop(rows);
        for prefix in ["mods/files", "mods/patches"] {
            let mut list = self.objects.list(Some(&ObjectPath::from(prefix)));
            while let Some(object) = list.try_next().await? {
                if !live.contains(object.location.as_ref())
                    && let Err(error) = self.objects.delete(&object.location).await
                {
                    tracing::warn!(%error,"could not collect unused mod object");
                }
            }
        }
        Ok(())
    }

    pub async fn import_patch(&self, path: &Path) -> Result<Option<StoredPatch>, GameCatalogError> {
        let path = path.to_owned();
        let Some(import) = tokio::task::spawn_blocking(move || Import::read(&path))
            .await
            .map_err(|e| GameCatalogError::InvalidData(e.to_string()))??
        else {
            return Ok(None);
        };
        let _lease = self.mod_lease(false).await?;
        let key = StoredPatch::key(import.digest);
        let size = import.bytes.len() as i64;
        match self
            .objects
            .put_opts(&key, import.bytes.into(), PutMode::Create.into())
            .await
        {
            Ok(_) => {}
            Err(object_store::Error::AlreadyExists { .. }) => {
                self.patch_bytes(import.digest).await?;
            }
            Err(error) => return Err(error.into()),
        }
        let mut connection = self.connection().await?;
        let tx = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let id = Uuid::now_v7();
        let digest = import.digest.as_bytes().to_vec();
        tx.execute(
            "INSERT INTO mods (id, lineage, format, content_blake3, name, byte_length, added_at)
            VALUES (?1, ?1, ?5, ?2, ?3, ?4, unixepoch())
            ON CONFLICT(format, content_blake3) DO NOTHING",
            vec![
                Value::from(id.as_bytes().to_vec()),
                Value::from(digest.clone()),
                Value::from(import.name),
                Value::from(size),
                Value::from(import.format),
            ],
        )
        .await?;
        tx.execute("INSERT INTO patch_targets (mod_id, source_size, source_crc32, target_size, target_crc32)
            SELECT id, ?2, ?3, ?4, ?5 FROM mods WHERE format=?6 AND content_blake3=?1
            ON CONFLICT(mod_id) DO NOTHING",
            vec![Value::from(digest.clone()), import.source.map_or(Value::Null,|v|Value::from(v.size as i64)), import.source.map_or(Value::Null,|v|Value::from(i64::from(v.crc32))),
                 import.target.map_or(Value::Null,|v|Value::from(v.size as i64)), import.target.map_or(Value::Null,|v|Value::from(i64::from(v.crc32))), Value::from(import.format)]).await?;
        let mut rows = tx
            .query(
                &format!("{SELECT_PATCH} WHERE m.format=?2 AND m.content_blake3=?1"),
                [Value::from(digest), Value::from(import.format)],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| GameCatalogError::NotFound(import.digest.to_string()))?;
        let patch = StoredPatch::from_row(&row)?;
        drop(rows);
        tx.commit().await?;
        Ok(Some(patch))
    }

    pub async fn matching_patches(
        &self,
        source: Image,
    ) -> Result<Vec<StoredPatch>, GameCatalogError> {
        let mut rows = self.connection().await?.query(&format!("{SELECT_PATCH} WHERE p.source_size=?1 AND p.source_crc32=?2 ORDER BY m.name, m.id"),
            [source.size as i64, i64::from(source.crc32)]).await?;
        let mut patches = Vec::new();
        while let Some(row) = rows.next().await? {
            patches.push(StoredPatch::from_row(&row)?);
        }
        Ok(patches)
    }

    pub async fn patch_bytes(&self, digest: blake3::Hash) -> Result<Vec<u8>, GameCatalogError> {
        let result = self.objects.get(&StoredPatch::key(digest)).await?;
        if result.meta.size > Format::MAX_BYTES as u64 {
            return Err(GameCatalogError::InvalidData(
                "stored patch is too large".into(),
            ));
        }
        let bytes = result.bytes().await?;
        if blake3::hash(&bytes) != digest {
            return Err(GameCatalogError::InvalidData(
                "stored patch digest mismatch".into(),
            ));
        }
        Ok(bytes.to_vec())
    }
}
