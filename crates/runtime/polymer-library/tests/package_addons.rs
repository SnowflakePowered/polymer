use polymer_consolestorage::installable::{DepotType, FileTitle};
use polymer_library::{Directories, GameCatalog, ImportOrigin, PackageAddon};

#[tokio::test]
async fn package_replacement_is_atomic_and_manual_dlc_survives_source_removal() {
    let root = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(root.path(), root.path()))
        .await
        .unwrap();
    let games = root.path().join("games");
    let source = catalog.add_source(&games).await.unwrap();
    let platform = "NINTENDO_NSW";
    let title = "0100123456780000";
    let dlc = games.join("collection.nsp");
    let patch = games.join("patch.nsp");
    let digest = blake3::hash(b"collection").to_hex().to_string();
    let mut components = vec![
        PackageAddon {
            title: title.into(),
            id: "0100123456781001".into(),
            kind: DepotType::AppContent,
            version: 0,
            member: Some("/a.nca".into()),
        },
        PackageAddon {
            title: title.into(),
            id: "0100123456781002".into(),
            kind: DepotType::AppContent,
            version: 0,
            member: Some("/b.nca".into()),
        },
    ];
    catalog
        .replace_package_addons(
            &dlc,
            platform,
            "v1",
            &FileTitle {
                digest: digest.clone(),
                addons: components.clone(),
                ..Default::default()
            },
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let update = PackageAddon {
        title: title.into(),
        id: "0100123456780800".into(),
        kind: DepotType::AppUpdate,
        version: 131072,
        member: None,
    };
    catalog
        .replace_package_addons(
            &patch,
            platform,
            "patch",
            &FileTitle {
                digest: digest.clone(),
                addons: vec![update],
                ..Default::default()
            },
            ImportOrigin::Source,
        )
        .await
        .unwrap();
    let found = catalog.package_addons(platform, title).await.unwrap();
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].addon.version, 131072);
    assert!(catalog.games().await.unwrap().is_empty());
    components[1] = components[0].clone();
    assert!(
        catalog
            .replace_package_addons(
                &dlc,
                platform,
                "bad",
                &FileTitle {
                    digest: digest.clone(),
                    addons: components.clone(),
                    ..Default::default()
                },
                ImportOrigin::Source
            )
            .await
            .is_err()
    );
    assert!(catalog.stamped(&dlc, "v1").await.unwrap());
    assert_eq!(
        catalog.package_addons(platform, title).await.unwrap().len(),
        3
    );
    catalog
        .replace_package_addons(
            &dlc,
            platform,
            "v2",
            &FileTitle {
                digest: digest.clone(),
                addons: components[..1].to_vec(),
                ..Default::default()
            },
            ImportOrigin::Source,
        )
        .await
        .unwrap();
    catalog.remove_source(source.id).await.unwrap();
    let remaining = catalog.package_addons(platform, title).await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].addon.id, "0100123456781001");
    assert_eq!(remaining[0].stamp, "v2");
}
