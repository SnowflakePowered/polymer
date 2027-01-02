//! Optional user-facing Polymer APIs for a host-owned Deno isolate.
//!
//! The base [`crate::Runtime`] deliberately does not install this extension.
//! Plugin workers therefore retain the curated web platform without gaining
//! access to the application-facing `Polymer` global.

use crate::controls::{
    Controls, op_android_call, op_android_snapshot, op_system_level, op_system_read,
    op_system_status_watch, op_system_watch,
};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use serde_json::Value;
use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSettings {
    pub emulator: Option<String>,
}

#[macro_use]
#[path = "macros.rs"]
mod macros;

#[path = "consolestorage/mod.rs"]
pub mod consolestorage;
pub use consolestorage::ConsoleStorage;
use consolestorage::{
    op_consolestorage_bootstrap, op_consolestorage_create, op_consolestorage_delete,
    op_consolestorage_fork, op_consolestorage_inspect, op_consolestorage_install,
    op_consolestorage_list, op_consolestorage_plan_removal, op_consolestorage_platforms,
    op_consolestorage_recover, op_consolestorage_save_copy, op_consolestorage_save_delete,
    op_consolestorage_save_history, op_consolestorage_save_restore, op_consolestorage_saves,
    op_consolestorage_set_label, op_consolestorage_supports, op_consolestorage_uninstall,
};

#[path = "overlay.rs"]
pub mod overlay;
use overlay::{op_chrome_set_style, op_window_control};

#[path = "glsl.rs"]
mod glsl;
#[path = "shaders.rs"]
mod shaders;
use glsl::{op_glsl_compile, op_glsl_drop};
use shaders::{op_shaders_resolve, op_shaders_search};

#[path = "jobs/mod.rs"]
pub mod jobs;
pub use jobs::Jobs;
use jobs::{
    op_jobs_cancel, op_jobs_check_updates, op_jobs_dismiss, op_jobs_fetch_update, op_jobs_get,
    op_jobs_import, op_jobs_list, op_jobs_retry, op_jobs_wait,
};

#[path = "library/mod.rs"]
pub mod library;

pub use library::Library;
use library::{
    op_contents_refresh, op_library_firmware_list, op_library_firmware_platforms,
    op_library_games_delete, op_library_games_get, op_library_games_list,
    op_library_games_platforms, op_library_import_key, op_library_keys_licensed,
    op_library_keys_list, op_library_keys_platforms, op_library_keys_remove,
    op_library_launchables_add, op_library_launchables_delete, op_library_launchables_find,
    op_library_metadata_add, op_library_metadata_delete, op_library_metadata_replace,
    op_library_metadata_set, op_library_metadata_text, op_library_metadata_update,
    op_library_metadata_url, op_library_migration_stage, op_library_mods, op_library_sources_add,
    op_library_sources_list, op_library_sources_remove, op_library_sources_scan,
    op_scraping_scrapers, op_scraping_start,
};

pub type ApiFuture<T> = Pin<Box<dyn Future<Output = T> + 'static>>;

pub(crate) trait ServiceError: std::fmt::Display {
    fn unavailable(error: actix::MailboxError) -> JsErrorBox;

    fn into_js(self) -> JsErrorBox
    where
        Self: Sized,
    {
        JsErrorBox::generic(self.to_string())
    }
}

pub(crate) trait ServiceCall<M, T> {
    async fn call(&self, message: M) -> Result<T, JsErrorBox>;
}

impl<M, T, E> ServiceCall<M, T> for actix::Recipient<M>
where
    M: actix::Message<Result = Result<T, E>> + Send + 'static,
    T: Send + 'static,
    E: ServiceError + Send + 'static,
{
    async fn call(&self, message: M) -> Result<T, JsErrorBox> {
        self.send(message)
            .await
            .map_err(E::unavailable)?
            .map_err(ServiceError::into_js)
    }
}

