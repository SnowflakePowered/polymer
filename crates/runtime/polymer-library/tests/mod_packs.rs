use polymer_library::{
    Directories, GameCatalog, IdentifiedLaunchable, ImportOrigin, LaunchableUri,
    games::{ModCommand, VariantDisc},
};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn layered_translations_are_sealed_ordered_and_isolated() {
    for (platform, structure, title, format, folder) in [
        (
            "NINTENDO_NSW",
            "atmosphere/contents/01007E301AA90000",
            "01007E301AA90000",
            "nsw.layeredfs",
            "romfs",
        ),
        (
            "NINTENDO_3DS",
            "luma/titles/0004000000123400",
            "0004000000123400",
            "3ds.layeredfs",
            "romfs",
        ),
        (
            "NINTENDO_WIIU",
            "sdcafiine/0005000E12345678/English",
            "0005000012345678",
            "wiiu.sdcafiine",
            "content",
        ),
        (
            "SONY_PS3",
            "translations/blus12345",
            "BLUS12345",
            "ps3.usrdir",
            "USRDIR",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = Directories::rooted(tmp.path(), tmp.path());
        let catalog = GameCatalog::open_local(&dirs).await.unwrap();
        let dir = tmp.path().join(structure);
        std::fs::create_dir_all(dir.join(folder).join("lang")).unwrap();
        let path = dir.join(folder).join("lang/text.bin");
        std::fs::write(&path, b"first").unwrap();
        let a = catalog.import_pack(&dir, None).await.unwrap().unwrap();
        assert_eq!(a, catalog.import_pack(&dir, None).await.unwrap().unwrap());
        std::fs::write(&path, b"second").unwrap();
        let b = catalog.import_pack(&dir, None).await.unwrap().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let ids = [a, b].map(|v| Uuid::parse_str(v["mods"][0]["id"].as_str().unwrap()).unwrap());
        let (base, _) = catalog
            .import_package(
                IdentifiedLaunchable {
                    manifest: None,
                    path: LaunchableUri::file(tmp.path().join("rom")).unwrap(),
                    entrypoint: None,
                    package: None,
                    binary_blake3: [1; 32],
                    serial: None,
                    title_id: Some(title.into()),
                    disc_number: None,
                    requires_license: false,
                    parent_binary_id: None,
                    platform: platform.into(),
                },
                vec![],
                ImportOrigin::Manual,
            )
            .await
            .unwrap();
        assert_eq!(catalog.matching_mods(base.binary_id).await.unwrap(), ids);
        let id = catalog
            .create_variant(
                "Translation",
                &[VariantDisc {
                    base: base.id,
                    options: Default::default(),
                    steps: ids.to_vec(),
                }],
            )
            .await
            .unwrap();
        let views = catalog.pack_views(id).await.unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].format, format);
        assert_eq!(views[0].overrides, 1);
        assert_eq!(
            std::fs::read(views[0].root.path().join(folder).join("lang/text.bin")).unwrap(),
            b"second"
        );
        assert!(catalog.pack_views(base.binary_id).await.unwrap().is_empty());
        assert!(
            catalog
                .mods(ModCommand::Remove { id: ids[0] })
                .await
                .is_err()
        );
        catalog.delete_game(id).await.unwrap();
        catalog
            .mods(ModCommand::Remove { id: ids[0] })
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(views[0].root.path().join(folder).join("lang/text.bin")).unwrap(),
            b"second"
        );
        let game = base.binary_id;
        for source in ["db", "user"] {
            catalog
                .record_codes(game, "codes", source, &[json!({"id":"speed"})])
                .await
                .unwrap();
            catalog
                .mods(ModCommand::Toggle {
                    game,
                    format: "codes".into(),
                    source: source.into(),
                    id: "speed".into(),
                    enabled: true,
                    value: Some(json!(2)),
                })
                .await
                .unwrap();
        }
        catalog
            .record_codes(game, "codes", "user", &[])
            .await
            .unwrap();
        let codes = catalog.codes(game).await.unwrap();
        assert_eq!(codes.as_array().unwrap().len(), 1);
        assert_eq!(codes[0]["value"], 2);
        assert_eq!(codes[0]["sourceId"], "db");
    }
}

