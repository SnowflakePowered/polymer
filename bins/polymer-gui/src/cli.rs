use clap::Parser;
use polymer_pluginhost::{loading::PluginRegistry, theme::ThemePluginInstance};
use std::{error::Error, fs};

#[derive(Parser)]
#[command(name = "polymer-gui", version, about)]
pub(crate) struct ShellArguments {
    /// Theme plugin ID (temporarily overrides localStorage selection).
    #[arg(long, value_name = "ID")]
    theme: Option<String>,

    /// Start and connect to the selected theme's development server.
    #[arg(long)]
    debug: bool,

    /// Minisign secret key that unpacked plugins attest to keyservers with. Defaults to the
    /// POLYMER_DEBUG_PRIV_KEY environment variable, which holds the key itself.
    #[arg(long, value_name = "PATH")]
    debug_priv_key: Option<std::path::PathBuf>,

    /// Choose the theme in a standalone window, then start the shell with it.
    #[arg(long)]
    pick_theme: bool,

    /// Show the setup window for WinFsp and Bluetooth adapters, even when WinFsp is installed.
    #[cfg(windows)]
    #[arg(long)]
    install_dependencies: bool,

    #[cfg(windows)]
    #[arg(long, hide = true, value_name = "PARENT_PID")]
    winfsp_installer: Option<u32>,

    #[cfg(windows)]
    #[arg(
        long,
        hide = true,
        value_name = "PARENT_PID",
        requires = "winusb_device"
    )]
    winusb_installer: Option<u32>,

    #[cfg(windows)]
    #[arg(
        long,
        hide = true,
        value_name = "PARENT_PID",
        requires = "winusb_device"
    )]
    winusb_uninstaller: Option<u32>,

    #[cfg(windows)]
    #[arg(long, hide = true, value_name = "DEVICE_ID")]
    winusb_device: Option<String>,
}

impl ShellArguments {
    pub(crate) fn pick_theme_requested() -> bool {
        Self::parse().pick_theme
    }

    #[cfg(windows)]
    pub(crate) fn dependencies_requested() -> bool {
        Self::parse().install_dependencies
    }

    #[cfg(windows)]
    pub(crate) fn elevated_task() -> Option<(u32, crate::baseui::ElevatedTask)> {
        use crate::baseui::ElevatedTask;
        let arguments = Self::try_parse().ok()?;
        let device_id = arguments.winusb_device.unwrap_or_default();
        let winusb = arguments.winusb_installer.map(|parent| {
            (
                parent,
                ElevatedTask::InstallWinUsb {
                    device_id: device_id.clone(),
                },
            )
        });
        let removal = arguments
            .winusb_uninstaller
            .map(|parent| (parent, ElevatedTask::RemoveWinUsb { device_id }));
        arguments
            .winfsp_installer
            .map(|parent| (parent, ElevatedTask::InstallWinFsp))
            .or(winusb)
            .or(removal)
    }

    pub(crate) fn discover_plugins(
        directories: &polymer_library::Directories,
    ) -> Result<PluginRegistry, Box<dyn Error>> {
        let plugins = PluginRegistry::new();
        let index = polymer_distribution::Index::read(&directories.plugin_index()).unwrap_or_else(
            |error| {
                eprintln!("polymer: could not read the plugin index: {error}");
                polymer_distribution::Index::default()
            },
        );
        for (path, error) in &index.rejected {
            eprintln!(
                "polymer: skipping plugin index entry {}: {error}",
                path.display()
            );
        }
        let search_paths = [
            std::env::current_dir()?.join("plugins"),
            directories.packages(),
        ];
        for (path, error) in plugins.discover(&search_paths, &index) {
            eprintln!("polymer: skipping plugin {}: {error}", path.display());
        }
        Ok(plugins)
    }
}

pub struct ShellOptions {
    pub debug: bool,
    pub theme: crate::theme::SelectedTheme,
    pub plugins: PluginRegistry,
    pub directories: polymer_library::Directories,
    pub local_storage: Option<polymer_deno::webstorage::LocalStorage>,
    pub library: Option<polymer_runtime::LibraryService>,
    pub jobs: Option<std::sync::Arc<polymer_library::jobs::JobStore>>,
    pub credentials: std::sync::Arc<polymer_pluginhost::credentials::CredentialState>,
}

