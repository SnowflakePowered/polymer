use polymer_library::{
    Directories, GameCatalog, IdentifiedLaunchable, ImportOrigin, LaunchableUri, MetadataInput,
    MetadataInputData, MetadataValue,
    games::{ModBinding, ModCommand, PackRoot},
};
use polymer_pluginhost::loading::PluginRegistry;
use serde_json::json;
use std::{fs, path::Path};

#[tokio::test]
async fn prebuilt_textures_bind_by_internal_name_and_keep_the_original_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let registry = PluginRegistry::new();
    registry
        .load(Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/retroarch"))
        .unwrap();
    let formats = registry.mod_formats();
    let catalog = GameCatalog::open_local(&Directories::rooted(root, root))
        .await
        .unwrap();
    let mut bindings = Vec::new();
    let mut paths = Vec::new();
    for (name, ext) in [("RACER", "hts"), ("RACER", "htc"), ("OTHER", "hts")] {
        let path = root.join(format!("{name}_HIRESTEXTURES.{ext}"));
        let file = fs::File::create(&path).unwrap();
        file.set_len(9 * 1024 * 1024).unwrap();
        drop(file);
        let imported = catalog
            .import_content(&path, None, &formats)
            .await
            .unwrap()
            .unwrap();
        let item = &imported["mods"][0];
        assert_eq!(item["format"], format!("gliden64.{ext}"));
        bindings.push(ModBinding {
            mod_id: serde_json::from_value(item["id"].clone()).unwrap(),
            enabled: true,
            options: json!({}),
        });
        paths.push(path);
    }
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(root.join("game.z64")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [7; 32],
                serial: None,
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "NINTENDO_N64".into(),
            },
            vec![(
                "seed".into(),
                vec![MetadataInput {
                    key: "package.internalname".into(),
                    source: "test".into(),
                    data: MetadataInputData::Scalar {
                        value: MetadataValue::String("RACER".into()),
                    },
                }],
            )],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let ids = catalog
        .mods(ModCommand::Compatible { base: base.id })
        .await
        .unwrap();
    assert_eq!(ids.as_array().unwrap().len(), 2);
    assert!(!ids.as_array().unwrap().contains(&json!(bindings[2].mod_id)));
    let game = base.binary_id;
    for (binding, path) in bindings.iter().zip(&paths).take(2) {
        catalog
            .mods(ModCommand::SetStack {
                game,
                bindings: vec![ModBinding {
                    mod_id: binding.mod_id,
                    enabled: true,
                    options: json!({}),
                }],
            })
            .await
            .unwrap();
        let views = catalog.pack_views(game).await.unwrap();
        assert!(matches!(&views[0].root, PackRoot::File(source) if source == path));
    }
    assert!(
        catalog
            .mods(ModCommand::SetStack {
                game,
                bindings: bindings.into_iter().take(2).collect()
            })
            .await
            .is_err()
    );
    assert_eq!(
        catalog.pack_views(game).await.unwrap()[0].root.path(),
        paths[1]
    );
    fs::write(&paths[1], b"changed").unwrap();
    assert!(catalog.pack_views(game).await.is_err());
    fs::remove_file(&paths[1]).unwrap();
    assert!(catalog.pack_views(game).await.is_err());
}

#[test]
fn shared_formats_require_identical_declarations_across_emulators() {
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins");
    let registry = PluginRegistry::new();
    for name in [
        "retroarch",
        "dolphin",
        "duckstation",
        "pcsx2",
        "azahar",
        "cemu",
        "ryubing",
        "eden",
        "rpcs3",
        "ppsspp",
    ] {
        registry.load(plugins.join(name)).unwrap();
    }
    let original = plugins.join("retroarch");
    let copy = tempfile::tempdir().unwrap();
    for name in [
        "config/input.toml",
        "config/runtime.toml",
        "mods/gliden64.hts.toml",
        "retroarch.ts",
        "icon.png",
    ] {
        let dest = copy.path().join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(original.join(name), dest).unwrap();
    }
    let manifest = fs::read_to_string(original.join("plugin.toml")).unwrap();
    let register = |id: &str| {
        fs::write(
            copy.path().join("plugin.toml"),
            manifest.replace("id = \"retroarch\"", &format!("id = \"{id}\"")),
        )
        .unwrap();
        registry.load(copy.path())
    };
    register("alternate").unwrap();
    assert!(registry.supports_mod("alternate", "gliden64.hts"));
    assert!(!registry.supports_mod("alternate", "gliden64.htc"));
    assert_eq!(
        registry
            .mod_formats()
            .iter()
            .filter(|f| f.id == "gliden64.hts")
            .count(),
        1
    );
    let path = copy.path().join("mods/gliden64.hts.toml");
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("version = 1", "version = 2"),
    )
    .unwrap();
    assert!(register("conflicting").is_err());
    assert!(registry.supports_mod("retroarch", "gliden64.hts"));
}
