use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A disc representation belongs to a launchable, independently of binary identity.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageManifest {
    pub version: u32,
    pub revision: String,
    pub descriptor: PackageFile,
    pub cue: String,
    pub files: Vec<PackageFile>,
    pub template: Option<CueTemplate>,
    pub error: Option<String>,
}

impl PackageManifest {
    pub fn file_index(&self, name: &str) -> Result<usize, String> {
        let normalized = name.replace('\\', "/");
        self.files
            .iter()
            .position(|file| file.name.replace('\\', "/") == normalized)
            .ok_or_else(|| format!("unbound disc operand: {name}"))
    }

    pub fn cue_sheet(&self) -> Result<cuna::CueSheet, String> {
        let sheet = cuna::CueSheet::new(&self.cue).map_err(|e| e.to_string())?;
        for name in sheet
            .files
            .iter()
            .map(|f| f.name.as_str())
            .chain(sheet.header.cdtextfile.as_deref())
        {
            self.file_index(name)?;
        }
        Ok(sheet)
    }

    pub(super) fn data_track(&self) -> Result<&PackageFile, String> {
        let sheet = self.cue_sheet()?;
        let data = sheet
            .files
            .iter()
            .find(|file| {
                file.tracks
                    .iter()
                    .any(|track| track.format.to_ascii_uppercase().starts_with("MODE"))
            })
            .ok_or("CUE has no data track")?;
        Ok(&self.files[self.file_index(&data.name)?])
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageFile {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub modified_ns: String,
}

/// Text fragments preserve original formatting and comments; slots replace operands only.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct CueTemplate {
    pub parts: Vec<CuePart>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CuePart {
    Text(String),
    File(usize),
}
