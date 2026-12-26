use super::{PluginInvocationError, PluginRuntimeHandle};
use base64::Engine as _;
use polymer_pluginmanifest::PackageSource;
use serde_json::Value;

impl PluginRuntimeHandle {
    /// The plugin's database, with the table holding the user's choices for its options.
    async fn options_database(
        &self,
        plugin_id: &str,
    ) -> Result<turso::Connection, PluginInvocationError> {
        let path = self.directories().plugin_database(plugin_id);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(PluginInvocationError::worker)?;
        }
        let path = path
            .to_str()
            .ok_or_else(|| PluginInvocationError::worker("plugin database path is not UTF-8"))?;
        let connection = turso::Builder::new_local(path)
            .experimental_without_rowid(true)
            .build()
            .await
            .map_err(PluginInvocationError::worker)?
            .connect()
            .map_err(PluginInvocationError::worker)?;
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS polymer_options (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
                (),
            )
            .await
            .map_err(PluginInvocationError::worker)?;
        Ok(connection)
    }

    /// The user's saved choices for a plugin's options.
    pub(super) async fn saved_config(&self, plugin_id: &str) -> serde_json::Map<String, Value> {
        let saved = async {
            let connection = self.options_database(plugin_id).await?;
            let mut rows = connection
                .query("SELECT key, value FROM polymer_options", ())
                .await
                .map_err(PluginInvocationError::worker)?;
            let mut saved = serde_json::Map::new();
            while let Some(row) = rows.next().await.map_err(PluginInvocationError::worker)? {
                let key = row
                    .get::<String>(0)
                    .map_err(PluginInvocationError::worker)?;
                let value = row
                    .get::<String>(1)
                    .map_err(PluginInvocationError::worker)?;
                if let Ok(value) = serde_json::from_str(&value) {
                    saved.insert(key, value);
                }
            }
            Ok::<_, PluginInvocationError>(saved)
        };
        saved.await.unwrap_or_else(|error| {
            tracing::warn!(plugin = %plugin_id, %error, "could not read plugin options");
            serde_json::Map::new()
        })
    }

    /// The current value of each of a plugin's user-facing options.
    pub async fn options(
        &self,
        plugin_id: &str,
    ) -> Result<serde_json::Map<String, Value>, PluginInvocationError> {
        let plugin = self.instance(plugin_id)?;
        let mut effective = plugin
            .config()
            .effective(&self.saved_config(plugin_id).await);
        effective.retain(|key, _| plugin.config().options().any(|(name, _)| name == key));
        Ok(effective)
    }

    /// Saves the user's value for one of a plugin's user-facing options.
    pub async fn set_option(
        &self,
        plugin_id: &str,
        key: &str,
        value: Value,
    ) -> Result<(), PluginInvocationError> {
        self.instance(plugin_id)?
            .config()
            .validate_option(key, &value)
            .map_err(|error| {
                PluginInvocationError::new("TypeError", "INVALID_OPTION", error.to_string())
            })?;
        self.options_database(plugin_id)
            .await?
            .execute(
                "INSERT INTO polymer_options (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                (key, value.to_string()),
            )
            .await
            .map_err(PluginInvocationError::worker)?;
        self.stop_service(plugin_id);
        Ok(())
    }

    /// The plugin's icon as a `data:` URL, or `None` when the plugin has none.
    pub async fn icon(&self, plugin_id: &str) -> Result<Option<String>, PluginInvocationError> {
        let plugin = self.instance(plugin_id)?;
        let Some(icon) = plugin.meta().icon.as_deref() else {
            return Ok(None);
        };
        let path = PackageSource::relative(icon).map_err(PluginInvocationError::worker)?;
        let source = plugin.module_loader().source().clone();
        tokio::task::spawn_blocking(move || {
            let bytes = source.read(&path).map_err(PluginInvocationError::worker)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Ok(Some(format!("data:image/png;base64,{encoded}")))
        })
        .await
        .map_err(PluginInvocationError::worker)?
    }

    fn cache_path(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> Result<std::path::PathBuf, PluginInvocationError> {
        if !self
            .instance(plugin_id)?
            .caches()
            .iter()
            .any(|cache| cache.key == key)
        {
            return Err(PluginInvocationError::new(
                "NotFoundError",
                "UNKNOWN_CACHE",
                format!("plugin '{plugin_id}' has no cache '{key}'"),
            ));
        }
        Ok(self.directories().plugin_cache(plugin_id).join(key))
    }

    /// The bytes used by one of a plugin's caches.
    pub async fn cache_size(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> Result<u64, PluginInvocationError> {
        let path = self.cache_path(plugin_id, key)?;
        tokio::task::spawn_blocking(move || {
            let mut size = 0;
            let mut pending = vec![path];
            while let Some(directory) = pending.pop() {
                let Ok(entries) = std::fs::read_dir(&directory) else {
                    continue;
                };
                for entry in entries.flatten() {
                    match entry.metadata() {
                        Ok(metadata) if metadata.is_dir() => pending.push(entry.path()),
                        Ok(metadata) => size += metadata.len(),
                        Err(_) => {}
                    }
                }
            }
            size
        })
        .await
        .map_err(PluginInvocationError::worker)
    }

    /// Deletes everything in one of a plugin's caches.
    pub async fn clear_cache(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> Result<(), PluginInvocationError> {
        let path = self.cache_path(plugin_id, key)?;
        tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        })
        .await
        .map_err(PluginInvocationError::worker)?
        .map_err(PluginInvocationError::worker)
    }
}
