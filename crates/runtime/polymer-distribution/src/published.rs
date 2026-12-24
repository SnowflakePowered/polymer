use serde::Deserialize;

use crate::{Error, IndexEntry, RepositoryManifest};

/// The index polymer-index publishes: its entries, each with the `Polymer.toml` it points to.
#[derive(Clone, Debug, Deserialize)]
pub struct PublishedIndex {
    pub repositories: Vec<PublishedRepository>,
}

/// A repository in the published index, whose parts are read separately so that an invalid one
/// affects no other repository.
#[derive(Clone, Debug, Deserialize)]
pub struct PublishedRepository {
    entry: serde_json::Value,
    manifest: serde_json::Value,
}

impl PublishedIndex {
    pub fn parse(json: &[u8]) -> Result<Self, Error> {
        Ok(serde_json::from_slice(json)?)
    }
}

impl PublishedRepository {
    pub fn entry(&self) -> Result<IndexEntry, Error> {
        let entry = IndexEntry::deserialize(&self.entry)?;
        entry.validate()?;
        Ok(entry)
    }

    pub fn manifest(&self) -> Result<RepositoryManifest, Error> {
        let manifest = RepositoryManifest::deserialize(&self.manifest)?;
        manifest.validate()?;
        Ok(manifest)
    }
}
