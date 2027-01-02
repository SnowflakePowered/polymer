use super::FrontendServices;
use polymer_scraping::Package;
use serde_json::Value;

impl FrontendServices {
    /// Bind only launch entries, leaving configuration and other plugin data alone.
    pub(super) async fn prepare_launch_packages(
        mut arguments: Vec<Value>,
        catalog: Option<&polymer_library::GameCatalog>,
    ) -> Result<Vec<Value>, String> {
        if let Some(args) = arguments.first_mut() {
            Self::resolve_content(args, catalog).await?;
        }
        tokio::task::spawn_blocking(move || {
            let Some(argument) = arguments.first_mut() else {
                return Ok(arguments);
            };
            let argument = argument
                .as_object_mut()
                .ok_or("onLaunch requires an argument object")?;
            let index = argument
                .get("initialDiscIndex")
                .map_or(Some(0), Value::as_u64)
                .and_then(|index| usize::try_from(index).ok())
                .ok_or("initialDiscIndex must be a nonnegative integer")?;
            let discs = argument
                .get_mut("launchSet")
                .and_then(Value::as_array_mut)
                .ok_or("onLaunch requires a launchSet array")?;
            if index >= discs.len() {
                return Err("initialDiscIndex is outside the launch set".to_owned());
            }
            for disc in discs.iter_mut() {
                Self::prepare_launch_entry(disc)?;
            }
            Ok(arguments)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn resolve_content(
        args: &mut Value,
        catalog: Option<&polymer_library::GameCatalog>,
    ) -> Result<(), String> {
        let object = args.as_object_mut().ok_or("invalid launch arguments")?;
        object.remove("__variant");
        object.remove("__steps");
        object.remove("__game");
        object.remove("__discs");
        let discs = object
            .get_mut("launchSet")
            .and_then(Value::as_array_mut)
            .ok_or("missing launch set")?;
        let mut registered = std::collections::HashSet::new();
        let mut game = None;
        let mut chain = Vec::new();
        let mut root = None;
        let mut key = None;
        for disc in discs.iter_mut() {
            let Some(id) = disc.get("launchableId").and_then(Value::as_str) else {
                continue;
            };
            let catalog = catalog.ok_or("library unavailable")?;
            let id = uuid::Uuid::parse_str(id).map_err(|e| e.to_string())?;
            let launch = catalog.launchable(id).await.map_err(|e| e.to_string())?;
            if !registered.insert(launch.binary_id) {
                return Err("duplicate launch disc".into());
            }
            let group = launch
                .identified
                .parent_binary_id
                .unwrap_or(launch.binary_id);
            if game.replace(group).is_some_and(|prev| prev != group) {
                return Err("mixed game roots".into());
            }
            let info = catalog
                .variant(launch.binary_id)
                .await
                .map_err(|e| e.to_string())?;
            let package = Package::prepare_registered(launch, catalog)
                .await
                .map_err(|e| e.to_string())?;
            if disc["package"]["binaryDigest"] != package.binary_digest
                || disc["package"]["uri"] != serde_json::json!(package.uri)
            {
                return Err("game changed since configuration".into());
            }
            *disc = package.launch_entry();
            let Some(info) = info else { continue };
            if root
                .replace(info.root)
                .is_some_and(|prior| prior != info.root)
            {
                return Err("mixed variant roots".into());
            }
            chain.push(serde_json::json!([
                info.chain,
                package.binary_digest,
                info.binary_id
            ]));
            key = Some(info.save_key);
        }
        let count = discs.len();
        if !registered.is_empty() && registered.len() != count {
            return Err("mixed registered and unregistered discs".into());
        }
        args["__game"] = serde_json::json!(game);
        if let Some(key) = key {
            if chain.len() != count {
                return Err("mixed base and variant discs".into());
            }
            args["__variant"] = key.into();
            args["__discs"] = Value::Array(
                chain
                    .iter_mut()
                    .map(|v| v.as_array_mut().unwrap().pop().unwrap())
                    .collect(),
            );
            args["__steps"] = Value::Array(chain);
        }
        Ok(())
    }

    fn prepare_launch_entry(entry: &mut Value) -> Result<(), String> {
        let Some(value) = entry
            .get("package")
            .filter(|value| value.get("uri").is_some())
        else {
            return Ok(());
        };
        let mut package: Package =
            serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
        package
            .prepare_launch()
            .map_err(|error| error.to_string())?;
        if let polymer_library::LaunchableUri::File(path) = &package.uri
            && let Some(extension) =
                polymer_consolestorage::installable::FileTitle::extension(&package.platform, path)
                    .map_err(|e| e.to_string())?
            && !path
                .extension()
                .is_some_and(|name| name.eq_ignore_ascii_case(extension))
        {
            let name = format!("game.{extension}");
            package.filename = name.clone();
            package.bundle = Some(polymer_scraping::LaunchBundle {
                revision: package.binary_digest.clone(),
                entrypoint: name.clone(),
                files: vec![polymer_scraping::LaunchFile {
                    name,
                    uri: Some(package.uri.clone()),
                    text: None,
                }],
            });
        }
        if let (Some(entry), Value::Object(launch)) =
            (entry.as_object_mut(), package.launch_entry())
        {
            entry.extend(launch);
        }
        Ok(())
    }
}
