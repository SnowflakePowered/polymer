use turso::{Value, transaction::Transaction};
use uuid::Uuid;

use super::{GameCatalog, GameCatalogError, MetadataInput, MetadataInputData, MetadataValue};

pub(super) const USER: &str = "user";
pub(super) const HOST: &str = "host";
pub const PLAY_COUNT: &str = "play.count";
pub const PLAY_LAST: &str = "play.last";
pub const PLAY_TIME: &str = "play.time";
pub const PLAY_SUSPENDED: &str = "play.suspended";
pub const PLAY_SUSPENDED_VERSION: &str = "play.suspended.version";

pub enum PlayEvent {
    Started { at: f64 },
    Stopped { seconds: f64 },
    Suspended { emulator: String, version: String },
    Resumed,
}

impl GameCatalog {
    /// Sets or clears one scalar the user owns on a game, shared by every frontend.
    pub async fn set_user_metadata(
        &self,
        root: Uuid,
        key: String,
        value: Option<MetadataValue>,
    ) -> Result<(), GameCatalogError> {
        let mut connection = self.connection().await?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        self.require_root(&transaction, root).await?;
        self.put_scalar(&transaction, root, USER, key, value)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Records a launch starting or ending, returning the keys it changed.
    pub async fn record_play(
        &self,
        root: Uuid,
        event: PlayEvent,
    ) -> Result<&'static [&'static str], GameCatalogError> {
        let mut connection = self.connection().await?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        self.require_root(&transaction, root).await?;
        let keys: &'static [&'static str] = match event {
            PlayEvent::Started { at } => {
                let count = Self::host_number(&transaction, root, PLAY_COUNT).await?;
                self.put_scalar(
                    &transaction,
                    root,
                    HOST,
                    PLAY_COUNT.to_owned(),
                    Some(MetadataValue::Number(count + 1.0)),
                )
                .await?;
                self.put_scalar(
                    &transaction,
                    root,
                    HOST,
                    PLAY_LAST.to_owned(),
                    Some(MetadataValue::Number(at)),
                )
                .await?;
                &[PLAY_COUNT, PLAY_LAST]
            }
            PlayEvent::Stopped { seconds } => {
                let total = Self::host_number(&transaction, root, PLAY_TIME).await?;
                self.put_scalar(
                    &transaction,
                    root,
                    HOST,
                    PLAY_TIME.to_owned(),
                    Some(MetadataValue::Number(total + seconds)),
                )
                .await?;
                &[PLAY_TIME]
            }
            PlayEvent::Suspended { emulator, version } => {
                for (key, value) in [
                    (PLAY_SUSPENDED, emulator),
                    (PLAY_SUSPENDED_VERSION, version),
                ] {
                    self.put_scalar(
                        &transaction,
                        root,
                        HOST,
                        key.to_owned(),
                        Some(MetadataValue::String(value)),
                    )
                    .await?;
                }
                &[PLAY_SUSPENDED, PLAY_SUSPENDED_VERSION]
            }
            PlayEvent::Resumed => {
                let removed = transaction
                    .execute(
                        "DELETE FROM metadata WHERE parent_binary_id = ?1 AND producer = ?2 AND key IN (?3, ?4)",
                        vec![
                            Self::id(root),
                            Value::from(HOST),
                            Value::from(PLAY_SUSPENDED),
                            Value::from(PLAY_SUSPENDED_VERSION),
                        ],
                    )
                    .await?;
                match removed {
                    0 => &[],
                    _ => &[PLAY_SUSPENDED, PLAY_SUSPENDED_VERSION],
                }
            }
        };
        transaction.commit().await?;
        Ok(keys)
    }

    pub(super) async fn host_number(
        transaction: &Transaction<'_>,
        root: Uuid,
        key: &str,
    ) -> Result<f64, GameCatalogError> {
        let mut rows = transaction
            .query(
                "SELECT number_value FROM metadata WHERE parent_binary_id = ?1 AND producer = ?2 AND key = ?3 AND data_kind = 'number'",
                vec![Self::id(root), Value::from(HOST), Value::from(key)],
            )
            .await?;
        Ok(match rows.next().await? {
            Some(row) => row.get(0)?,
            None => 0.0,
        })
    }

    pub(super) async fn put_scalar(
        &self,
        transaction: &Transaction<'_>,
        root: Uuid,
        producer: &str,
        key: String,
        value: Option<MetadataValue>,
    ) -> Result<(), GameCatalogError> {
        transaction
            .execute(
                "DELETE FROM metadata WHERE parent_binary_id = ?1 AND producer = ?2 AND key = ?3",
                vec![
                    Self::id(root),
                    Value::from(producer),
                    Value::from(key.clone()),
                ],
            )
            .await?;
        let Some(value) = value else {
            return Ok(());
        };
        let mut rows = transaction
            .query(
                "SELECT COALESCE(MAX(ordinal), -1) + 1 FROM metadata WHERE parent_binary_id = ?1 AND producer = ?2",
                vec![Self::id(root), Value::from(producer)],
            )
            .await?;
        let ordinal = u32::try_from(rows.next().await?.expect("aggregate row").get::<i64>(0)?)
            .map_err(|_| GameCatalogError::InvalidData("metadata ordinal overflow".to_owned()))?;
        drop(rows);
        let prepared = self
            .prepare_metadata(
                producer,
                ordinal,
                MetadataInput {
                    key,
                    source: producer.to_owned(),
                    data: MetadataInputData::Scalar { value },
                },
            )
            .await?;
        self.insert_metadata(transaction, Uuid::now_v7(), root, &prepared)
            .await
    }
}