pub async fn parse() -> Result<ShellOptions, Box<dyn Error>> {
    let arguments = ShellArguments::parse();
    if arguments.debug {
        dotenvy::dotenv().ok();
    }
    if let Some(path) = &arguments.debug_priv_key {
        polymer_pluginhost::secrets::SecretState::global().set_debug_key(fs::read_to_string(path)?);
    }
    let directories = polymer_library::Directories::discover()?;
    let plugins = ShellArguments::discover_plugins(&directories)?;
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent);
    for directory in workspace
        .and_then(|workspace| fs::read_dir(workspace.join("packages")).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
    {
        let name = fs::read(directory.join("jsr.json"))
            .ok()
            .and_then(|manifest| serde_json::from_slice::<serde_json::Value>(&manifest).ok())
            .and_then(|manifest| manifest.get("name")?.as_str().map(str::to_owned));
        if let Some(name) = name {
            plugins.override_jsr(name, directory);
        }
    }
    let local_storage = match polymer_deno::webstorage::LocalStorage::open(&directories).await {
        Ok(storage) => Some(storage),
        Err(error) => {
            eprintln!("polymer: could not open local storage: {error}");
            None
        }
    };
    let jobs = match polymer_library::jobs::JobStore::open(directories.jobs_database()).await {
        Ok(jobs) => Some(jobs),
        Err(error) => {
            eprintln!("polymer: could not open jobs database: {error}");
            None
        }
    };
    let credentials = std::sync::Arc::new(polymer_pluginhost::credentials::CredentialState::new(
        directories.credentials(),
    ));
    let library = match &jobs {
        Some(jobs) => match polymer_runtime::LibraryService::open_with_plugins(
            &directories,
            plugins.clone(),
            jobs.clone(),
            credentials.clone(),
        )
        .await
        {
            Ok(library) => Some(library),
            Err(error) => {
                eprintln!("polymer: could not open games library: {error}");
                None
            }
        },
        None => None,
    };
    let saved_theme = saved_theme(local_storage.as_ref()).await;
    let theme = select_theme(&plugins, arguments.theme.as_deref(), saved_theme.as_deref())?;
    let storage = directories.theme_storage(theme.id());
    let theme = crate::theme::SelectedTheme::new(theme, arguments.debug, storage);
    Ok(ShellOptions {
        debug: arguments.debug,
        theme,
        plugins,
        directories,
        local_storage,
        library,
        jobs,
        credentials,
    })
}

async fn saved_theme(storage: Option<&polymer_deno::webstorage::LocalStorage>) -> Option<String> {
    let storage = storage?;
    match storage.get_item(crate::theme::STORAGE_KEY).await {
        Ok(theme) => theme,
        Err(error) => {
            eprintln!("polymer: could not read saved theme selection: {error}");
            None
        }
    }
}

fn select_theme(
    plugins: &PluginRegistry,
    requested: Option<&str>,
    saved: Option<&str>,
) -> Result<std::sync::Arc<dyn ThemePluginInstance>, Box<dyn Error>> {
    if let Some(requested) = requested {
        if requested.is_empty()
            || !requested
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(format!("invalid theme plugin ID '{requested}'").into());
        }
        return plugins
            .plugin::<dyn ThemePluginInstance>(requested)
            .ok_or_else(|| format!("plugin '{requested}' is not a loaded theme plugin").into());
    }
    if let Some(saved) = saved.filter(|saved| !saved.is_empty()) {
        if let Some(theme) = plugins.plugin::<dyn ThemePluginInstance>(saved) {
            return Ok(theme);
        }
        eprintln!("polymer: saved theme '{saved}' is unavailable; using the first loaded theme");
    }
    plugins
        .plugins::<dyn ThemePluginInstance>()
        .into_iter()
        .next()
        .ok_or_else(|| "no theme plugins are loaded".into())
}
