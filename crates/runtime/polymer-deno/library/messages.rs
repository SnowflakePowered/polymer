use serde::Serialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("{0}")]
    Type(String),
    #[error("{0}")]
    Generic(String),
    #[error("{0}")]
    Unrecognized(String),
}

impl From<String> for LibraryError {
    fn from(error: String) -> Self {
        Self::Generic(error)
    }
}

impl From<&str> for LibraryError {
    fn from(error: &str) -> Self {
        Self::Generic(error.to_owned())
    }
}

service_messages! {
    /// Actix recipients exposed to Deno without depending on the runtime backend.
    pub struct Library(LibraryError) {
        import: LibraryImport { path: String } -> Value,
        import_key: LibraryImportKey {
            platform: String,
            namespace: String,
            key: Vec<u8>,
            title_id: Option<String>,
        } -> ImportedKey,
        keys_list: KeysList { platform: String, namespace: Option<String> } -> Value,
        keys_platforms: KeysPlatforms -> Vec<String>,
        keys_licensed: KeysLicensed { platform: String, title_id: String } -> bool,
        keys_remove: KeysRemove { platform: String, namespace: String, id: String } -> bool,
        firmware_list: FirmwareList { platform: String } -> Value,
        firmware_platforms: FirmwarePlatforms -> Vec<String>,
        mods: Mods { command: polymer_library::games::ModCommand } -> Value,
        games_list: GamesList { query: polymer_library::GameQuery } -> Value,
        games_platforms: GamesPlatforms -> Vec<String>,
        games_get: GamesGet { id: String } -> Value,
        games_delete: GamesDelete { id: String } -> (),
        launchables_add: LaunchablesAdd {
            path: String,
            platform: Option<String>,
            parent_binary_id: Option<String>,
            artifact: Option<InstalledArtifact>,
        } -> Value,
        launchables_find: LaunchablesFind { uri: String } -> Value,
        launchables_get: LaunchablesGet { id: String } -> Value,
        launchables_delete: LaunchablesDelete { id: String } -> (),
        metadata_add: MetadataAdd { parent_binary_id: String, input: Value } -> Value,
        metadata_update: MetadataUpdate { id: String, input: Value } -> Value,
        metadata_delete: MetadataDelete { id: String } -> (),
        metadata_replace: MetadataReplace {
            parent_binary_id: String,
            source: String,
            inputs: Vec<Value>,
        } -> Value,
        metadata_set: MetadataSet {
            root_binary_id: String,
            key: String,
            value: Option<polymer_library::MetadataValue>,
        } -> (),
        migration_stage: MigrationStage {
            producer: String,
            entries: Vec<polymer_library::MigrationEntry>,
        } -> (),
        metadata_text: MetadataText { id: String } -> String,
        metadata_url: MetadataUrl { id: String } -> String,
        scraping_start: ScrapingStart {
            root_binary_id: String,
            trigger_binary_id: String,
        } -> Value,
        scraping_scrapers: ScrapingScrapers -> Value,
        contents_refresh: ContentsRefresh { plugin: String } -> Value,
        sources_list: SourcesList -> Value,
        sources_add: SourcesAdd { path: String } -> Value,
        sources_remove: SourcesRemove { id: String } -> (),
        sources_scan: SourcesScan { id: String } -> (),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedKey {
    pub namespace: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    pub byte_length: usize,
}

#[derive(Debug, serde::Deserialize)]
pub struct InstalledArtifact {
    pub storage: String,
    pub id: String,
    pub entrypoint: Option<String>,
    pub package: Option<String>,
}
