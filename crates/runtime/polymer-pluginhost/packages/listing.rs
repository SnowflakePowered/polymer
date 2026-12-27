use crate::plugin::{HostApi, PluginInstance};
use polymer_distribution::{IndexEntry, PluginHeader, PluginListing, Release};
use polymer_pluginmanifest::{PackageSource, PluginPermission};
use std::path::Path;

/// What a user can do with a plugin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageAction {
    Install,
    Update,
    EnableAutoUpdate,
    DisableAutoUpdate,
    Remove,
}

impl PackageAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Update => "Update",
            Self::EnableAutoUpdate => "Turn on automatic updates",
            Self::DisableAutoUpdate => "Turn off automatic updates",
            Self::Remove => "Remove",
        }
    }

    pub fn progress(self) -> &'static str {
        match self {
            Self::Install => "Installing",
            Self::Update => "Updating",
            Self::EnableAutoUpdate => "Turning on automatic updates for",
            Self::DisableAutoUpdate => "Turning off automatic updates for",
            Self::Remove => "Removing",
        }
    }
}

/// Where an image of a plugin or resource is read from.
#[derive(Clone, Debug)]
pub enum PackageIcon {
    /// A file in a loaded plugin's package.
    Packaged(PackageSource, String),
    /// The address in the plugin index or resource catalog.
    Published(String),
}

impl serde::Serialize for PackageIcon {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Published(url) if url.starts_with("https://") => serializer.serialize_str(url),
            _ => serializer.serialize_none(),
        }
    }
}

/// A plugin that is installed, loaded, or published by a repository in the plugin index.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageListing {
    pub kind: &'static str,
    pub owner: Option<String>,
    pub category: Option<String>,
    pub resource_id: Option<String>,
    pub update_available: bool,
    pub executable: bool,
    pub has_resources: bool,
    pub can_import: bool,
    pub managed: bool,
    pub id: String,
    pub name: String,
    pub class: String,
    pub description: Option<String>,
    pub authors: Vec<String>,
    pub homepage: Option<String>,
    pub icon: Option<PackageIcon>,
    /// Addresses of screenshots, on hosts the owner may reach.
    pub images: Vec<String>,
    pub metadata: Option<serde_json::Value>,
    /// The `owner/name` repository publishing the plugin, once the index has been fetched.
    pub repository: Option<String>,
    pub official: bool,
    /// The newest release this version of Polymer can load.
    pub latest: Option<String>,
    pub installed: Option<String>,
    /// The version running now, or `None` when the installed one could not be loaded.
    pub loaded: Option<String>,
    /// Loaded from outside the package directory, so never installed, updated or removed.
    pub external: bool,
    /// Whether new releases install by themselves.
    pub auto_update: bool,
    /// What the newest release asks for that the installed one does not. Such a release is not
    /// installed automatically.
    pub new_permissions: Vec<PluginPermission>,
}

impl PackageListing {
    pub(super) fn new(id: &str, class: &str) -> Self {
        Self {
            kind: "plugin",
            owner: None,
            category: None,
            resource_id: None,
            update_available: false,
            executable: false,
            has_resources: false,
            can_import: false,
            managed: true,
            id: id.to_owned(),
            name: id.to_owned(),
            class: class.to_owned(),
            description: None,
            authors: Vec::new(),
            homepage: None,
            icon: None,
            images: Vec::new(),
            metadata: None,
            repository: None,
            official: false,
            latest: None,
            installed: None,
            loaded: None,
            external: false,
            auto_update: true,
            new_permissions: Vec::new(),
        }
    }

    pub(super) fn from_loaded(plugin: &dyn PluginInstance, packages: &Path) -> Self {
        let meta = plugin.meta();
        let source = plugin.module_loader().source();
        let managed = matches!(
            source,
            PackageSource::Archive(archive) if archive.path().starts_with(packages)
        );
        Self {
            name: meta.name.clone().unwrap_or_else(|| plugin.id().to_owned()),
            description: meta.description.clone(),
            authors: meta.author.iter().cloned().collect(),
            icon: meta
                .icon
                .as_deref()
                .and_then(|icon| PackageSource::relative(icon).ok())
                .map(|icon| PackageIcon::Packaged(source.clone(), icon)),
            loaded: Some(plugin.version().to_owned()),
            external: !managed,
            managed,
            has_resources: plugin.manifest()["plugin"]["resources"] == true,
            ..Self::new(plugin.id(), plugin.class())
        }
    }

