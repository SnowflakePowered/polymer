use polymer_library::{Directories, GameCatalog};
use polymer_patch::{Format, Image};

const PATCH: &[u8] = &[
    66, 80, 83, 49, 136, 138, 128, 132, 133, 120, 121, 143, 132, 134, 140, 28, 182, 220, 104, 106,
    246, 244, 69, 246, 136, 224, 175,
];

#[tokio::test]
async fn duplicate_import_survives_source_removal_and_matches_only_the_correct_revision() {
    let root = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(root.path(), root.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let path = root.path().join("translation.bin");
    let copy = root.path().join("copy.bps");
    std::fs::write(&path, PATCH).unwrap();
    std::fs::write(&copy, PATCH).unwrap();
    let first = catalog.import_patch(&path).await.unwrap().unwrap();
    let second = catalog.import_patch(&copy).await.unwrap().unwrap();
    assert_eq!(first.id, second.id);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(copy).unwrap();
    drop(catalog);
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let image = Image {
        size: 8,
        crc32: crc32fast::hash(b"ABCDEFGH"),
    };
    assert!(
        catalog
            .matching_patches(Image {
                crc32: crc32fast::hash(b"ABCDEFGA"),
                ..image
            })
            .await
            .unwrap()
            .is_empty()
    );
    let matches = catalog.matching_patches(image).await.unwrap();
    assert_eq!(matches.len(), 1);
    let bytes = catalog.patch_bytes(matches[0].digest).await.unwrap();
    let view = polymer_patch::PatchOverlay::from_reader(
        std::io::Cursor::new(*b"ABCDEFGH"),
        vec![Format::parse(&bytes).unwrap()],
    )
    .unwrap();
    let mut output = [0; 10];
    view.read_at(0, &mut output).unwrap();
    assert_eq!(&output, b"ABxyxyxyGH");
}

#[tokio::test]
async fn aps_patches_without_source_identity_are_restricted_to_their_console() {
    use polymer_library::{
        IdentifiedLaunchable, ImportOrigin, LaunchableUri,
        games::{ModCommand, VariantDisc},
    };
    let root = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(root.path(), root.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    let path = root.path().join("edit.aps");
    let mut bytes = b"APS10".to_vec();
    bytes.resize(57, 0);
    bytes.extend_from_slice(b"\x03\0\0\0\x01\0\0\0\x01x");
    std::fs::write(&path, bytes).unwrap();
    let patch = catalog.import_patch(&path).await.unwrap().unwrap();
    let mods = catalog.mods(ModCommand::List).await.unwrap();
    assert_eq!(mods[0]["platforms"], serde_json::json!(["NINTENDO_N64"]));
    for (platform, filename, data) in [
        ("NINTENDO_GBA", "base.gba", b"ABC"),
        ("NINTENDO_N64", "base.z64", b"abc"),
    ] {
        let rom = root.path().join(filename);
        std::fs::write(&rom, data).unwrap();
        let (base, _) = catalog
            .import_package(
                IdentifiedLaunchable {
                    manifest: None,
                    path: LaunchableUri::file(&rom).unwrap(),
                    entrypoint: None,
                    package: None,
                    binary_blake3: *blake3::hash(data).as_bytes(),
                    serial: None,
                    title_id: None,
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
        let disc = VariantDisc {
            base: base.id,
            options: Default::default(),
            steps: vec![patch.id],
        };
        let variant = catalog.create_variant("Edit", &[disc]).await;
        if platform == "NINTENDO_GBA" {
            assert!(variant.unwrap_err().to_string().contains(platform));
        } else {
            let (_, overlay) = catalog
                .patch_overlay(variant.unwrap())
                .await
                .unwrap()
                .unwrap();
            let mut buffer = [0; 3];
            overlay.read_at(0, &mut buffer).unwrap();
            assert_eq!(&buffer, b"axc");
        }
    }
}

#[tokio::test]
async fn variant_reads_zipped_base_and_survives_failed_edit_and_reuses_saves() {
    use polymer_library::{IdentifiedLaunchable, ImportOrigin, LaunchableUri, games::VariantDisc};
    let root = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(root.path(), root.path());
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    use std::io::Write;
    let rom = root.path().join("base.zip");
    let archive = |second: &str| {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&rom).unwrap());
        for (name, data) in [("base.gba", b"ABCDEFGH"), (second, b"abcdefgh")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    };
    archive("Readme.TXT");
    let original = std::fs::read(&rom).unwrap();
    let path = root.path().join("hack.bps");
    std::fs::write(&path, PATCH).unwrap();
    let patch = catalog.import_patch(&path).await.unwrap().unwrap();
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(&rom).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: *blake3::hash(b"ABCDEFGH").as_bytes(),
                serial: None,
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "NINTENDO_GBA".into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let compatible = catalog
        .mods(polymer_library::games::ModCommand::Compatible { base: base.id })
        .await
        .unwrap();
    assert_eq!(compatible, serde_json::json!([patch.id]));
    let mut discs = [VariantDisc {
        base: base.id,
        options: Default::default(),
        steps: vec![patch.id],
    }];
    let id = catalog.create_variant("Translation", &discs).await.unwrap();
    let info = catalog.variant(id).await.unwrap().unwrap();
    let game = catalog.game(id).await.unwrap().unwrap();
    assert_eq!(game.title, "Translation");
    let launch = game.launchables[0].clone();
    let file = catalog
        .resolve_variant(launch.clone())
        .await
        .unwrap()
        .identified
        .path
        .host_path()
        .unwrap();
    let (mounted, overlay) = catalog.patch_overlay(id).await.unwrap().unwrap();
    assert_eq!(mounted, file);
    let mut bytes = [0; 10];
    assert_eq!(overlay.read_at(0, &mut bytes).unwrap(), 10);
    assert_eq!(&bytes, b"ABxyxyxyGH");
    drop(overlay);
    discs[0].steps.push(patch.id);
    assert!(catalog.update_variant(id, "Broken", &discs).await.is_err());
    assert_eq!(
        catalog.game(id).await.unwrap().unwrap().title,
        "Translation"
    );
    discs[0].steps.pop();
    catalog.update_variant(id, "Fixed", &discs).await.unwrap();
    assert_eq!(
        catalog.game(id).await.unwrap().unwrap().launchables[0].id,
        launch.id
    );
    catalog.delete_game(id).await.unwrap();
    let new = catalog.create_variant("New", &discs).await.unwrap();
    assert_ne!(new, id);
    assert_eq!(
        catalog.variant(new).await.unwrap().unwrap().save_key,
        info.save_key
    );
    assert_eq!(std::fs::read(&rom).unwrap(), original);
    archive("second.gba");
    assert!(catalog.create_variant("Ambiguous", &discs).await.is_err());
    let compatible = catalog
        .mods(polymer_library::games::ModCommand::Compatible { base: base.id })
        .await
        .unwrap();
    assert_eq!(compatible, serde_json::json!([]));
    catalog.delete_game(base.binary_id).await.unwrap();
    assert!(catalog.games().await.unwrap().is_empty());
}

#[tokio::test]
async fn disc_variants_can_share_a_first_patch_and_validate_other_tracks_before_publication() {
    use polymer_library::{IdentifiedLaunchable, ImportOrigin, LaunchableUri, games::VariantDisc};
    let tmp = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(tmp.path(), tmp.path()))
        .await
        .unwrap();
    let mut root = None;
    let mut discs = Vec::new();
    for number in 1..=2u8 {
        let path = tmp.path().join(format!("disc{number}.iso"));
        std::fs::write(&path, [number; 8]).unwrap();
        let (base, _) = catalog
            .import_package(
                IdentifiedLaunchable {
                    manifest: None,
                    path: LaunchableUri::file(&path).unwrap(),
                    entrypoint: None,
                    package: None,
                    binary_blake3: [number; 32],
                    serial: None,
                    title_id: None,
                    disc_number: Some(number),
                    requires_license: false,
                    parent_binary_id: root,
                    platform: "SONY_PS2".into(),
                },
                vec![],
                ImportOrigin::Manual,
            )
            .await
            .unwrap();
        root.get_or_insert(base.binary_id);
        discs.push(VariantDisc {
            base: base.id,
            steps: vec![],
            options: Default::default(),
        });
    }
    let mut patches = vec![];
    for offset in [0, 2, 9, 3] {
        let path = tmp.path().join("patch.ips");
        let mut data = b"PATCH\0\0\0\0\x01xEOF".to_vec();
        data[7] = offset;
        std::fs::write(&path, data).unwrap();
        patches.push(catalog.import_patch(&path).await.unwrap().unwrap().id);
    }
    discs[0].steps = vec![patches[0]];
    let first = catalog.create_variant("English", &discs).await.unwrap();
    discs[1].steps = vec![patches[2]];
    assert!(catalog.create_variant("Invalid", &discs).await.is_err());
    discs[1].steps = vec![patches[1]];
    let second = catalog.create_variant("Alternate", &discs).await.unwrap();
    let game = catalog.game(second).await.unwrap().unwrap();
    let disc = game
        .launchables
        .iter()
        .find(|l| l.identified.parent_binary_id == Some(second))
        .unwrap();
    let info = catalog.variant(disc.binary_id).await.unwrap().unwrap();
    assert_eq!(
        info.save_key,
        catalog.variant(second).await.unwrap().unwrap().save_key
    );
    assert_ne!(
        info.save_key,
        catalog.variant(first).await.unwrap().unwrap().save_key
    );
    let (_, overlay) = catalog
        .patch_overlay(disc.binary_id)
        .await
        .unwrap()
        .unwrap();
    let mut bytes = [0; 4];
    overlay.read_at(0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"\x02\x02x\x02");
    use polymer_library::games::ModCommand;
    discs[1].steps = vec![patches[3]];
    let revisions = std::collections::BTreeMap::from([(patches[3], patches[1])]);
    assert!(
        catalog
            .mods(ModCommand::Create {
                name: "Conflicting".into(),
                discs: discs.clone(),
                revisions: revisions.clone()
            })
            .await
            .is_err()
    );
    let fresh = catalog.create_variant("Independent", &discs).await.unwrap();
    assert_ne!(
        catalog.variant(fresh).await.unwrap().unwrap().save_key,
        info.save_key
    );
    catalog.delete_game(fresh).await.unwrap();
    catalog
        .mods(ModCommand::Update {
            id: second,
            name: "Revision".into(),
            discs: discs.clone(),
            revisions,
        })
        .await
        .unwrap();
    catalog.delete_game(second).await.unwrap();
    let restored = catalog.create_variant("Restored", &discs).await.unwrap();
    assert_eq!(
        catalog.variant(restored).await.unwrap().unwrap().save_key,
        info.save_key
    );
    catalog.delete_game(root.unwrap()).await.unwrap();
    assert!(catalog.game(restored).await.unwrap().is_none());
    assert!(catalog.game(second).await.unwrap().is_none());
    assert!(catalog.game(first).await.unwrap().is_none());
}

#[tokio::test]
async fn cue_overlay_selects_the_named_data_track_when_manifest_order_differs() {
    use polymer_library::{
        IdentifiedLaunchable, ImportOrigin, LaunchableUri, PackageFile, PackageManifest,
        games::VariantDisc,
    };
    let tmp = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(tmp.path(), tmp.path()))
        .await
        .unwrap();
    let cue = "FILE \"audio.bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\nFILE \"data.bin\" BINARY\n  TRACK 02 MODE1/2352\n    INDEX 01 00:00:00\n";
    let file = |name: &str, bytes: &[u8]| {
        let path = tmp.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        PackageFile {
            name: name.into(),
            size: bytes.len() as u64,
            path,
            modified_ns: "0".into(),
        }
    };
    let descriptor = file("game.cue", cue.as_bytes());
    let path = LaunchableUri::file(&descriptor.path).unwrap();
    let data = file("data.bin", b"original");
    let audio = file("audio.bin", b"music");
    let manifest = PackageManifest {
        version: 1,
        revision: "1".into(),
        descriptor,
        cue: cue.into(),
        files: vec![data.clone(), audio.clone()],
        template: None,
        error: None,
    };
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: Some(manifest),
                path,
                entrypoint: None,
                package: None,
                binary_blake3: [3; 32],
                serial: None,
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "SONY_PSX".into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let ips = file("edit.ips", b"PATCH\0\0\x01\0\x01XEOF");
    let patch = catalog.import_patch(&ips.path).await.unwrap().unwrap();
    let variant = catalog
        .create_variant(
            "Translation",
            &[VariantDisc {
                base: base.id,
                steps: vec![patch.id],
                options: Default::default(),
            }],
        )
        .await
        .unwrap();
    let (source, overlay) = catalog.patch_overlay(variant).await.unwrap().unwrap();
    assert_eq!(source, data.path);
    let mut bytes = [0; 8];
    overlay.read_at(0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"oXiginal");
    assert_eq!(std::fs::read(audio.path).unwrap(), b"music");
}
