use std::{collections::BTreeMap, path::PathBuf};

use turso::{Value, transaction::Transaction};
use uuid::Uuid;

use super::{
    GameCatalog, GameCatalogError, LibrarySource, MetadataValue,
    scalars::{HOST, PLAY_COUNT, PLAY_LAST, PLAY_TIME, USER},
};

/// The metadata another frontend kept for one file.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct MigrationEntry {
    pub path: PathBuf,
    pub metadata: BTreeMap<String, MetadataValue>,
}

impl GameCatalog {
    /// Keeps each entry's metadata until its file is identified, and applies it now to files
    /// already in the library. Values this producer already staged for a path are kept, so
    /// staging again changes nothing. Returns the games whose metadata changed, with the keys.
    pub async fn stage_migration(
        &self,
        producer: &str,
        entries: Vec<MigrationEntry>,
    ) -> Result<Vec<(Uuid, Vec<String>)>, GameCatalogError> {
        Self::validate_key(producer)?;
        for (key, value) in entries.iter().flat_map(|entry| &entry.metadata) {
            Self::validate_migration(key, value)?;
        }
        let mut connection = self.connection().await?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let mut keys = Vec::with_capacity(entries.len());
        for entry in entries {
            let host_key = LibrarySource::key(&entry.path);
            for (key, value) in entry.metadata {
                transaction
                    .execute(
                        "INSERT OR IGNORE INTO migration_metadata (host_key, key, producer, value) VALUES (?1, ?2, ?3, ?4)",
                        vec![
                            Value::from(host_key.clone()),
                            Value::from(key),
                            Value::from(producer.to_owned()),
                            Value::from(serde_json::to_string(&value).expect("scalars serialize")),
                        ],
                    )
                    .await?;
            }
            keys.push(host_key);
        }
        let mut changed = Vec::new();
        for host_key in keys {
            changed.extend(self.apply_migration(&transaction, &host_key).await?);
        }
        transaction.commit().await?;
        Ok(changed)
    }

    fn validate_migration(key: &str, value: &MetadataValue) -> Result<(), GameCatalogError> {
        Self::validate_key(key)?;
        value
            .validate()
            .map_err(|error| GameCatalogError::InvalidData(error.to_owned()))?;
        let allowed = match key {
            PLAY_COUNT | PLAY_LAST | PLAY_TIME => matches!(value, MetadataValue::Number(_)),
            "user.favorite" | "user.hidden" | "user.rating" => true,
            key => key.starts_with("user.category.") || key.starts_with("meta."),
        };
        match allowed {
            true => Ok(()),
            false => Err(GameCatalogError::InvalidData(format!(
                "'{key}' cannot be migrated"
            ))),
        }
    }

    /// Applies the migrated metadata for a host path once it is in the library.
    pub(super) async fn apply_migration(
        &self,
        transaction: &Transaction<'_>,
        host_key: &str,
    ) -> Result<Option<(Uuid, Vec<String>)>, GameCatalogError> {
        let mut rows = transaction
            .query(
                r#"SELECT COALESCE(binaries.parent_binary_id, binaries.id) FROM launchables
                   JOIN binaries ON binaries.id = launchables.binary_id
                   WHERE launchables.host_key = ?1 LIMIT 1"#,
                [Value::from(host_key.to_owned())],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let root = Self::uuid(row.get_value(0)?)?;
        drop(rows);
        let mut rows = transaction
            .query(
                "SELECT key, producer, value FROM migration_metadata WHERE host_key = ?1 AND applied = 0",
                [Value::from(host_key.to_owned())],
            )
            .await?;
        let mut pending = Vec::new();
        while let Some(row) = rows.next().await? {
            pending.push((
                row.get::<String>(0)?,
                row.get::<String>(1)?,
                row.get::<String>(2)?,
            ));
        }
        drop(rows);
        if pending.is_empty() {
            return Ok(None);
        }
        let mut keys = Vec::with_capacity(pending.len());
        for (key, producer, value) in pending {
            let value = serde_json::from_str(&value)
                .map_err(|error| GameCatalogError::InvalidData(error.to_string()))?;
            self.apply_migrated(transaction, root, &producer, &key, value)
                .await?;
            keys.push(key);
        }
        transaction
            .execute(
                "UPDATE migration_metadata SET applied = 1 WHERE host_key = ?1",
                [Value::from(host_key.to_owned())],
            )
            .await?;
        Ok(Some((root, keys)))
    }

    async fn apply_migrated(
        &self,
        transaction: &Transaction<'_>,
        root: Uuid,
        producer: &str,
        key: &str,
        value: MetadataValue,
    ) -> Result<(), GameCatalogError> {
        let host = Self::host_number(transaction, root, key);
        let value = match (key, value) {
            (PLAY_COUNT | PLAY_TIME, MetadataValue::Number(value)) => {
                Some((HOST, MetadataValue::Number(host.await? + value)))
            }
            (PLAY_LAST, MetadataValue::Number(value)) => {
                Some((HOST, MetadataValue::Number(host.await?.max(value))))
            }
            (key, value) if key.starts_with("user.") => {
                (!Self::has_user_value(transaction, root, key).await?).then_some((USER, value))
            }
            (_, value) => Some((producer, value)),
        };
        match value {
            Some((producer, value)) => {
                self.put_scalar(transaction, root, producer, key.to_owned(), Some(value))
                    .await
            }
            None => Ok(()),
        }
    }

    async fn has_user_value(
        transaction: &Transaction<'_>,
        root: Uuid,
        key: &str,
    ) -> Result<bool, GameCatalogError> {
        let mut rows = transaction
            .query(
                "SELECT 1 FROM metadata WHERE parent_binary_id = ?1 AND producer = ?2 AND key = ?3",
                vec![Self::id(root), Value::from(USER), Value::from(key)],
            )
            .await?;
        Ok(rows.next().await?.is_some())
    }
}