/// Native capabilities exposed to the application-facing Polymer realm.
///
/// This is the only native interface understood by the frontend extension.
/// Implementations own lifecycle, storage, configuration, and plugin policy;
/// ops only validate their JavaScript inputs and delegate here.
pub trait PolymerHost: Send + Sync {
    fn scrape(&self, path: String) -> ApiFuture<Result<Value, String>>;
    fn digest(
        &self,
        uri: String,
        binary: bool,
        algorithm: String,
    ) -> ApiFuture<Result<String, String>>;
    fn describe_configuration(
        &self,
        launchable_id: String,
        preferred_emulator: Option<String>,
    ) -> ApiFuture<Result<Value, String>>;
    fn configure(
        &self,
        launchable_id: String,
        emulator: String,
        user_configuration: Option<Value>,
    ) -> ApiFuture<Result<Value, String>>;
    fn prepare_configuration(
        &self,
        launchable_id: String,
        request: Value,
    ) -> ApiFuture<Result<Value, String>>;
    fn select_emulator(
        &self,
        launchable_id: String,
        emulator: Option<String>,
    ) -> ApiFuture<Result<(), String>>;
    fn platform_settings(&self) -> ApiFuture<Result<Value, String>>;
    fn update_platform_settings(
        &self,
        platform: String,
        settings: PlatformSettings,
    ) -> ApiFuture<Result<Value, String>>;
    fn list_plugins(&self) -> Value;
    fn credentials_list(&self) -> Value;
    fn credentials_login(&self, id: String) -> ApiFuture<Result<(), String>>;
    fn credentials_logout(&self, id: String) -> ApiFuture<Result<(), String>>;
    fn credentials_user_info(&self, id: String) -> ApiFuture<Result<Value, String>>;
    fn pick_theme(&self, window: u8) -> ApiFuture<Result<Option<String>, String>>;
    fn plugin_packages(&self, refresh: bool, owner: String) -> ApiFuture<Result<Value, String>>;
    fn install_plugin(&self, plugin: String) -> ApiFuture<Result<(), String>>;
    fn remove_plugin(&self, plugin: String) -> ApiFuture<Result<(), String>>;
    fn import_package(
        &self,
        owner: String,
        source: String,
        bundled: bool,
        replace: bool,
        allow: Value,
    ) -> ApiFuture<Result<Value, String>>;
    fn plugin_permissions(&self, plugin: String, archive: bool)
    -> ApiFuture<Result<Value, String>>;
    fn update_plugins(&self) -> ApiFuture<Result<Value, String>>;
    fn set_plugin_auto_update(
        &self,
        plugin: String,
        enabled: bool,
    ) -> ApiFuture<Result<(), String>>;
    fn manage_plugins(&self, window: u8, owner: String) -> ApiFuture<Result<(), String>>;
    fn set_overlay_style(&self, style: overlay::OverlayStyle) -> ApiFuture<Result<(), String>>;
    fn control_window(&self, control: overlay::WindowControl) -> ApiFuture<Result<(), String>>;
    fn plugin_options(&self, plugin: String) -> ApiFuture<Result<Value, String>>;
    fn set_plugin_option(
        &self,
        plugin: String,
        key: String,
        value: Value,
    ) -> ApiFuture<Result<(), String>>;
    fn plugin_icon(&self, plugin: String) -> ApiFuture<Result<Option<String>, String>>;
    fn plugin_cache_size(&self, plugin: String, key: String) -> ApiFuture<Result<u64, String>>;
    fn clear_plugin_cache(&self, plugin: String, key: String) -> ApiFuture<Result<(), String>>;
    fn invoke_plugin(
        &self,
        plugin: String,
        path: Vec<String>,
        arguments: Vec<Value>,
    ) -> ApiFuture<Value>;
    fn release_prepared_filesystem(&self, token: String) -> bool;
    fn consolestorage(&self) -> Result<ConsoleStorage, String>;
    fn library(&self) -> Result<Library, String>;
    fn jobs(&self) -> Result<Jobs, String>;
    fn shaders(&self) -> Result<polymer_library::ShaderLibrary, String>;
    fn launch_conflict(&self) -> Value;
    fn emulator_close_active(&self, id: String, prepared: bool) -> ApiFuture<Result<bool, String>>;
    fn emulator_launch(
        &self,
        token: InstanceToken,
        options: Value,
    ) -> ApiFuture<Result<(), String>>;
    fn emulator_close(&self, token: InstanceToken, resumable: bool);
    fn emulator_set_volume(&self, token: InstanceToken, volume: f64);
    fn emulator_set_muted(&self, token: InstanceToken, muted: bool);
    fn emulator_message(&self, token: InstanceToken, name: String, args: Value);
    fn emulator_text_input(&self, token: InstanceToken, reply: Value);
    fn emulator_input(&self, token: InstanceToken, active: bool);
    fn emulator_pause_state(
        &self,
        token: InstanceToken,
        pause: bool,
        timeout: Duration,
    ) -> ApiFuture<Result<(), String>>;
    fn emulator_surface_resolution(
        &self,
        token: InstanceToken,
        index: u32,
    ) -> ApiFuture<Result<Option<[u32; 2]>, String>>;
    fn emulator_change_disc(
        &self,
        token: InstanceToken,
        index: u32,
    ) -> ApiFuture<Result<(), String>>;
    fn emulator_state_action(
        &self,
        token: InstanceToken,
        slot: u32,
        save: bool,
        timeout: Duration,
    ) -> ApiFuture<Result<(), String>>;
    fn input_configure(&self, request_id: u32, transaction: Value);
    fn controller_api_snapshot(&self) -> Value;
    fn controller_api_command(&self, command: Value) -> ApiFuture<Result<Value, String>>;
    fn input_get(&self, _index: u8) -> Option<Value> {
        None
    }
    fn controller_device_command(&self, _command: Value) -> Result<Value, String> {
        Err("controller devices are unavailable".to_owned())
    }
    /// Sees each notification as the frontend realm takes it.
    fn observe_notification(&self, _notification: &PolymerNotification) {}
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(transparent)]
pub struct InstanceToken(pub u32);

