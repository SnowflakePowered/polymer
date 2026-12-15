use object_store::memory::InMemory;
use polymer_library::{
    GameCatalog, IdentifiedLaunchable, ImportOrigin, LaunchableUri, MetadataInput,
    MetadataInputData, MetadataValue, RetroAchievementsGame,
};
use std::sync::Arc;

#[tokio::test(flavor = "current_thread")]
async fn scraped_games_reach_launchables_until_the_relay_records_one() {
    let directory = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open(
        directory.path().join("library.db"),
        Arc::new(InMemory::new()),
    )
    .await
    .unwrap();
    std::fs::write(directory.path().join("game.cue"), b"achievements-fixture").unwrap();
    let (launchable, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(directory.path().join("game.cue")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: *blake3::hash(b"achievements-fixture").as_bytes(),
                serial: None,
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: "SONY_PSX".to_owned(),
            },
            Vec::new(),
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let scalar = |key: &str, value: MetadataValue| MetadataInput {
        key: key.to_owned(),
        source: "RetroAchievements".to_owned(),
        data: MetadataInputData::Scalar { value },
    };
    catalog
        .replace_metadata(
            launchable.binary_id,
            "scraper:retroachievements-scraper",
            vec![
                scalar(
                    "retroachievements.hash",
                    MetadataValue::String("35386fd0891e594c9b6d8a4a5baa0027".to_owned()),
                ),
                scalar("retroachievements.game", MetadataValue::Number(10434.0)),
            ],
        )
        .await
        .unwrap();
    let scraped = RetroAchievementsGame {
        game_id: 10434,
        hash: "35386fd0891e594c9b6d8a4a5baa0027".to_owned(),
    };
    let game = catalog.game(launchable.binary_id).await.unwrap().unwrap();
    assert_eq!(
        game.launchables[0].retro_achievements.as_ref(),
        Some(&scraped)
    );
    assert_eq!(
        catalog
            .launchable(launchable.id)
            .await
            .unwrap()
            .retro_achievements,
        Some(scraped)
    );

    let relayed = RetroAchievementsGame {
        game_id: 1,
        hash: "0123456789abcdef0123456789abcdef".to_owned(),
    };
    catalog
        .set_retro_achievements(launchable.id, &relayed)
        .await
        .unwrap();
    let game = catalog.game(launchable.binary_id).await.unwrap().unwrap();
    assert_eq!(
        game.launchables[0].retro_achievements.as_ref(),
        Some(&relayed)
    );
}
