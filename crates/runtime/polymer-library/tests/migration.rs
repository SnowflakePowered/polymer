use std::{collections::BTreeMap, path::Path, sync::Arc};

use object_store::memory::InMemory;
use polymer_library::{
    Game, GameCatalog, IdentifiedLaunchable, ImportOrigin, LaunchableUri, MetadataData,
    MetadataValue, MigrationEntry, PlayEvent,
};

async fn import(catalog: &GameCatalog, path: &Path) -> uuid::Uuid {
    let input = IdentifiedLaunchable {
        manifest: None,
        path: LaunchableUri::file(path).unwrap(),
        entrypoint: None,
        package: None,
        binary_blake3: *blake3::hash(path.to_string_lossy().as_bytes()).as_bytes(),
        serial: None,
        title_id: None,
        disc_number: None,
        requires_license: false,
        parent_binary_id: None,
        platform: "NINTENDO_NES".to_owned(),
    };
    catalog
        .import_package(input, Vec::new(), ImportOrigin::Manual)
        .await
        .unwrap()
        .0
        .binary_id
}

fn entry(path: &Path, metadata: &[(&str, MetadataValue)]) -> MigrationEntry {
    MigrationEntry {
        path: path.to_owned(),
        metadata: metadata
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect(),
    }
}

fn values(game: &Game) -> BTreeMap<(String, String), MetadataValue> {
    game.metadata
        .iter()
        .filter_map(|metadata| match &metadata.data {
            MetadataData::Scalar(value) => Some((
                (metadata.producer.clone(), metadata.key.clone()),
                value.clone(),
            )),
            MetadataData::Media { .. } => None,
        })
        .collect()
}

fn scalar(producer: &str, key: &str, value: MetadataValue) -> ((String, String), MetadataValue) {
    ((producer.to_owned(), key.to_owned()), value)
}

#[tokio::test]
async fn migrated_metadata_waits_for_identification_and_never_overrides_the_user() {
    let directory = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open(
        &directory.path().join("library.db"),
        Arc::new(InMemory::new()),
    )
    .await
    .unwrap();
    let pending = directory.path().join("roms/nes/Pending.nes");
    let existing = directory.path().join("roms/nes/Existing.nes");

    let existing_root = import(&catalog, &existing).await;
    catalog
        .set_user_metadata(
            existing_root,
            "user.favorite".into(),
            Some(MetadataValue::Boolean(false)),
        )
        .await
        .unwrap();
    catalog
        .record_play(existing_root, PlayEvent::Started { at: 5_000.0 })
        .await
        .unwrap();

    let migration = vec![
        entry(
            &pending,
            &[
                ("user.favorite", MetadataValue::Boolean(true)),
                (
                    "user.category.super-rpgs",
                    MetadataValue::String("Super RPGs!".into()),
                ),
                ("meta.title", MetadataValue::String("Pending Quest".into())),
                ("play.time", MetadataValue::Number(90.0)),
            ],
        ),
        entry(
            &existing,
            &[
                ("user.favorite", MetadataValue::Boolean(true)),
                ("play.count", MetadataValue::Number(4.0)),
                ("play.last", MetadataValue::Number(1_000.0)),
            ],
        ),
    ];
    let changed = catalog
        .stage_migration("migration-test", migration.clone())
        .await
        .unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, existing_root);

    let pending_root = import(&catalog, &pending).await;
    catalog
        .stage_migration("migration-test", migration)
        .await
        .unwrap();

    let existing = values(&catalog.game(existing_root).await.unwrap().unwrap());
    assert_eq!(
        existing[&("user".into(), "user.favorite".into())],
        MetadataValue::Boolean(false)
    );
    assert_eq!(
        existing[&("host".into(), "play.count".into())],
        MetadataValue::Number(5.0)
    );
    assert_eq!(
        existing[&("host".into(), "play.last".into())],
        MetadataValue::Number(5_000.0)
    );

    let pending = values(&catalog.game(pending_root).await.unwrap().unwrap());
    for (key, value) in [
        scalar("user", "user.favorite", MetadataValue::Boolean(true)),
        scalar(
            "user",
            "user.category.super-rpgs",
            MetadataValue::String("Super RPGs!".into()),
        ),
        scalar(
            "migration-test",
            "meta.title",
            MetadataValue::String("Pending Quest".into()),
        ),
        scalar("host", "play.time", MetadataValue::Number(90.0)),
    ] {
        assert_eq!(pending.get(&key), Some(&value), "{key:?}");
    }
}

#[tokio::test]
async fn only_user_play_and_meta_keys_can_be_migrated() {
    let directory = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open(
        &directory.path().join("library.db"),
        Arc::new(InMemory::new()),
    )
    .await
    .unwrap();
    let path = directory.path().join("game.nes");
    for metadata in [
        ("host.anything", MetadataValue::Boolean(true)),
        ("play.count", MetadataValue::String("many".into())),
        ("media.boxart", MetadataValue::String("cover.png".into())),
    ] {
        assert!(
            catalog
                .stage_migration("migration-test", vec![entry(&path, &[metadata])])
                .await
                .is_err()
        );
    }
}