#[derive(Clone, Debug, serde::Serialize)]
#[serde(
    tag = "type",
    content = "detail",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PolymerNotification {
    SystemStatusChanged {
        network: bool,
    },
    SystemLevelChanged {
        volume: bool,
        rebind: bool,
    },
    #[cfg(target_os = "android")]
    Android(Value),
    OpenRequested(Value),
    DropActiveChanged(bool),
    InputConfigurationChanged {
        configuration: Value,
        layouts: Value,
    },
    InputConfigurationSettled {
        request_id: u64,
        result: Value,
    },
    ControllerApiStateChanged(Value),
    InputChanged {
        index: u8,
    },
    EmulatorInstance(Value),
    GameSaved {
        kind: String,
        platform: String,
        id: String,
    },
    PluginEvent(Value),
    PluginPackagesChanged,
    JobChanged(Value),
    LibraryContentChanged {
        root_binary_id: String,
    },
    LibraryMetadataChanged {
        root_binary_id: String,
        keys: Vec<String>,
    },
    LibrarySourcesChanged(Value),
    CredentialsChanged,
}

/// Cloneable native-to-JavaScript notification endpoint.
///
/// The receiver lives entirely inside the Deno extension. Native feature
/// producers retain this sender instead of reaching through the shell's DOM
/// and runtime ownership layers.
pub type PolymerNotificationSender = tokio::sync::mpsc::UnboundedSender<PolymerNotification>;

type PolymerNotificationInbox = RefCell<tokio::sync::mpsc::UnboundedReceiver<PolymerNotification>>;

fn notification_channel() -> (PolymerNotificationSender, PolymerNotificationInbox) {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    Controls::subscribe(&sender);
    (sender, RefCell::new(receiver))
}

#[op2]
#[serde]
async fn op_polymer_next_notification(state: Rc<RefCell<OpState>>) -> Option<PolymerNotification> {
    let inbox = state
        .borrow()
        .borrow::<Rc<PolymerNotificationInbox>>()
        .clone();
    let notification = poll_fn(|context| inbox.borrow_mut().poll_recv(context)).await;
    if let Some(notification) = &notification {
        let host = state.borrow().borrow::<Arc<dyn PolymerHost>>().clone();
        host.observe_notification(notification);
    }
    notification
}

