use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum VersionedDatabaseError {
    #[error("could not create the database directory: {0}")]
    CreateDirectory(#[source] std::io::Error),
    #[error("the database path is not valid UTF-8")]
    InvalidPath,
    #[error("{0}")]
    Database(#[from] turso::Error),
    #[error("the database has no schema version")]
    MissingVersion,
    #[error("schema version {0} is not supported")]
    UnsupportedVersion(i64),
}

pub struct VersionedDatabase {
    pub database: turso::Database,
    pub connection: turso::Connection,
}

impl VersionedDatabase {
    pub async fn open(
        path: &Path,
        schema: &str,
        version: i64,
        foreign_keys: bool,
    ) -> Result<Self, VersionedDatabaseError> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(VersionedDatabaseError::CreateDirectory)?;
        }
        let path = path.to_str().ok_or(VersionedDatabaseError::InvalidPath)?;
        let database = turso::Builder::new_local(path).build().await?;
        let connection = database.connect()?;
        if foreign_keys {
            connection.execute("PRAGMA foreign_keys = ON", ()).await?;
        }
        let mut rows = connection.query("PRAGMA user_version", ()).await?;
        let current = rows
            .next()
            .await?
            .ok_or(VersionedDatabaseError::MissingVersion)?
            .get::<i64>(0)?;
        drop(rows);
        match current {
            0 => connection.execute_batch(schema).await?,
            current if current == version => {}
            current => return Err(VersionedDatabaseError::UnsupportedVersion(current)),
        }
        Ok(Self {
            database,
            connection,
        })
    }
}
