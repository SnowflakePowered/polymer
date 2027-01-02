use polymer_consolestorage::installable::DepotType;
use polymer_consolestorage::{
    TitleMount,
    installable::InPlaceTitle,
    keys::{KeyQuery, KeyReader},
    nand::VirtualNand,
    savegame::Package,
};
use polymer_library::LaunchableUri;
use polymer_library::{AddonSource, LibrarySource};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddonSelection {
    update: Option<UpdateChoice>,
    #[serde(default)]
    disabled_dlc: BTreeSet<String>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum UpdateChoice {
    Version(u32),
    Enabled(bool),
}

impl AddonSelection {
    fn accepts(&self, source: &AddonSource) -> Result<bool, String> {
        match source.addon.kind {
            DepotType::AppUpdate => match self.update.as_ref() {
                None => Ok(true),
                Some(UpdateChoice::Enabled(false)) => Ok(false),
                Some(UpdateChoice::Enabled(true)) => {
                    Err("Expected an update version or false".into())
                }
                Some(UpdateChoice::Version(version)) => Ok(*version == source.addon.version),
            },
            DepotType::AppContent => Ok(!self
                .disabled_dlc
                .iter()
                .any(|id| id.eq_ignore_ascii_case(&source.addon.id))),
            _ => Ok(false),
        }
    }

    fn resolve(
        &self,
        platform: &str,
        mut sources: Vec<AddonSource>,
        digest: &str,
    ) -> Result<Vec<Value>, String> {
        let mut addons = Vec::new();
        let mut selected = BTreeSet::new();
        sources.sort_by_key(|source| {
            (
                std::cmp::Reverse(source.addon.version),
                source.digest != digest,
            )
        });
        let mut members = BTreeMap::<&str, BTreeSet<(&str, u32)>>::new();
        for source in &sources {
            members
                .entry(&source.digest)
                .or_default()
                .insert((&source.addon.id, source.addon.version));
        }
        for source in &sources {
            let a = &source.addon;
            if !self.accepts(source)? || LibrarySource::stamp([source.host.clone()]) != source.stamp
            {
                continue;
            }
            let slot = if a.kind == DepotType::AppUpdate {
                "update"
            } else {
                a.id.as_str()
            };
            if !selected.insert(slot.to_owned()) {
                continue;
            }
            addons.push(Self::file_addon(
                source,
                platform,
                digest,
                &members[source.digest.as_str()],
            )?);
        }
        if let Some(bundled) = members.get(digest)
            && addons.iter().filter(|item| item["bundled"] == true).count() != bundled.len()
        {
            return Err("The base package contains add-ons that cannot be excluded. Use a base-only package for this selection.".into());
        }
        if matches!(self.update, Some(UpdateChoice::Version(_))) && !selected.contains("update") {
            return Err(
                "The selected game update is unavailable. Rescan or choose another version.".into(),
            );
        }
        Ok(addons)
    }

    fn file_addon(
        source: &AddonSource,
        platform: &str,
        digest: &str,
        components: &BTreeSet<(&str, u32)>,
    ) -> Result<Value, String> {
        let a = &source.addon;
        if a.kind == DepotType::AppUpdate
            && components
                .iter()
                .any(|(id, version)| *id == a.id && *version != a.version)
        {
            return Err(
                "This package contains multiple update versions. Use a separate update package."
                    .into(),
            );
        }
        let extension =
            polymer_consolestorage::installable::FileTitle::extension(platform, &source.host)
                .map_err(|e| e.to_string())?;
        Ok(json!({
            "extension": extension,
            "id":a.id, "version":a.version.to_string(), "depotType":a.kind,
            "member":a.member, "source":source.host, "digest":source.digest,
            "bundled":digest==source.digest,
            "components":components.len()
        }))
    }
}

pub(crate) struct LaunchAddons<'a> {
    selection: AddonSelection,
    catalog: Option<&'a polymer_library::GameCatalog>,
    console: &'a str,
    device: Option<&'a str>,
    title: Option<String>,
    launched: Option<(String, std::path::PathBuf)>,
    package: Option<Package>,
}