host_ops! {
    #[op2]
    #[serde]
    async fn op_scraping_package_from_path(#[string] path: String) -> [serde_json::Value] =
        scrape(path);
    #[op2]
    #[serde]
    async fn op_configuration_describe(
        #[string] launchable_id: String,
        #[string] preferred_emulator: Option<String>,
    ) -> [serde_json::Value] = describe_configuration(launchable_id, preferred_emulator);
    #[op2]
    #[serde]
    async fn op_configuration_configure(
        #[string] launchable_id: String,
        #[string] emulator: String,
        #[serde] user_configuration: Option<serde_json::Value>,
    ) -> [serde_json::Value] = configure(launchable_id, emulator, user_configuration);
    #[op2]
    async fn op_configuration_select(
        #[string] launchable_id: String,
        #[string] emulator: Option<String>,
    ) -> [()] = select_emulator(launchable_id, emulator);
    #[op2]
    #[serde]
    async fn op_configuration_platforms() -> [serde_json::Value] = platform_settings();
    #[op2]
    #[serde]
    async fn op_configuration_update_platform(
        #[string] platform: String,
        #[serde] settings: PlatformSettings,
    ) -> [serde_json::Value] = update_platform_settings(platform, settings);
    #[op2]
    #[serde]
    async fn op_configuration_prepare(
        #[string] launchable_id: String,
        #[serde] request: serde_json::Value,
    ) -> [serde_json::Value] = prepare_configuration(launchable_id, request);
    #[op2]
    #[serde]
    fn op_credentials_list() -> [serde_json::Value] = credentials_list();
    #[op2]
    async fn op_credentials_login(#[string] id: String) -> [()] = credentials_login(id);
    #[op2]
    #[string]
    async fn op_plugin_pick_theme(window: u8) -> [Option<String>] = pick_theme(window);
    #[op2]
    #[serde]
    async fn op_plugin_packages(refresh: bool, #[string] owner: String) -> [serde_json::Value] = plugin_packages(refresh, owner);
    #[op2]
    async fn op_plugin_install(#[string] plugin: String) -> [()] = install_plugin(plugin);
    #[op2]
    async fn op_plugin_remove(#[string] plugin: String) -> [()] = remove_plugin(plugin);
    #[op2]
    #[serde]
    async fn op_plugin_permissions(#[string] plugin: String, archive: bool) -> [serde_json::Value] =
        plugin_permissions(plugin, archive);
    #[op2]
    #[serde]
    async fn op_plugin_import(#[string] owner: String, #[string] source: String, bundled: bool, replace: bool, #[serde] allow: serde_json::Value) -> [serde_json::Value] =
        import_package(owner, source, bundled, replace, allow);
    #[op2]
    #[serde]
    async fn op_plugin_update() -> [serde_json::Value] = update_plugins();
    #[op2]
    async fn op_plugin_set_auto_update(#[string] plugin: String, enabled: bool) -> [()] =
        set_plugin_auto_update(plugin, enabled);
    #[op2]
    async fn op_plugin_manage(window: u8, #[string] owner: String) -> [()] = manage_plugins(window, owner);
    #[op2]
    async fn op_credentials_logout(#[string] id: String) -> [()] = credentials_logout(id);
    #[op2]
    #[serde]
    async fn op_credentials_user_info(#[string] id: String) -> [serde_json::Value] =
        credentials_user_info(id);
    #[op2]
    #[serde]
    async fn op_plugin_options(#[string] plugin: String) -> [serde_json::Value] =
        plugin_options(plugin) as type_error;
    #[op2]
    async fn op_plugin_set_option(
        #[string] plugin: String,
        #[string] key: String,
        #[serde] value: serde_json::Value,
    ) -> [()] = set_plugin_option(plugin, key, value) as type_error;
    #[op2]
    #[string]
    async fn op_plugin_icon(#[string] plugin: String) -> [Option<String>] =
        plugin_icon(plugin) as type_error;
    #[op2]
    #[number]
    async fn op_plugin_cache_size(#[string] plugin: String, #[string] key: String) -> [u64] =
        plugin_cache_size(plugin, key) as type_error;
    #[op2]
    async fn op_plugin_cache_clear(#[string] plugin: String, #[string] key: String) -> [()] =
        clear_plugin_cache(plugin, key) as type_error;
    #[op2(fast)]
    fn op_prepared_filesystem_release(#[string] token: String) -> [bool] =
        release_prepared_filesystem(token);
    #[op2]
    #[serde]
    fn op_launch_conflict() -> [serde_json::Value] = launch_conflict();
    #[op2]
    async fn op_emulator_close_active(#[string] id: String, prepared: bool) -> [bool] =
        emulator_close_active(id, prepared);
    #[op2]
    async fn op_emulator_launch(token: u32, #[serde] options: serde_json::Value) -> [()] =
        emulator_launch(InstanceToken(token), options);
    #[op2(fast)]
    fn op_emulator_close(token: u32, resumable: bool) = emulator_close(InstanceToken(token), resumable);
    #[op2(fast)]
    fn op_emulator_set_volume(token: u32, volume: f64) =
        emulator_set_volume(InstanceToken(token), volume);
    #[op2(fast)]
    fn op_emulator_set_muted(token: u32, muted: bool) =
        emulator_set_muted(InstanceToken(token), muted);
    #[op2]
    fn op_emulator_text_input(token: u32, #[serde] reply: serde_json::Value) =
        emulator_text_input(InstanceToken(token), reply);
    #[op2]
    fn op_emulator_message(token: u32, #[string] name: String, #[serde] args: serde_json::Value) =
        emulator_message(InstanceToken(token), name, args);
    #[op2(fast)]
    fn op_emulator_input(token: u32, active: bool) = emulator_input(InstanceToken(token), active);
    #[op2]
    #[serde]
    async fn op_emulator_surface_resolution(token: u32, index: u32) -> [Option<[u32; 2]>] =
        emulator_surface_resolution(InstanceToken(token), index);
    #[op2]
    async fn op_emulator_change_disc(token: u32, index: u32) -> [()] =
        emulator_change_disc(InstanceToken(token), index);
    #[op2]
    async fn op_emulator_pause_state(token: u32, pause: bool, timeout_ms: u32) -> [()] =
        emulator_pause_state(
            InstanceToken(token),
            pause,
            Duration::from_millis(u64::from(timeout_ms)),
        );
    #[op2]
    async fn op_emulator_state_action(token: u32, slot: u32, save: bool, timeout_ms: u32) -> [()] =
        emulator_state_action(
            InstanceToken(token),
            slot,
            save,
            Duration::from_millis(u64::from(timeout_ms)),
        );
    #[op2]
    fn op_input_configure(request_id: u32, #[serde] transaction: serde_json::Value) =
        input_configure(request_id, transaction);
    #[op2]
    #[serde]
    async fn op_controller_api_command(#[serde] command: serde_json::Value)
        -> [serde_json::Value] = controller_api_command(command);
    #[op2]
    #[serde]
    fn op_input_get(index: u8) -> [Option<serde_json::Value>] = input_get(index);
}

#[op2]
#[serde]
fn op_machine(#[string] id: String) -> Option<consolespec::MachineSpec> {
    consolespec::MachineSpec::try_from(id.as_str()).ok()
}

#[op2]
#[serde]
fn op_plugin_list(state: &mut OpState) -> Result<serde_json::Value, JsErrorBox> {
    Ok(state.borrow::<Arc<dyn PolymerHost>>().list_plugins())
}

#[op2]
#[serde]
async fn op_plugin_invoke(
    state: Rc<RefCell<OpState>>,
    #[string] plugin: String,
    #[serde] path: Vec<String>,
    #[serde] arguments: Vec<serde_json::Value>,
) -> Result<serde_json::Value, JsErrorBox> {
    let host = state.borrow().borrow::<Arc<dyn PolymerHost>>().clone();
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        runtime.block_on(host.invoke_plugin(plugin, path, arguments))
    })
    .await
    .map_err(JsErrorBox::from_err)
}

#[op2]
#[serde]
fn op_controller_api_snapshot(state: &mut OpState) -> Result<serde_json::Value, JsErrorBox> {
    Ok(state
        .borrow::<Arc<dyn PolymerHost>>()
        .controller_api_snapshot())
}

#[op2]
#[serde]
fn op_controller_device_command(
    state: &mut OpState,
    #[serde] command: serde_json::Value,
) -> Result<serde_json::Value, JsErrorBox> {
    state
        .borrow::<Arc<dyn PolymerHost>>()
        .controller_device_command(command)
        .map_err(JsErrorBox::type_error)
}

deno_core::extension!(
    polymer_api,
    ops = [
        op_shaders_search,
        op_shaders_resolve,
        op_glsl_compile,
        op_glsl_drop,
        op_machine,
        op_scraping_package_from_path,
        op_configuration_describe,
        op_configuration_configure,
        op_configuration_prepare,
        op_configuration_select,
        op_configuration_platforms,
        op_configuration_update_platform,
        op_plugin_list,
        op_plugin_pick_theme,
        op_plugin_packages,
        op_plugin_install,
        op_plugin_import,
        op_plugin_remove,
        op_plugin_permissions,
        op_plugin_update,
        op_plugin_set_auto_update,
        op_plugin_manage,
        op_chrome_set_style,
        op_window_control,
        op_system_level,
        op_system_read,
        op_system_watch,
        op_system_status_watch,
        op_android_snapshot,
        op_android_call,
        op_credentials_list,
        op_credentials_login,
        op_credentials_logout,
        op_credentials_user_info,
        op_plugin_options,
        op_plugin_set_option,
        op_plugin_icon,
        op_plugin_cache_size,
        op_plugin_cache_clear,
        op_plugin_invoke,
        op_prepared_filesystem_release,
        op_consolestorage_platforms,
        op_consolestorage_inspect,
        op_consolestorage_recover,

        op_consolestorage_install,
        op_consolestorage_bootstrap,
        op_consolestorage_uninstall,
        op_consolestorage_plan_removal,
        op_consolestorage_list,
        op_consolestorage_supports,
        op_consolestorage_create,
        op_consolestorage_delete,
        op_consolestorage_set_label,
        op_consolestorage_fork,
        op_consolestorage_saves,
        op_consolestorage_save_history,
        op_consolestorage_save_restore,
        op_consolestorage_save_copy,
        op_consolestorage_save_delete,
        op_library_games_list,
        op_library_games_platforms,
        op_library_games_get,
        op_library_mods, op_library_games_delete,
        op_library_import_key,
        op_library_keys_list,
        op_library_keys_platforms,
        op_library_keys_licensed,
        op_library_keys_remove,
        op_library_firmware_list,
        op_library_firmware_platforms,
        op_library_launchables_add,
        op_library_launchables_find,
        op_library_launchables_delete,
        op_library_metadata_add,
        op_library_metadata_update,
        op_library_metadata_delete,
        op_library_metadata_replace,
        op_library_metadata_set,
        op_library_migration_stage,
        op_library_metadata_text,
        op_library_metadata_url,
        op_scraping_start, op_scraping_scrapers, op_contents_refresh,
        op_library_sources_list, op_library_sources_add, op_library_sources_remove, op_library_sources_scan,
        op_jobs_list, op_jobs_get, op_jobs_wait, op_jobs_cancel, op_jobs_retry, op_jobs_dismiss, op_jobs_import, op_jobs_check_updates, op_jobs_fetch_update,
        op_launch_conflict,
        op_emulator_close_active,
        op_emulator_launch,
        op_emulator_close,
        op_emulator_set_volume,
        op_emulator_set_muted,
        op_emulator_message,
        op_emulator_text_input,
        op_emulator_input,
        op_emulator_pause_state,
        op_emulator_surface_resolution,
        op_emulator_change_disc,
        op_emulator_state_action,
        op_input_configure,
        op_controller_api_snapshot,
        op_controller_api_command,
        op_input_get,
        op_controller_device_command,
        op_polymer_next_notification,
    ],
    esm_entry_point = "ext:polymer_api/99_main.js",
    esm = [dir "js",
        "00_infra.js",
        "00_package.js",
        "01_scraping.js",
        "02_plugin.js",
        "03_configuration.js",
        "04_input.js",
        "06_emulator.js",
        "07_controllers.js",
        "08_consolestorage.js",
        "09_library.js",
        "10_jobs.js",
        "11_shaders.js",
        "12_credentials.js",
        "13_chrome.js",
        "14_glsl.js",
        "15_system.js",
        "99_main.js",
    ],
    options = {
        host: Arc<dyn PolymerHost>,
        notifications: PolymerNotificationInbox,
    },
    state = |state, options| {
        state.put(crate::digest::DigestHandler(|state, source, algorithm| {
            let crate::digest::DigestSource::Uri { uri, binary } = source else {
                return Err(JsErrorBox::type_error("invalid frontend digest source"));
            };
            let host = state.borrow::<Arc<dyn PolymerHost>>().clone();
            Ok(Box::pin(async move {
                host.digest(uri, binary, algorithm)
                    .await
                    .map_err(JsErrorBox::generic)
            }))
        }));
        state.put(options.host);
        state.put(Controls::default());
        state.put(Rc::new(options.notifications));
    },
);

pub fn init(host: impl PolymerHost + 'static) -> (deno_core::Extension, PolymerNotificationSender) {
    let (sender, inbox) = notification_channel();
    (polymer_api::init(Arc::new(host), inbox), sender)
}

pub fn init_with_notifications<H: PolymerHost + 'static>(
    host: impl FnOnce(PolymerNotificationSender) -> H,
) -> (deno_core::Extension, PolymerNotificationSender) {
    let (sender, inbox) = notification_channel();
    let host = host(sender.clone());
    (polymer_api::init(Arc::new(host), inbox), sender)
}
