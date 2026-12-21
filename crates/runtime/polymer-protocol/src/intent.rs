use std::collections::BTreeMap;

/// The Android activity a plugin starts its emulator with, in place of a
/// command line.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidIntent {
    pub activity: String,
    #[serde(default)]
    pub action: Option<String>,
    /// A projected path or a content URI.
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub extras: BTreeMap<String, IntentExtra>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum IntentExtra {
    Boolean(bool),
    Integer(i64),
    Text(String),
    Texts(Vec<String>),
}
