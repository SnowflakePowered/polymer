mod addons;
mod packs;

pub(crate) use addons::LaunchAddons;
use serde_json::{Value, json};

pub(crate) struct PendingMod {
    pub task: polymer_consolestorage::installable::ModPreparation,
    pub title: String,
    pub root: std::sync::Arc<tempfile::TempDir>,
    pub resource: String,
}

#[derive(Default)]
pub struct LaunchContent {
    pub(crate) selection: Option<Value>,
    pub(crate) resume_disabled: bool,
    pub(crate) addons: Vec<Value>,
    pub(crate) mods: Vec<Value>,
    pub(crate) codes: Vec<Value>,
    pub(crate) pending: std::collections::BTreeMap<String, Vec<PendingMod>>,
    pub(crate) layers:
        std::collections::BTreeMap<String, Vec<polymer_consolestorage::nand::ModLayer>>,
}

impl LaunchContent {
    fn fingerprint(&self) -> Option<String> {
        if self.addons.is_empty() {
            return None;
        }
        let mut identities = self
            .addons
            .iter()
            .map(|addon| match addon.get("digest") {
                Some(digest) => json!([addon["id"], addon["version"], digest]),
                None => addon.clone(),
            })
            .collect::<Vec<_>>();
        identities.sort_by_cached_key(Value::to_string);
        let bytes = serde_json::to_vec(&identities).expect("add-on identities are JSON");
        Some(blake3::hash(&bytes).to_hex().to_string())
    }

    pub fn bind(self, args: &mut Value) {
        let Some(arguments) = args.as_object_mut() else {
            return;
        };
        arguments.remove("addonSelection");
        arguments.remove("contentFingerprint");
        arguments.remove("__game");
        arguments.remove("__discs");
        let key = arguments.remove("__variant");
        let steps = arguments.remove("__steps");
        let mut fingerprint = self.fingerprint();
        if steps.is_some() || !self.mods.is_empty() || !self.codes.is_empty() {
            let bytes = json!([
                "polymer:resume:v1",
                key,
                steps,
                fingerprint,
                self.mods,
                self.codes,
                self.selection
            ])
            .to_string();
            fingerprint = Some(blake3::hash(bytes.as_bytes()).to_hex().to_string());
        }
        if let Some(fingerprint) = fingerprint {
            arguments.insert("contentFingerprint".into(), fingerprint.into());
        }
        arguments.insert("mods".into(), Value::Array(self.mods));
        arguments.insert("codes".into(), Value::Array(self.codes));
        arguments.insert("addons".into(), Value::Array(self.addons));
    }
}
