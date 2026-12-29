use polymer_library::{Directories, GameCatalog, ImportOrigin};
use polymer_scraping::Package;
use std::{
    fs,
    time::{Duration, UNIX_EPOCH},
};

#[tokio::test]
async fn copied_disc_refreshes_in_place_and_bad_media_keeps_the_last_good_manifest() {
    let root = tempfile::tempdir().unwrap();
    let catalog = GameCatalog::open_local(&Directories::rooted(root.path(), root.path()))
        .await
        .unwrap();
    let cue = root.path().join("disc.cue");
    let track = root.path().join("original.bin");
    let mut bytes = vec![0; 17 * 2048];
    bytes[16 * 2048 + 8..16 * 2048 + 28].copy_from_slice(b"HACKER CD ROM SYSTEM");
    fs::write(&track, &bytes).unwrap();
    let sheet = "FILE \"original.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n";
    fs::write(&cue, sheet).unwrap();
    let (disc, _) = Package::identify(&cue, Some("NEC_TG16"), None)
        .unwrap()
        .import(&catalog, ImportOrigin::Manual)
        .await
        .unwrap();
    let id = disc.id;
    let binary = disc.binary_id;
    let mut revision = disc.identified.manifest.unwrap().revision;
    for file in [&cue, &track] {
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
        let package = Package::prepare_registered(catalog.launchable(id).await.unwrap(), &catalog)
            .await
            .unwrap();
        let bundle = package.bundle.unwrap();
        assert_ne!(bundle.revision, revision);
        let saved = catalog.launchable(id).await.unwrap();
        assert_eq!(saved.binary_id, binary);
        assert_eq!(saved.identified.manifest.unwrap().revision, bundle.revision);
        revision = bundle.revision;
    }

    let moved = root.path().join("new.bin");
    fs::rename(&track, &moved).unwrap();
    fs::write(&cue, sheet.replace("original.bin", "new.bin")).unwrap();
    let package = Package::prepare_registered(catalog.launchable(id).await.unwrap(), &catalog)
        .await
        .unwrap();
    let bundle = package.bundle.unwrap();
    assert_eq!(
        bundle.files[0]
            .uri
            .as_ref()
            .unwrap()
            .package_path()
            .unwrap(),
        moved
    );
    assert_ne!(bundle.revision, revision);

    fs::write(&moved, b"broken").unwrap();
    assert!(
        Package::prepare_registered(catalog.launchable(id).await.unwrap(), &catalog)
            .await
            .is_err()
    );
    fs::remove_file(&moved).unwrap();
    assert!(
        Package::prepare_registered(catalog.launchable(id).await.unwrap(), &catalog)
            .await
            .is_err()
    );
    assert_eq!(
        catalog
            .launchable(id)
            .await
            .unwrap()
            .identified
            .manifest
            .unwrap()
            .revision,
        bundle.revision
    );
}
