use polymer_consolestorage::installable::DepotType;
use polymer_library::{AddonSource, LibrarySource};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AddonSelection {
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

    pub(crate) fn resolve(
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

    pub(crate) fn bind(addons: Vec<Value>, args: &mut Value) {
        let Some(arguments) = args.as_object_mut() else {
            return;
        };
        arguments.remove("addonSelection");
        arguments.remove("contentFingerprint");
        if !addons.is_empty() {
            let mut identities = addons
                .iter()
                .map(|addon| {
                    if let Some(digest) = addon.get("digest") {
                        json!([addon["id"], addon["version"], digest])
                    } else {
                        addon.clone()
                    }
                })
                .collect::<Vec<_>>();
            identities.sort_by_cached_key(Value::to_string);
            let bytes = serde_json::to_vec(&identities).unwrap();
            args["contentFingerprint"] = blake3::hash(&bytes).to_hex().to_string().into();
        }
        args["addons"] = Value::Array(addons);
    }
}
