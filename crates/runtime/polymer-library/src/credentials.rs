//! Stored credentials for external services: secrets in the platform keyring, and the
//! per-plugin grants and expiry marks beside them.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use thiserror::Error;

const KEYRING_SERVICE: &str = "Polymer";

/// What a credential's declaring plugin returned from `onAuthenticate`.
#[derive(Clone, Deserialize, Serialize)]
pub struct StoredCredentials {
    pub username: String,
    pub secrets: BTreeMap<String, String>,
}

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("credential database: {0}")]
    Database(String),
    #[error("platform credential store: {0}")]
    Keyring(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<turso::Error> for CredentialError {
    fn from(error: turso::Error) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<keyring::Error> for CredentialError {
    fn from(error: keyring::Error) -> Self {
        Self::Keyring(error.to_string())
    }
}

#[derive(Clone)]
pub struct CredentialStore {
    database: turso::Database,
}

impl CredentialStore {
    pub async fn open(root: impl AsRef<Path>) -> Result<Self, CredentialError> {
        let root = root.as_ref();
        tokio::fs::create_dir_all(root).await?;
        let path = root.join("credentials.db");
        let database = turso::Builder::new_local(
            path.to_str()
                .ok_or_else(|| CredentialError::Database("database path is not UTF-8".into()))?,
        )
        .build()
        .await?;
        database
            .connect()?
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS grants (
                    plugin TEXT NOT NULL,
                    credential TEXT NOT NULL,
                    granted INTEGER NOT NULL CHECK(granted IN (0, 1)),
                    PRIMARY KEY(plugin, credential)
                ) STRICT;
                CREATE TABLE IF NOT EXISTS expired (
                    credential TEXT PRIMARY KEY NOT NULL
                ) STRICT;",
            )
            .await?;
        Ok(Self { database })
    }

    async fn keyring<T: Send + 'static>(
        id: &str,
        operation: impl FnOnce(keyring_core::Entry) -> keyring::Result<T> + Send + 'static,
    ) -> Result<T, CredentialError> {
        let account = format!("credential:{id}");
        tokio::task::spawn_blocking(move || Ok(operation(Self::entry(&account)?)?))
            .await
            .map_err(|error| CredentialError::Keyring(error.to_string()))?
    }

    #[cfg(not(target_os = "android"))]
    fn entry(account: &str) -> Result<keyring_core::Entry, CredentialError> {
        Ok(keyring::Entry::new(KEYRING_SERVICE, account)?.inner)
    }

    /// keyring selects no store on Android, so the native one becomes the default on first use.
    #[cfg(target_os = "android")]
    fn entry(account: &str) -> Result<keyring_core::Entry, CredentialError> {
        static STORE: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(|| {
            android_native_keyring_store::Store::new()
                .map(|store| keyring_core::set_default_store(store))
                .map_err(|error| error.to_string())
        });
        STORE.clone().map_err(CredentialError::Keyring)?;
        Ok(keyring_core::Entry::new(KEYRING_SERVICE, account)?)
    }

    pub async fn secrets(&self, id: &str) -> Result<Option<StoredCredentials>, CredentialError> {
        let stored = Self::keyring(id, |entry| match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error),
        })
        .await?;
        stored
            .map(|value| {
                serde_json::from_str(&value).map_err(|_| {
                    CredentialError::Keyring("stored credentials are malformed".into())
                })
            })
            .transpose()
    }

    /// Stores freshly authenticated credentials, clearing any expiry mark.
    pub async fn store(
        &self,
        id: &str,
        credentials: &StoredCredentials,
    ) -> Result<(), CredentialError> {
        let value = serde_json::to_string(credentials)
            .map_err(|error| CredentialError::Keyring(error.to_string()))?;
        Self::keyring(id, move |entry| entry.set_password(&value)).await?;
        self.set_expired(id, false).await
    }

    pub async fn remove(&self, id: &str) -> Result<(), CredentialError> {
        Self::keyring(id, |entry| match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error),
        })
        .await?;
        self.set_expired(id, false).await
    }

    pub async fn expired(&self) -> Result<BTreeSet<String>, CredentialError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .query("SELECT credential FROM expired", ())
            .await?;
        let mut expired = BTreeSet::new();
        while let Some(row) = rows.next().await? {
            expired.insert(row.get::<String>(0)?);
        }
        Ok(expired)
    }

    pub async fn set_expired(&self, id: &str, expired: bool) -> Result<(), CredentialError> {
        let connection = self.database.connect()?;
        let statement = if expired {
            "INSERT OR IGNORE INTO expired (credential) VALUES (?1)"
        } else {
            "DELETE FROM expired WHERE credential = ?1"
        };
        connection.execute(statement, [id]).await?;
        Ok(())
    }

    /// The user's answer when asked whether `plugin` may read `credential`, if they were asked.
    pub async fn grant(
        &self,
        plugin: &str,
        credential: &str,
    ) -> Result<Option<bool>, CredentialError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .query(
                "SELECT granted FROM grants WHERE plugin = ?1 AND credential = ?2",
                [plugin, credential],
            )
            .await?;
        Ok(match rows.next().await? {
            Some(row) => Some(row.get::<i64>(0)? != 0),
            None => None,
        })
    }

    pub async fn set_grant(
        &self,
        plugin: &str,
        credential: &str,
        granted: bool,
    ) -> Result<(), CredentialError> {
        self.database
            .connect()?
            .execute(
                "INSERT INTO grants (plugin, credential, granted) VALUES (?1, ?2, ?3)
                 ON CONFLICT (plugin, credential) DO UPDATE SET granted = excluded.granted",
                turso::params![plugin, credential, i64::from(granted)],
            )
            .await?;
        Ok(())
    }
}
