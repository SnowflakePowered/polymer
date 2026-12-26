use std::path::{Path, PathBuf};

use directories::BaseDirs;
use polymer_consolestorage::Error;

#[derive(Debug, Clone)]
pub struct Directories {
    cache: PathBuf,
    storage: PathBuf,
}

impl Directories {
    pub fn discover() -> Result<Self, Error> {
        let base = BaseDirs::new()
            .ok_or_else(|| Error::Unsupported("no home directory for this user".to_string()))?;

        Ok(Self::rooted(base.cache_dir(), base.data_dir()))
    }

    pub fn rooted(cache: impl AsRef<Path>, storage: impl AsRef<Path>) -> Self {
        Self {
            cache: cache.as_ref().join(".polymer").join("cache"),
            storage: storage.as_ref().join(".polymer").join("storage"),
        }
    }

    pub fn lock(&self) -> std::io::Result<std::fs::File> {
        std::fs::create_dir_all(&self.storage)?;
        let file = std::fs::File::create(self.storage.join("instance.lock"))?;
        file.try_lock()?;
        Ok(file)
    }

    pub fn cache(&self) -> &Path {
        &self.cache
    }

    pub fn storage(&self) -> &Path {
        &self.storage
    }

    /// Files a theme keeps for itself, served to it as `theme-data:` URLs.
    pub fn theme_storage(&self, theme: &str) -> PathBuf {
        self.storage.join("themes").join(theme)
    }

    pub fn plugin_resources(&self, plugin: &str) -> PathBuf {
        self.storage.join("plugins").join(plugin).join("resources")
    }

    pub fn plugin_cache(&self, plugin: &str) -> PathBuf {
        self.cache.join("plugins").join(plugin)
    }

    pub fn jsr_cache(&self) -> PathBuf {
        self.cache.join("jsr")
    }

    pub fn plugin_scratch(&self, plugin: &str) -> PathBuf {
        self.cache.join("scratch").join(plugin)
    }

    pub fn quick_resume(&self) -> PathBuf {
        self.cache.join("quick-resume")
    }

    pub fn consolestorage(&self) -> PathBuf {
        self.storage.clone()
    }

    pub fn webstorage(&self) -> PathBuf {
        self.storage.join("webstorage.db")
    }

    pub fn library_database(&self) -> PathBuf {
        self.storage.join("library.db")
    }

    pub fn jobs_database(&self) -> PathBuf {
        self.storage.join("jobs.db")
    }

    /// Signed plugin archives, one of the plugin search paths.
    pub fn packages(&self) -> PathBuf {
        self.storage.join("packages")
    }

    /// The last fetched copy of polymer-index, which holds the keys that sign plugin archives.
    pub fn plugin_index(&self) -> PathBuf {
        self.storage.join("index")
    }

    /// The IDs of the plugins the user keeps from updating automatically, one per line.
    pub fn pinned_plugins(&self) -> PathBuf {
        self.storage.join("pinned-plugins")
    }

    pub fn plugin_database(&self, plugin: &str) -> PathBuf {
        self.storage.join("plugins").join(plugin).join("plugin.db")
    }

    pub fn object_storage(&self) -> PathBuf {
        self.storage.join("objects")
    }

    pub fn library_media(&self, blake3: &str) -> Option<PathBuf> {
        let digest = blake3.len() == 64
            && blake3
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        digest.then(|| {
            self.object_storage()
                .join(crate::GameCatalog::media_key(blake3))
        })
    }

    pub fn shaders(&self) -> PathBuf {
        self.storage.join("shaders_slang")
    }

    pub fn firmware(&self) -> PathBuf {
        self.storage.join("firmware")
    }

    pub fn keys(&self) -> PathBuf {
        self.storage.join("keys")
    }

    pub fn credentials(&self) -> PathBuf {
        self.storage.join("credentials")
    }
}
