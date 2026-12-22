use std::path::{Path, PathBuf};

use polymer_pluginmanifest::PluginId;
use serde::{Deserialize, Serialize};

use crate::Error;

/// A repository's file in the polymer-index repository.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IndexEntry {
    /// `owner/name` of the GitHub repository holding `Polymer.toml`.
    pub repo: String,
    /// Branch or tag `Polymer.toml` is read from.
    #[serde(rename = "ref", default = "IndexEntry::default_ref")]
    pub reference: String,
    /// Minisign public keys that sign the repository's releases.
    pub keys: Vec<String>,
    /// Official repositories publish unscoped plugin IDs.
    #[serde(default)]
    pub official: bool,
    /// Scopes this repository claims; it publishes `@scope/name` IDs under them.
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl IndexEntry {
    fn default_ref() -> String {
        "main".to_owned()
    }

    pub fn read(path: &Path) -> Result<Self, Error> {
        let entry: Self = toml::from_str(&std::fs::read_to_string(path)?)?;
        entry.validate()?;
        Ok(entry)
    }

    /// The address of a file in the repository, by its path relative to `Polymer.toml`.
    pub fn file(&self, path: &str) -> String {
        format!(
            "https://raw.githubusercontent.com/{}/{}/{path}",
            self.repo, self.reference
        )
    }

    fn is_repository_part(part: &str) -> bool {
        !matches!(part, "" | "." | "..")
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    }

    fn write(&self, directory: &Path) -> Result<(), Error> {
        let path = directory.join(format!("{}.toml", self.repo));
        if let Some(owner) = path.parent() {
            std::fs::create_dir_all(owner)?;
        }
        let partial = path.with_extension("toml.part");
        std::fs::write(&partial, toml::to_string(self)?)?;
        std::fs::rename(partial, path)?;
        Ok(())
    }

    fn remove(&self, directory: &Path) -> Result<(), Error> {
        match std::fs::remove_file(directory.join(format!("{}.toml", self.repo))) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let parts = self.repo.split('/').collect::<Vec<_>>();
        if parts.len() != 2 || !parts.iter().all(|part| Self::is_repository_part(part)) {
            return Err(Error::Invalid(format!(
                "repo '{}' is not 'owner/name'",
                self.repo
            )));
        }
        if self.keys.is_empty() {
            return Err(Error::Invalid(format!(
                "{} lists no signing keys",
                self.repo
            )));
        }
        for key in &self.keys {
            minisign_verify::PublicKey::from_base64(key)
                .map_err(|error| Error::Invalid(format!("signing key '{key}': {error}")))?;
        }
        if let Some(scope) = self
            .scopes
            .iter()
            .find(|scope| !PluginId::is_valid_name(scope))
        {
            return Err(Error::Invalid(format!(
                "{} claims invalid scope '{scope}'",
                self.repo
            )));
        }
        if !self.official && self.scopes.is_empty() {
            return Err(Error::Invalid(format!(
                "{} is not official and claims no scopes",
                self.repo
            )));
        }
        Ok(())
    }

    /// Whether this repository may publish the plugin `id`.
    pub fn publishes(&self, id: &str) -> bool {
        match PluginId::parse(id) {
            Ok(PluginId {
                scope: Some(scope), ..
            }) => self.scopes.iter().any(|claimed| claimed == scope),
            Ok(PluginId { scope: None, .. }) => self.official,
            Err(_) => false,
        }
    }

    /// The parsed signing keys.
    pub fn public_keys(&self) -> Vec<minisign_verify::PublicKey> {
        self.keys
            .iter()
            .filter_map(|key| minisign_verify::PublicKey::from_base64(key).ok())
            .collect()
    }
}

/// The entries of a polymer-index checkout: `repos/<owner>/<repo>.toml`.
#[derive(Clone, Debug, Default)]
pub struct Index {
    pub entries: Vec<IndexEntry>,
    /// Entries polymer-index no longer lists, from `retired/<owner>/<repo>.toml`. Their keys
    /// still verify plugins that no listed repository publishes.
    pub retired: Vec<IndexEntry>,
    /// Entry files that could not be read, and why. They are left out of the index.
    pub rejected: Vec<(PathBuf, String)>,
}

impl Index {
    /// Reads every entry under `root/repos` and `root/retired`. A missing directory holds no
    /// entries.
    pub fn read(root: &Path) -> Result<Self, Error> {
        let mut index = Self::default();
        index.entries = index.read_entries(&root.join("repos"))?;
        index.retired = index.read_entries(&root.join("retired"))?;
        Ok(index)
    }

    /// Updates the index stored at `root` to the polymer-index checkout at `checkout`, retiring
    /// the entries the checkout no longer lists.
    pub fn adopt(root: &Path, checkout: &Path) -> Result<Self, Error> {
        let incoming = Self::read(checkout)?;
        if incoming.entries.is_empty() {
            return Err(Error::Invalid(
                "the plugin index lists no repositories".to_owned(),
            ));
        }
        let previous = Self::read(root)?;
        let (repos, retired) = (root.join("repos"), root.join("retired"));
        let listed = |entry: &IndexEntry| incoming.entries.iter().any(|new| new.repo == entry.repo);
        for entry in previous.entries.iter().filter(|entry| !listed(entry)) {
            entry.write(&retired)?;
            entry.remove(&repos)?;
        }
        for entry in &incoming.entries {
            entry.write(&repos)?;
            entry.remove(&retired)?;
        }
        Self::read(root)
    }

    fn read_entries(&mut self, directory: &Path) -> Result<Vec<IndexEntry>, Error> {
        let mut entries = Vec::new();
        if !directory.is_dir() {
            return Ok(entries);
        }
        for owner in std::fs::read_dir(directory)? {
            let owner = owner?;
            if !owner.file_type()?.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(owner.path())? {
                let path = file?.path();
                if !path
                    .extension()
                    .is_some_and(|extension| extension == "toml")
                {
                    continue;
                }
                match IndexEntry::read(&path) {
                    Ok(entry) => entries.push(entry),
                    Err(error) => self.rejected.push((path, error.to_string())),
                }
            }
        }
        Ok(entries)
    }

    /// The keys that may sign plugin `id`: those of the repositories listed for it, or of the
    /// retired ones when none is. A scope claimed by more than one repository trusts no one.
    pub fn keys(&self, id: &str) -> Vec<minisign_verify::PublicKey> {
        let publishers = [&self.entries, &self.retired]
            .into_iter()
            .map(|entries| {
                entries
                    .iter()
                    .filter(|entry| entry.publishes(id))
                    .collect::<Vec<_>>()
            })
            .find(|publishers| !publishers.is_empty())
            .unwrap_or_default();
        match PluginId::parse(id) {
            Ok(PluginId { scope: Some(_), .. }) if publishers.len() > 1 => Vec::new(),
            _ => publishers
                .iter()
                .flat_map(|entry| entry.public_keys())
                .collect(),
        }
    }
}
