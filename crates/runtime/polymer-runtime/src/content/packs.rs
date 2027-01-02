use super::LaunchContent;
use polymer_consolestorage::installable::{ModDepots, ModMount};
use polymer_library::GameCatalog;
use polymer_pluginhost::filesystem::StorageFactories;
use polymer_vfs::{ManifestVolume, OverlayFactory};
use serde_json::{Value, json};
use std::sync::Arc;

impl LaunchContent {
    pub(crate) async fn packs(
        &mut self,
        catalog: Option<&GameCatalog>,
        args: &Value,
        storage: &mut StorageFactories,
        hardcore: bool,
    ) -> Result<(), String> {
        let (Some(catalog), Some(game)) = (catalog, args.get("__game").and_then(Value::as_str))
        else {
            return Ok(());
        };
        let game = uuid::Uuid::parse_str(game).map_err(|e| e.to_string())?;
        for (index, id) in args["__discs"].as_array().into_iter().flatten().enumerate() {
            let binary = serde_json::from_value(id.clone()).map_err(|e| e.to_string())?;
            if let Some((path, overlay)) = catalog
                .patch_overlay(binary)
                .await
                .map_err(|e| e.to_string())?
            {
                if storage.files.contains_key(&path) {
                    return Err("ambiguous data track shared by patched discs".into());
                }
                storage.files.insert(
                    path,
                    Arc::new(polymer_vfs::PatchedFileFactory(Arc::new(overlay))),
                );
            }
            let info = catalog
                .variant(binary)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("missing variant")?;
            if args["__steps"][index][0] != info.chain || info.root != game {
                return Err("variant changed during launch".into());
            }
        }
        let views = catalog.pack_views(game).await.map_err(|e| e.to_string())?;
        for (i, view) in views.into_iter().enumerate() {
            let resource = format!("content:{i}");
            self.mods.push(json!({"entrypoint":view.entrypoint,"format":view.format,"title":view.title,"resource":resource,"required":view.required,"revision":view.revision,"overrides":view.overrides,"options":view.options}));
            let root = match view.root {
                polymer_library::games::PackRoot::File(path) => {
                    self.mods[i]["source"] = json!(path);
                    continue;
                }
                polymer_library::games::PackRoot::Directory(root) => root,
            };
            let depot = ModDepots::get(&view.format);
            match depot.and_then(|spec| spec.mount(&view.title, &root, &view.hidden)) {
                Some(ModMount::Prepare(task)) => {
                    self.pending
                        .entry(task.device.into())
                        .or_default()
                        .push(super::PendingMod {
                            task,
                            title: view.title,
                            root,
                            resource,
                        });
                    continue;
                }
                Some(ModMount::Layer {
                    device,
                    layer,
                    prefix,
                }) => {
                    self.layers.entry(device.into()).or_default().push(layer);
                    let Some(prefix) = prefix else {
                        self.mods[i]["device"] = json!(device);
                        continue;
                    };
                    let uri: polymer_library::LaunchableUri =
                        serde_json::from_value(args["launchSet"][0]["package"]["uri"].clone())
                            .map_err(|e| e.to_string())?;
                    if let polymer_library::LaunchableUri::File(base) = uri {
                        if !base.is_dir() {
                            return Err("a directory overlay requires an extracted disc".into());
                        }
                        storage.overlays.insert(
                            base.clone(),
                            Arc::new(OverlayFactory {
                                base,
                                upper: root.clone(),
                                prefix: prefix.into(),
                                hidden: view.hidden,
                            }),
                        );
                    }
                }
                None => {}
            }
            storage
                .directories
                .insert(resource, Arc::new(ManifestVolume::new(root)));
        }
        let codes = catalog.codes(game).await.map_err(|e| e.to_string())?;
        self.codes = codes
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["enabled"] == true && (!hardcore || c["hardcore"] == "allowed"))
            .cloned()
            .collect();
        Ok(())
    }
}
