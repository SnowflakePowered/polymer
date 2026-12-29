use polymer_library::{
    Directories, GameCatalog,
    jobs::{JobKind, JobState, JobStore},
};
use polymer_pluginhost::{credentials::CredentialState, loading::PluginRegistry};
use polymer_runtime::LibraryService;
use polymer_scraping::ScrapingEvent;
use std::{
    fs,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::time::timeout;

#[tokio::test]
async fn source_scan_completes_and_watches_subsequent_imports() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let games = root.join("games");
    fs::create_dir(&games).unwrap();
    fs::write(games.join("notes.txt"), b"notes").unwrap();
    let dirs = Directories::rooted(root.join("cache"), root.join("storage"));
    let catalog = GameCatalog::open_local(&dirs).await.unwrap();
    catalog.add_source(&games).await.unwrap();
    drop(catalog);
    let jobs = JobStore::open(root.join("jobs.db")).await.unwrap();
    let mut scans = jobs.subscribe();
    let library = LibraryService::open_with_plugins(
        &dirs,
        PluginRegistry::new(),
        jobs,
        Arc::new(CredentialState::new(dirs.credentials())),
    )
    .await
    .unwrap();
    let scan = timeout(Duration::from_secs(15), async {
        loop {
            let job = scans.recv().await.unwrap();
            if job.kind == JobKind::Scan && job.state == JobState::Completed {
                break job;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(scan.total, Some(1));
    assert_eq!(scan.completed, scan.total);

    let mut events = library.subscribe();
    let file = root.join("sample.nes");
    let mut image = vec![0; 16 + 16384];
    image[..5].copy_from_slice(b"NES\x1a\x01");
    fs::write(&file, image).unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    fs::rename(file, games.join("sample.nes")).unwrap();
    timeout(Duration::from_secs(10), async {
        while !matches!(
            events.recv().await.unwrap(),
            ScrapingEvent::LibraryContentChanged { .. }
        ) {}
    })
    .await
    .unwrap();
}