#[tokio::test]
async fn native_stacks_keep_their_options_and_reject_incompatible_bindings_atomically() {
    use polymer_library::games::{ModBinding, ModFormat};
    let tmp = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(tmp.path(), tmp.path()))
        .await
        .unwrap();
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(tmp.path().join("base.iso")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [3; 32],
                serial: Some("RABC01".into()),
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "NINTENDO_WII".into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let pack = tmp.path().join("custom");
    std::fs::create_dir_all(pack.join("riivolution")).unwrap();
    let xml = pack.join("riivolution/hack.xml");
    let mut ids = vec![];
    for label in ["one", "two"] {
        std::fs::write(&xml,format!(r#"<wiidisc version="1"><options><section name="Graphics"><option name="Textures" default="1"><choice name="HD"/></option></section></options><patch id="{label}"><savegame external="/save" /><file external="x" /></patch></wiidisc>"#)).unwrap();
        let result = catalog.import_pack(&pack, None).await.unwrap().unwrap();
        ids.push(serde_json::from_value(result["mods"][0]["id"].clone()).unwrap());
    }
    let listed = catalog.mods(ModCommand::List).await.unwrap();
    assert_eq!(listed[0]["settings"][0]["choices"][0], "HD");
    let options = json!({"choices":[{"choice":1}]});
    let id = catalog
        .create_variant(
            "Wii pack",
            &[VariantDisc {
                base: base.id,
                steps: vec![ids[0]],
                options: [(ids[0], options.clone())].into(),
            }],
        )
        .await
        .unwrap();
    let bindings = vec![ModBinding {
        mod_id: ids[1],
        enabled: true,
        options: json!({"choices":[]}),
    }];
    catalog
        .mods(ModCommand::SetStack { game: id, bindings })
        .await
        .unwrap();
    let views = catalog.pack_views(id).await.unwrap();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].options, options);
    assert_eq!(views[1].options, json!({"choices":[]}));
    let text = std::fs::read_to_string(views[0].root.path().join("riivolution/hack.xml")).unwrap();
    assert!(!text.contains("savegame"));
    assert!(text.contains("external=\"x\""));
    let textures = tmp.path().join("textures/RAB");
    std::fs::create_dir_all(&textures).unwrap();
    std::fs::write(textures.join("image.png"), b"image").unwrap();
    for (format, prefix) in [("exact.textures", false), ("prefix.textures", true)] {
        let descriptor:ModFormat=serde_json::from_value(json!({"id":format,"platforms":["NINTENDO_WII"],"version":1,"marker":"textures","layout":"/textures/([A-Z]{3})$","stack":"merge","targetPrefix":prefix})).unwrap();
        let imported = catalog
            .import_content(&textures, None, &[descriptor])
            .await
            .unwrap()
            .unwrap();
        let compatible = catalog
            .mods(ModCommand::Compatible { base: base.id })
            .await
            .unwrap();
        assert_eq!(
            compatible
                .as_array()
                .unwrap()
                .contains(&imported["mods"][0]["id"]),
            prefix
        );
    }
    let source = tmp.path().join("RXYZ01.ini");
    std::fs::write(&source, "[Gecko]\n$Test\n01234567 00000000").unwrap();
    let descriptor:ModFormat=serde_json::from_value(json!({"id":"dolphin.codes","platforms":["NINTENDO_WII"],"version":1,"marker":".ini","layout":"(?i)/([a-z0-9]{6})\\.ini$","stack":"codes"})).unwrap();
    let code = catalog
        .import_content(&source, None, &[descriptor])
        .await
        .unwrap()
        .unwrap();
    let invalid = ModBinding {
        mod_id: serde_json::from_value(code["mods"][0]["id"].clone()).unwrap(),
        enabled: true,
        options: json!({}),
    };
    assert!(
        catalog
            .mods(ModCommand::SetStack {
                game: id,
                bindings: vec![invalid]
            })
            .await
            .is_err()
    );
    assert_eq!(
        catalog.mod_stack(id).await.unwrap()[0]["modId"],
        json!(ids[1])
    );
}