impl<'a> LaunchAddons<'a> {
    pub(crate) async fn new(
        catalog: Option<&'a polymer_library::GameCatalog>,
        console: &'a str,
        arguments: &Value,
        base: Option<&polymer_scraping::Package>,
        keys: &dyn KeyReader,
        default_device: Option<(&'a str, polymer_library::StorageKind)>,
    ) -> Result<Self, String> {
        let uri = base.map(|package| &package.uri);
        let title_id = match (base, default_device) {
            (Some(metadata), Some((_, polymer_library::StorageKind::Nand)))
                if metadata.title_id.is_none() =>
            {
                Self::title_id(keys, &metadata.uri).await
            }
            _ => base.and_then(|metadata| metadata.title_id.clone()),
        };
        Ok(Self {
            selection: arguments
                .get("addonSelection")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default(),
            catalog,
            console,
            device: default_device.map(|(device, _)| device),
            title: uri
                .and_then(LaunchableUri::install_path)
                .and_then(|install_path| InPlaceTitle::title_at(console, install_path)),
            launched: match uri {
                Some(LaunchableUri::Mounted(mounted)) => {
                    Some((mounted.install_path.clone(), mounted.host.clone()))
                }
                _ => None,
            },
            package: base.map(|metadata| {
                Package::new(metadata.serial.clone(), title_id)
                    .with_binary_digest(metadata.binary_digest.clone())
            }),
        })
    }

    async fn title_id(keys: &dyn KeyReader, uri: &LaunchableUri) -> Option<String> {
        let path = uri.binary_path().ok()?;
        let query = KeyQuery {
            namespace: Some("content".to_owned()),
            title_id: None,
        };
        let mut discs = Vec::new();
        for description in keys.list(&query).await.ok()? {
            if description.title_id.is_none()
                && let Ok(record) = keys.read(&description.identity).await
            {
                discs.push(record.bytes);
            }
        }
        tokio::task::spawn_blocking(move || {
            polymer_scraping::Package::title_id_with_keys(&path, &discs)
        })
        .await
        .ok()
        .flatten()
    }

    pub(crate) async fn resolve(
        &self,
        name: &str,
        nand: &dyn VirtualNand,
    ) -> Result<(Vec<TitleMount>, Vec<Value>), String> {
        if self.device != Some(name) {
            return Ok((Vec::new(), self.installed(nand, name, &[]).await));
        }
        let title = self.title.clone().or_else(|| {
            self.package
                .as_ref()
                .and_then(|package| nand.addon_title(package))
        });
        let (rows, sources) = match (self.catalog, title) {
            (Some(catalog), Some(title)) => (
                catalog
                    .mounted_titles(self.console, &title)
                    .await
                    .map_err(|e| e.to_string())?,
                catalog
                    .package_addons(self.console, &title)
                    .await
                    .map_err(|e| e.to_string())?,
            ),
            _ => (Vec::new(), Vec::new()),
        };
        let mounts = rows
            .into_iter()
            .map(|row| (row.install_path, row.host))
            .chain(self.launched.clone())
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .map(|(install_path, host)| TitleMount { install_path, host })
            .collect::<Vec<_>>();
        let mut addons = self.installed(nand, name, &mounts).await;
        let digest = self
            .package
            .as_ref()
            .and_then(Package::binary_digest)
            .unwrap_or_default();
        addons.extend(self.selection.resolve(self.console, sources, digest)?);
        Ok((mounts, addons))
    }

    async fn installed(
        &self,
        nand: &dyn VirtualNand,
        name: &str,
        mounts: &[TitleMount],
    ) -> Vec<Value> {
        let Some(package) = &self.package else {
            return Vec::new();
        };
        nand.addons(package, mounts)
            .await
            .inspect_err(|error| tracing::warn!(%error, "could not list installed add-ons"))
            .unwrap_or_default()
            .into_iter()
            .map(|addon| {
                serde_json::json!({
                    "id": addon.id,
                    "depotType": addon.depot_type,
                    "version": addon.version,
                    "installed": { "device": name, "path": addon.path },
                })
            })
            .collect()
    }
}