    pub(super) fn from_installed(header: &PluginHeader) -> Self {
        Self::new(&header.id, &header.class)
    }

    pub(super) fn from_published(entry: &IndexEntry, listing: &PluginListing) -> Self {
        let mut package = Self::new(&listing.id, &listing.class);
        package.publish(entry, listing);
        package
    }

    pub(super) fn publish(&mut self, entry: &IndexEntry, listing: &PluginListing) {
        self.name.clone_from(&listing.name);
        self.description = Some(listing.description.clone());
        self.authors.clone_from(&listing.authors);
        self.homepage.clone_from(&listing.homepage);
        if !matches!(self.icon, Some(PackageIcon::Packaged(..))) {
            self.icon = listing.icon.clone().map(PackageIcon::Published);
        }
        self.repository = Some(entry.repo.clone());
        self.official = entry.official;
        self.latest = Self::newest(listing).map(|release| release.version.to_string());
    }

    pub(super) fn newest(listing: &PluginListing) -> Option<&Release> {
        let host = HostApi::for_class(&listing.class);
        listing
            .release
            .iter()
            .filter(|release| !release.yanked && release.api.matches(host))
            .max_by(|left, right| left.version.cmp(&right.version))
    }

    pub fn updatable(&self) -> bool {
        self.update_available
    }

    /// Whether an update is available that is not known to ask for new permissions.
    pub fn updates_unattended(&self) -> bool {
        self.updatable() && self.new_permissions.is_empty()
    }

    /// The actions that apply to the plugin, most likely first.
    pub fn actions(&self) -> Vec<PackageAction> {
        if self.external {
            return Vec::new();
        }
        if self.owner.is_some() && self.latest.is_none() {
            return vec![PackageAction::Remove];
        }
        let toggle = if self.auto_update {
            PackageAction::DisableAutoUpdate
        } else {
            PackageAction::EnableAutoUpdate
        };
        match (&self.installed, self.updatable(), &self.latest) {
            (Some(_), true, _) => vec![PackageAction::Update, toggle, PackageAction::Remove],
            (Some(_), false, _) => vec![toggle, PackageAction::Remove],
            (None, _, Some(_)) => vec![PackageAction::Install],
            (None, _, None) => Vec::new(),
        }
    }

    pub fn status(&self) -> String {
        if let Some(owner) = &self.owner {
            let state = match (&self.installed, &self.latest) {
                (Some(_), Some(version)) if self.updatable() => format!("{version} available"),
                (Some(version), _) => format!("{version} installed"),
                (_, Some(version)) => version.clone(),
                _ => "Unavailable".into(),
            };
            let executable = if self.executable {
                " · Native code"
            } else {
                ""
            };
            return format!("{owner} · {state}{executable}");
        }
        match (&self.installed, &self.latest) {
            _ if self.external => "Loaded from a plugin folder".to_owned(),
            (Some(installed), Some(latest))
                if self.updatable() && !self.new_permissions.is_empty() =>
            {
                format!("\u{26a0} v{installed}, v{latest} asks for new permissions")
            }
            (Some(installed), Some(latest)) if self.updatable() => {
                format!("v{installed}, v{latest} available")
            }
            (Some(installed), _) if self.loaded.is_none() => {
                format!("v{installed} installed but could not be loaded")
            }
            (Some(installed), _) => format!("v{installed} installed"),
            (None, Some(latest)) => format!("v{latest}"),
            (None, None) => "No compatible release".to_owned(),
        }
    }

    /// Where the plugin sorts: updates, then installed, then available, then external.
    pub(super) fn rank(&self) -> u8 {
        match () {
            () if self.external => 3,
            () if self.updatable() => 0,
            () if self.installed.is_some() || self.loaded.is_some() => 1,
            () => 2,
        }
    }
}
