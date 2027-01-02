use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

use super::{ServiceCall, ServiceError};

mod messages;
pub use messages::*;

impl ServiceError for LibraryError {
    fn unavailable(_: actix::MailboxError) -> JsErrorBox {
        JsErrorBox::generic("library service is unavailable")
    }

    fn into_js(self) -> JsErrorBox {
        match self {
            Self::Type(message) => JsErrorBox::type_error(message),
            Self::Generic(message) | Self::Unrecognized(message) => JsErrorBox::generic(message),
        }
    }
}

service_ops! {
    Library::library;
    #[serde]
    fn op_library_import_key(
        #[string] platform: String,
        #[string] namespace: String,
        #[serde] key: Vec<u8>,
        #[string] title_id: Option<String>,
    ) -> [ImportedKey] = import_key(LibraryImportKey {
        platform,
        namespace,
        key,
        title_id,
    });
    #[serde]
    fn op_library_keys_list(#[string] platform: String, #[string] namespace: Option<String>)
        -> [serde_json::Value] = keys_list(KeysList { platform, namespace });
    #[serde]
    fn op_library_keys_platforms() -> [Vec<String>] = keys_platforms(KeysPlatforms);
    fn op_library_keys_licensed(#[string] platform: String, #[string] title_id: String)
        -> [bool] = keys_licensed(KeysLicensed { platform, title_id });
    fn op_library_keys_remove(
        #[string] platform: String,
        #[string] namespace: String,
        #[string] id: String,
    ) -> [bool] = keys_remove(KeysRemove { platform, namespace, id });
    #[serde]
    fn op_library_firmware_list(#[string] platform: String) -> [serde_json::Value] =
        firmware_list(FirmwareList { platform });
    #[serde]
    fn op_library_firmware_platforms() -> [Vec<String>] = firmware_platforms(FirmwarePlatforms);
    #[serde]
    fn op_library_mods(#[serde] command: polymer_library::games::ModCommand)
        -> [serde_json::Value] = mods(Mods { command });
    #[serde]
    fn op_library_games_list(#[serde] query: polymer_library::GameQuery)
        -> [serde_json::Value] = games_list(GamesList { query });
    #[serde]
    fn op_library_games_platforms() -> [Vec<String>] = games_platforms(GamesPlatforms);
    #[serde]
    fn op_library_games_get(#[string] id: String) -> [serde_json::Value] =
        games_get(GamesGet { id });
    fn op_library_games_delete(#[string] id: String) -> [()] = games_delete(GamesDelete { id });
    #[serde]
    fn op_library_launchables_add(
        #[string] path: String,
        #[string] platform: Option<String>,
        #[string] parent_binary_id: Option<String>,
        #[serde] artifact: Option<InstalledArtifact>,
    ) -> [serde_json::Value] = launchables_add(LaunchablesAdd {
        path,
        platform,
        parent_binary_id,
        artifact,
    });
    #[serde]
    fn op_library_launchables_find(#[string] uri: String) -> [serde_json::Value] =
        launchables_find(LaunchablesFind { uri });
    fn op_library_launchables_delete(#[string] id: String) -> [()] =
        launchables_delete(LaunchablesDelete { id });
    #[serde]
    fn op_library_metadata_add(
        #[string] parent_binary_id: String,
        #[serde] input: serde_json::Value,
    ) -> [serde_json::Value] = metadata_add(MetadataAdd { parent_binary_id, input });
    #[serde]
    fn op_library_metadata_update(#[string] id: String, #[serde] input: serde_json::Value)
        -> [serde_json::Value] = metadata_update(MetadataUpdate { id, input });
    fn op_library_metadata_delete(#[string] id: String) -> [()] =
        metadata_delete(MetadataDelete { id });
    #[serde]
    fn op_library_metadata_replace(
        #[string] parent_binary_id: String,
        #[string] source: String,
        #[serde] inputs: Vec<Value>,
    ) -> [serde_json::Value] = metadata_replace(MetadataReplace {
        parent_binary_id,
        source,
        inputs,
    });
    fn op_library_metadata_set(
        #[string] root_binary_id: String,
        #[string] key: String,
        #[serde] value: Option<polymer_library::MetadataValue>,
    ) -> [()] = metadata_set(MetadataSet { root_binary_id, key, value });
    fn op_library_migration_stage(
        #[string] producer: String,
        #[serde] entries: Vec<polymer_library::MigrationEntry>,
    ) -> [()] = migration_stage(MigrationStage { producer, entries });
    #[string]
    fn op_library_metadata_text(#[string] id: String) -> [String] =
        metadata_text(MetadataText { id });
    #[string]
    fn op_library_metadata_url(#[string] id: String) -> [String] =
        metadata_url(MetadataUrl { id });
    #[serde]
    fn op_scraping_start(#[string] root: String, #[string] trigger: String)
        -> [serde_json::Value] = scraping_start(ScrapingStart {
        root_binary_id: root,
        trigger_binary_id: trigger,
    });
    #[serde]
    fn op_scraping_scrapers() -> [serde_json::Value] = scraping_scrapers(ScrapingScrapers);
    #[serde]
    fn op_contents_refresh(#[string] plugin: String) -> [serde_json::Value] =
        contents_refresh(ContentsRefresh { plugin });
    #[serde]
    fn op_library_sources_list() -> [serde_json::Value] = sources_list(SourcesList);
    #[serde]
    fn op_library_sources_add(#[string] path: String) -> [serde_json::Value] =
        sources_add(SourcesAdd { path });
    fn op_library_sources_remove(#[string] id: String) -> [()] =
        sources_remove(SourcesRemove { id });
    fn op_library_sources_scan(#[string] id: String) -> [()] = sources_scan(SourcesScan { id });
}