#[tokio::test]
async fn keyed_profiles_stay_separate_from_defaults_across_reopen() {
    use polymer_library::{StorageKind, StorageManager};
    let dir = tempfile::tempdir().unwrap();
    let manager = StorageManager::new(dir.path());
    let platform = "NINTENDO_WII";
    let kind = StorageKind::SaveRepo;
    let id = manager
        .open_keyed(kind, platform, "variant", "nand", None)
        .await
        .unwrap();
    let other = manager
        .open_keyed(kind, platform, "variant", "nand", Some("Friend"))
        .await
        .unwrap();
    assert_ne!(id, other);
    assert_eq!(manager.oldest(kind, platform).unwrap(), None);
    let base = manager.default_volume(kind, platform).await.unwrap();
    drop(manager);
    let reopened = StorageManager::new(dir.path());
    assert_eq!(reopened.oldest(kind, platform).unwrap(), Some(base));
    assert_eq!(
        reopened
            .open_keyed(kind, platform, "variant", "nand", None)
            .await
            .unwrap(),
        id
    );
    assert_eq!(
        reopened
            .volume_info(platform, id)
            .await
            .unwrap()
            .unwrap()
            .1
            .owner
            .as_deref(),
        Some("variant")
    );
}

#[tokio::test]
async fn sd_layers_recompose_without_installing_pack_files_into_saves() {
    use polymer_library::{StorageKind, StorageManager, games::ModBinding};
    let tmp = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(tmp.path(), tmp.path()))
        .await
        .unwrap();
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(tmp.path().join("base.iso")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [3; 32],
                serial: Some("RABC01".into()),
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "NINTENDO_WII".into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();

    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let pack = tmp.path().join("card");
    std::fs::create_dir_all(pack.join("apps/mod")).unwrap();
    let mut ids = vec![];
    for label in ["original", "second"] {
        std::fs::write(pack.join("apps/mod/boot.dol"), label).unwrap();
        std::fs::write(pack.join("asset.bin"), label).unwrap();
        let result = catalog.import_pack(&pack, None).await.unwrap().unwrap();
        ids.push(serde_json::from_value(result["mods"][0]["id"].clone()).unwrap());
    }
    let files = tmp.path().join("Wii/extra/sd");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("asset.bin"), b"addition").unwrap();
    let result = catalog.import_pack(&files, None).await.unwrap().unwrap();
    let assets = serde_json::from_value(result["mods"][0]["id"].clone()).unwrap();
    let listed = catalog.mods(ModCommand::List).await.unwrap();
    let packs = listed.as_array().unwrap();
    assert_eq!(packs.len(), 3);
    for item in packs {
        assert_eq!(item["format"], "wii.sd");
        let boots = item["id"] != json!(assets);
        assert_eq!(item["requiresVariant"], boots);
        assert_eq!(
            item["entrypoint"],
            json!(boots.then_some("apps/mod/boot.dol"))
        );
    }
    assert!(
        catalog
            .create_variant(
                "Two launchers",
                &[VariantDisc {
                    base: base.id,
                    steps: ids.clone(),
                    options: Default::default()
                }]
            )
            .await
            .is_err()
    );
    let game = catalog
        .create_variant(
            "card",
            &[VariantDisc {
                base: base.id,
                steps: vec![ids[0]],
                options: Default::default(),
            }],
        )
        .await
        .unwrap();
    let key = catalog.variant(game).await.unwrap().unwrap().save_key;
    let manager = StorageManager::new(dirs.consolestorage());
    let kind = StorageKind::MemoryCard;
    let platform = "NINTENDO_WII";
    let id = manager
        .open_keyed(kind, platform, &key, "sd", None)
        .await
        .unwrap();
    let volume = manager.open(kind, platform, id).await.unwrap();
    let polymer_consolestorage::ConsoleStorage::MemoryCard(sd) = volume else {
        unreachable!()
    };
    let boot = async |catalog: &GameCatalog| {
        use polymer_consolestorage::installable::{ModDepots, ModMount};
        use polymer_library::games::PackRoot;
        let view = catalog.pack_views(game).await.unwrap().pop().unwrap();
        let PackRoot::Directory(root) = view.root else {
            panic!()
        };
        let depot = ModDepots::get(&view.format).unwrap();
        let Some(ModMount::Layer { layer, .. }) = depot.mount(&view.title, &root, &view.hidden)
        else {
            panic!()
        };
        let session = manager
            .prepare_card(id, sd.clone(), None, vec![layer])
            .await
            .unwrap();
        let (tree, _) = session.directory().unwrap();
        assert_eq!(
            std::fs::read(tree.path().join(view.entrypoint.unwrap())).unwrap(),
            b"original"
        );
        std::fs::read(tree.path().join("asset.bin")).unwrap()
    };
    assert_eq!(boot(&catalog).await, b"original");
    let binding = |mod_id| ModBinding {
        mod_id,
        enabled: true,
        options: json!({}),
    };
    assert!(
        catalog
            .mods(ModCommand::SetStack {
                game,
                bindings: vec![binding(ids[1])]
            })
            .await
            .is_err()
    );
    let bindings = vec![binding(assets)];
    catalog
        .mods(ModCommand::SetStack { game, bindings })
        .await
        .unwrap();
    drop(catalog);
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    assert_eq!(boot(&catalog).await, b"addition");
    catalog
        .mods(ModCommand::SetStack {
            game,
            bindings: vec![],
        })
        .await
        .unwrap();
    assert_eq!(boot(&catalog).await, b"original");
    assert!(sd.enumerate_saves().unwrap().is_empty());
    let riivo = tmp.path().join("disc");
    std::fs::create_dir_all(riivo.join("riivolution")).unwrap();
    std::fs::write(
        riivo.join("riivolution/mod.xml"),
        br#"<wiidisc version="1"><id game="RAB"/></wiidisc>"#,
    )
    .unwrap();
    let result = catalog.import_pack(&riivo, None).await.unwrap().unwrap();
    let patch = serde_json::from_value(result["mods"][0]["id"].clone()).unwrap();
    let conflict = catalog
        .create_variant(
            "Conflicting boot",
            &[VariantDisc {
                base: base.id,
                steps: vec![ids[0], patch],
                options: Default::default(),
            }],
        )
        .await;
    assert!(conflict.unwrap_err().to_string().contains("wii.boot"));
    catalog
        .create_variant(
            "Assets with disc patches",
            &[VariantDisc {
                base: base.id,
                steps: vec![assets, patch],
                options: Default::default(),
            }],
        )
        .await
        .unwrap();
    manager.delete(kind, platform, id).await.unwrap();
    assert!(!manager.root().join("cards").join(id.to_string()).exists());
}

