use super::{ModDepots, ModPack};
use crate::Error;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ModStorage {
    #[default]
    Manifest,
    File,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ModStack {
    None,
    Merge,
    Native,
    Codes,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModFormat {
    pub id: String,
    pub version: u32,
    pub platforms: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marker: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub layout: String,
    pub stack: ModStack,
    #[serde(default)]
    pub requires_variant: bool,
    #[serde(default)]
    pub storage: ModStorage,
    pub group: Option<String>,
    pub key: Option<String>,
    pub evidence: Option<String>,
    pub targets: Option<String>,
    #[serde(default)]
    pub target_prefix: bool,

    #[serde(default)]
    pub provider: String,
}

impl ModFormat {
    pub fn validate_plugin(&self) -> Result<(), String> {
        if self.platforms.is_empty()
            || self.id.is_empty()
            || self.id.len() > 100
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_')
            || self.id.starts_with("patch.")
            || ModDepots::get(&self.id).is_some()
            || matches!(self.marker.as_str(), "." | "..")
            || self.version == 0
            || self.marker.contains(['/', '\\', ':'])
            || self.marker.is_empty()
            || self.layout.is_empty()
            || self
                .group
                .as_ref()
                .is_some_and(|g| g.is_empty() || self.stack != ModStack::None)
            || (self.storage == ModStorage::File
                && (self.stack != ModStack::None
                    || !self.marker.starts_with('.')
                    || self.targets.is_some()
                    || self.evidence.is_some()))
        {
            return Err(format!("invalid format {}", self.id));
        }
        for pattern in std::iter::once(&self.layout)
            .chain(self.key.iter())
            .chain(self.evidence.iter())
            .chain(self.targets.iter())
        {
            regex::RegexBuilder::new(pattern)
                .size_limit(1024 * 1024)
                .build()
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn owner(value: &str) -> String {
        value
            .trim_start_matches("0x")
            .to_ascii_uppercase()
            .replace(['-', '_', '.'], "")
    }

    pub fn matches(
        &self,
        platform: &str,
        target: &str,
        serial: Option<&str>,
        title: Option<&str>,
    ) -> bool {
        self.platforms.iter().any(|p| p == platform)
            && (target.is_empty()
                || serial.into_iter().chain(title).any(|id| {
                    let owner = Self::owner(id);
                    let key = Self::owner(target);
                    owner == key
                        || (self.target_prefix && !key.is_empty() && owner.starts_with(&key))
                }))
    }

    pub fn directory(&self, path: &Path) -> bool {
        !self.marker.starts_with('.')
            && self.stack != ModStack::Codes
            && self.identify(path).is_ok_and(|pack| pack.is_some())
    }

    pub fn file(&self, path: &Path) -> bool {
        use crate::installable::{FileDepot, ModFile};
        self.storage == ModStorage::File
            && ModFile::extension(path)
                .is_ok_and(|ext| ext.eq_ignore_ascii_case(self.marker.trim_start_matches('.')))
            && self.identify(path).is_ok_and(|pack| pack.is_some())
    }

    pub fn identify(&self, path: &Path) -> Result<Option<ModPack>, Error> {
        if self.marker.is_empty() {
            return Ok(None);
        }
        let filename = path.file_name().unwrap_or_default();
        if self.stack == ModStack::Codes || self.marker.starts_with('.') {
            if !path.is_file()
                || !filename
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with(&self.marker.to_ascii_lowercase())
            {
                return Ok(None);
            }
        } else if !path.is_dir()
            || !filename.eq_ignore_ascii_case(&self.marker)
                && !path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|s| s.eq_ignore_ascii_case(&self.marker))
                && !path.join(&self.marker).is_file()
        {
            return Ok(None);
        }
        let normalized = path.to_string_lossy().replace('\\', "/");
        let pattern = regex::Regex::new(&self.layout)
            .map_err(|e| Error::malformed(&self.id, e.to_string()))?;
        let Some(captures) = pattern.captures(&normalized) else {
            return Ok(None);
        };
        if let Some(evidence) = &self.evidence {
            let test = regex::Regex::new(evidence)
                .map_err(|e| Error::malformed(&self.id, e.to_string()))?;
            if !walkdir::WalkDir::new(path)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .take(50000)
                .any(|e| test.is_match(&e.file_name().to_string_lossy()))
            {
                return Ok(None);
            }
        }
        let mut title = captures.get(1).map(|m| m.as_str().to_owned());
        if let Some(expression) = &self.targets {
            use std::io::Read;
            let marker = path.join(&self.marker);
            let file = std::fs::File::open(&marker).map_err(|e| Error::io(&marker, e))?;
            let mut text = String::new();
            file.take(1024 * 1024 + 1)
                .read_to_string(&mut text)
                .map_err(|e| Error::io(&marker, e))?;
            if text.len() > 1024 * 1024 {
                return Err(Error::malformed(&self.id, "pack metadata is too large"));
            }
            let matcher = regex::Regex::new(expression)
                .map_err(|e| Error::malformed(&self.id, e.to_string()))?;
            let targets = matcher
                .captures_iter(&text)
                .filter_map(|c| c.get(1))
                .flat_map(|m| m.as_str().split(','))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<std::collections::BTreeSet<_>>();
            if !targets.is_empty() {
                title = Some(targets.into_iter().collect::<Vec<_>>().join(","));
            }
            if title.is_none() {
                return Ok(None);
            }
        }
        Ok(Some(ModPack {
            entrypoint: None,
            root: path.to_owned(),
            format: self.id.clone(),
            platform: None,
            title,
        }))
    }
}