#[tokio::test]
async fn riivolution_selects_direct_definitions_by_disc_and_region() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let root = tmp.path().join("mixed");
    let definitions = root.join("riivolution");
    std::fs::create_dir_all(definitions.join("config")).unwrap();
    std::fs::write(definitions.join("config/RMCE.xml"), "<riivolution/>").unwrap();
    assert!(catalog.import_pack(&root, None).await.unwrap().is_none());
    let xml = definitions.join("mario.xml");
    for invalid in [
        r#"<wiidisc version="2"/>"#,
        r#"<app><wiidisc version="1"/></app>"#,
    ] {
        std::fs::write(&xml, invalid).unwrap();
        assert!(catalog.import_pack(&root, None).await.is_err());
    }
    for (name, filter) in [
        (
            "mario",
            r#"<id game="RMC" developer="01"><region type="E"/><region type="P"/></id>"#,
        ),
        ("other", r#"<id game="RSB"/>"#),
        ("japan", r#"<id game="RMC"><region type="J"/></id>"#),
    ] {
        std::fs::write(
            definitions.join(format!("{name}.xml")),
            format!(r#"<wiidisc version="1">{filter}<patch id="{name}"/></wiidisc>"#),
        )
        .unwrap();
    }
    let imported = catalog.import_pack(&root, None).await.unwrap().unwrap();
    let id = Uuid::parse_str(imported["mods"][0]["id"].as_str().unwrap()).unwrap();
    for (index, (serial, selected)) in [
        ("RMCE01", Some("mario")),
        ("RMCP01", Some("mario")),
        ("RMCJ01", Some("japan")),
        ("RSBE01", Some("other")),
        ("RMCK01", None),
        ("RMCE02", None),
    ]
    .into_iter()
    .enumerate()
    {
        let (base, _) = catalog
            .import_package(
                IdentifiedLaunchable {
                    manifest: None,
                    path: LaunchableUri::file(tmp.path().join(serial)).unwrap(),
                    entrypoint: None,
                    package: None,
                    binary_blake3: [index as u8 + 1; 32],
                    serial: Some(serial.into()),
                    title_id: None,
                    disc_number: None,
                    requires_license: false,
                    parent_binary_id: None,
                    platform: "NINTENDO_WII".into(),
                },
                vec![],
                ImportOrigin::Manual,
            )
            .await
            .unwrap();
        let compatible = catalog
            .mods(ModCommand::Compatible { base: base.id })
            .await
            .unwrap();
        assert_eq!(
            compatible.as_array().unwrap().contains(&json!(id)),
            selected.is_some()
        );
        let variant = catalog
            .create_variant(
                "Mixed",
                &[VariantDisc {
                    base: base.id,
                    steps: vec![id],
                    options: Default::default(),
                }],
            )
            .await;
        if let Some(selected) = selected {
            let views = catalog.pack_views(variant.unwrap()).await.unwrap();
            let dir = views[0].root.path().join("riivolution");
            for name in ["mario", "other", "japan"] {
                assert_eq!(dir.join(format!("{name}.xml")).is_file(), name == selected);
            }
            assert!(dir.join("config/RMCE.xml").is_file());
        } else {
            assert!(variant.is_err());
        }
    }
}

#[tokio::test]
async fn riivolution_keeps_choices_and_removes_save_redirection_before_launch() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let root = tmp.path().join("translation");
    std::fs::create_dir_all(root.join("riivolution")).unwrap();
    let xml = root.join("riivolution/lang.xml");
    std::fs::write(
        &xml,
        r#"<wiidisc version="1"><patch><file external="../escape"/></patch></wiidisc>"#,
    )
    .unwrap();
    assert!(catalog.import_pack(&root, None).await.is_err());
    std::fs::write(&xml,r#"<wiidisc version="1"><options><section name="Language"><option id="text" name="Text" default="1"><choice name="French"/></option></section></options><patch id="fr"><savegame external="/other"/><file external="fr.bin" disc="/text.bin"/></patch></wiidisc>"#).unwrap();
    let imported = catalog.import_pack(&root, None).await.unwrap().unwrap();
    let id = Uuid::parse_str(imported["mods"][0]["id"].as_str().unwrap()).unwrap();
    let list = catalog.mods(ModCommand::List).await.unwrap();
    assert_eq!(list[0]["settings"][0]["choices"], json!(["French"]));
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(tmp.path().join("disc.iso")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [1; 32],
                serial: Some("RMCE01".into()),
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "NINTENDO_WII".into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let variant = catalog
        .create_variant(
            "French",
            &[VariantDisc {
                base: base.id,
                steps: vec![id],
                options: Default::default(),
            }],
        )
        .await
        .unwrap();
    let views = catalog.pack_views(variant).await.unwrap();
    let prepared =
        std::fs::read_to_string(views[0].root.path().join("riivolution/lang.xml")).unwrap();
    assert!(prepared.contains("fr.bin") && !prepared.contains("savegame"));
    assert!(std::fs::read_to_string(xml).unwrap().contains("savegame"));
}

#[tokio::test]
async fn executable_replacements_and_softpatches_follow_pack_order() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let platform = "NINTENDO_3DS";
    let title = "0004000000123400";
    let root = tmp.path().join("luma/titles").join(title);
    std::fs::create_dir_all(&root).unwrap();
    let ips = root.join("code.ips");
    let code = root.join("exefs/code.bin");
    std::fs::write(&ips, b"PATCH\0\0\x01\0\x01XEOF").unwrap();
    let first = catalog.import_pack(&root, None).await.unwrap().unwrap();
    std::fs::create_dir_all(root.join("exefs")).unwrap();
    std::fs::write(&code, b"code").unwrap();
    assert!(catalog.import_pack(&root, None).await.is_err());
    std::fs::remove_file(ips).unwrap();
    let second = catalog.import_pack(&root, None).await.unwrap().unwrap();
    let ids =
        [first, second].map(|v| Uuid::parse_str(v["mods"][0]["id"].as_str().unwrap()).unwrap());
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(tmp.path().join("rom")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [1; 32],
                serial: None,
                title_id: Some(title.into()),
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: platform.into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();

    for (steps, softpatch) in [(ids.to_vec(), false), (vec![ids[1], ids[0]], true)] {
        let variant = catalog
            .create_variant(
                "Replacement",
                &[VariantDisc {
                    base: base.id,
                    steps,
                    options: Default::default(),
                }],
            )
            .await
            .unwrap();
        let view = catalog.pack_views(variant).await.unwrap().pop().unwrap();
        assert_eq!(view.overrides, 1);
        assert_eq!(
            view.root.path().join("exefs/code.bin").is_file(),
            !softpatch
        );
        assert_eq!(view.root.path().join("code.ips").is_file(), softpatch);
    }
}

#[tokio::test]
async fn standalone_exefs_assets_require_luma_or_a_matching_platform_hint() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let loose = tmp.path().join("loose");
    let luma = tmp.path().join("Luma/titles/0004000000123400");
    std::fs::create_dir_all(loose.join("exefs")).unwrap();
    std::fs::create_dir_all(luma.parent().unwrap()).unwrap();
    for name in [
        "code.ips",
        "exefs/icon.bin",
        "exefs/banner.bnr",
        "exefs/logo.bcma.lz",
    ] {
        std::fs::write(loose.join(name), b"replacement").unwrap();
        for hint in [None, Some("NINTENDO_NSW")] {
            assert!(catalog.import_pack(&loose, hint).await.unwrap().is_none());
        }
        let hinted = catalog
            .import_pack(&loose, Some("NINTENDO_N3DS"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(hinted["mods"][0]["format"], "3ds.layeredfs");
        std::fs::rename(&loose, &luma).unwrap();
        let detected = catalog.import_pack(&luma, None).await.unwrap().unwrap();
        assert_eq!(detected["mods"][0]["format"], "3ds.layeredfs");
        std::fs::rename(&luma, &loose).unwrap();
        std::fs::remove_file(loose.join(name)).unwrap();
    }
}

#[tokio::test]
async fn loose_romfs_binds_at_launch_and_respects_platform_filters() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let root = tmp.path().join("translation");
    std::fs::create_dir_all(root.join("romfs")).unwrap();
    std::fs::write(root.join("romfs/text.bin"), b"translated").unwrap();
    let pack = catalog.import_pack(&root, None).await.unwrap().unwrap();
    assert_eq!(pack["mods"][0]["format"], "romfs");
    let step = Uuid::parse_str(pack["mods"][0]["id"].as_str().unwrap()).unwrap();
    for (index, (platform, title, format)) in [
        ("NINTENDO_NSW", "01007E301AA90000", "nsw.layeredfs"),
        ("NINTENDO_N3DS", "0004000000123400", "3ds.layeredfs"),
    ]
    .into_iter()
    .enumerate()
    {
        let (base, _) = catalog
            .import_package(
                IdentifiedLaunchable {
                    manifest: None,
                    path: LaunchableUri::file(tmp.path().join(platform)).unwrap(),
                    entrypoint: None,
                    package: None,
                    binary_blake3: [index as u8 + 1; 32],
                    serial: None,
                    title_id: Some(title.into()),
                    disc_number: None,
                    requires_license: false,
                    parent_binary_id: None,
                    platform: platform.into(),
                },
                vec![],
                ImportOrigin::Manual,
            )
            .await
            .unwrap();
        let variant = catalog
            .create_variant(
                "Translation",
                &[VariantDisc {
                    base: base.id,
                    options: Default::default(),
                    steps: vec![step],
                }],
            )
            .await
            .unwrap();
        let views = catalog.pack_views(variant).await.unwrap();
        assert_eq!(views[0].format, format);
        assert_eq!(
            std::fs::read(views[0].root.path().join("romfs/text.bin")).unwrap(),
            b"translated"
        );
    }
    std::fs::write(root.join("romfs/item.stub"), b"stub").unwrap();
    assert!(
        catalog
            .import_pack(&root, Some("NINTENDO_NSW"))
            .await
            .is_err()
    );
    let ctr = catalog
        .import_pack(&root, Some("NINTENDO_3DS"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ctr["mods"][0]["format"], "3ds.layeredfs");
}

#[tokio::test]
async fn console_game_trees_and_incomplete_packs_are_not_imported_as_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let game = tmp.path().join("PS3_GAME");
    std::fs::create_dir_all(game.join("USRDIR")).unwrap();
    std::fs::write(game.join("USRDIR/EBOOT.BIN"), b"game").unwrap();
    std::fs::write(game.join("PARAM.SFO"), b"metadata").unwrap();
    assert!(catalog.import_pack(&game, None).await.unwrap().is_none());
    let sd = tmp.path().join("sd");
    std::fs::create_dir_all(sd.join("apps/channel")).unwrap();
    std::fs::write(sd.join("apps/channel/meta.xml"), b"<app/>").unwrap();
    assert!(catalog.import_pack(&sd, None).await.unwrap().is_none());
    let wiiu = tmp.path().join("sdcafiine/English");
    std::fs::create_dir_all(wiiu.join("content")).unwrap();
    std::fs::write(wiiu.join("content/text.bin"), b"text").unwrap();
    assert!(catalog.import_pack(&wiiu, None).await.is_err());
}
