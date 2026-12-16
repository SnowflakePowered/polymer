use std::sync::Arc;

use polymer_consolestorage::savegame::SaveGameSink;
use polymer_consolestorage::{BatterySaveRepo, ConsoleStorage, PlatformRepository, StorageKind};
use uuid::Uuid;

const HOST_TIME: u64 = 1_765_000_000;

struct Fixture {
    repo: Arc<BatterySaveRepo>,
    _directory: tempfile::TempDir,
}

impl Fixture {
    async fn new(platform: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let repository =
            PlatformRepository::open(directory.path().join("platform"), platform).unwrap();
        let id = Uuid::new_v4();
        let storage = ConsoleStorage::create(
            StorageKind::Battery,
            platform,
            repository.volume(StorageKind::Battery, id),
            id,
            None,
        )
        .await
        .unwrap();
        Self {
            repo: storage.downcast::<BatterySaveRepo>().unwrap(),
            _directory: directory,
        }
    }

    fn read(&self, format: Option<&str>) -> Vec<u8> {
        let view = self.repo.view(format).unwrap();
        let bytes = view.storage().read_bytes(view.entry()).unwrap();
        view.storage().finish(view.entry()).unwrap();
        bytes
    }

    fn write(&self, format: Option<&str>, bytes: &[u8]) {
        let view = self.repo.view(format).unwrap();
        view.storage().truncate(view.entry(), 0).unwrap();
        let file = view.storage().open(view.entry(), true).unwrap();
        file.write_all_at(0, bytes).unwrap();
        file.sync().unwrap();
        view.storage().finish(view.entry()).unwrap();
    }

    fn part(&self, name: &str) -> Option<Vec<u8>> {
        self.repo
            .export_save(&BatterySaveRepo::SAVE_DEPOT)
            .unwrap()
            .blobs
            .into_iter()
            .find(|blob| blob.target_path.as_os_str() == name)
            .map(|blob| blob.bytes)
    }
}

fn s3511a(time: [u8; 7], status: u8, host_time: u64) -> Vec<u8> {
    [&time[..], &[status], &host_time.to_le_bytes()].concat()
}

#[tokio::test]
async fn gba_clock_crosses_from_mgba_footer_to_ares() {
    let fixture = Fixture::new("NINTENDO_GBA").await;
    let save = vec![0x5a; 0x8000];
    let footer = s3511a([0x24, 0x12, 0x16, 0x02, 0x13, 0x45, 0x30], 0x40, HOST_TIME);
    fixture.write(Some("mgba-gba"), &[save.as_slice(), &footer].concat());

    assert_eq!(fixture.read(None), save);
    assert_eq!(
        fixture.read(Some("ares-rtc")),
        [footer.as_slice(), &[0x00, 0x80]].concat()
    );
}

#[tokio::test]
async fn gba_clock_crosses_from_ares_to_mgba_footer_keeping_the_alarm() {
    let fixture = Fixture::new("NINTENDO_GBA").await;
    let save = vec![0xa5; 0x10000];
    fixture.write(None, &save);
    let clock = s3511a([0x25, 0x01, 0x02, 0x04, 0x08, 0x09, 0x10], 0x82, HOST_TIME);
    fixture.write(
        Some("ares-rtc"),
        &[clock.as_slice(), &[0x12, 0x34]].concat(),
    );

    assert_eq!(
        fixture.read(Some("mgba-gba")),
        [save.as_slice(), &clock].concat()
    );

    let later = s3511a(
        [0x25, 0x01, 0x03, 0x05, 0x08, 0x09, 0x10],
        0x82,
        HOST_TIME + 86_400,
    );
    fixture.write(Some("mgba-gba"), &[save.as_slice(), &later].concat());
    assert_eq!(
        fixture.read(Some("ares-rtc")),
        [later.as_slice(), &[0x12, 0x34]].concat()
    );
}

#[tokio::test]
async fn mgba_save_without_a_footer_keeps_the_stored_clock() {
    let fixture = Fixture::new("NINTENDO_GBA").await;
    let clock = [
        s3511a([0x25, 0x01, 0x02, 0x04, 0x08, 0x09, 0x10], 0x82, HOST_TIME),
        vec![0x00, 0x80],
    ]
    .concat();
    fixture.write(Some("ares-rtc"), &clock);
    fixture.write(Some("mgba-gba"), &[0x11; 0x200]);

    assert_eq!(fixture.read(None), vec![0x11; 0x200]);
    assert_eq!(fixture.read(Some("ares-rtc")), clock);
}

#[tokio::test]
async fn game_boy_mbc3_clock_is_stored_in_the_mgba_footer_layout() {
    let fixture = Fixture::new("NINTENDO_GB").await;
    let registers = [30u8, 45, 13, 200, 0x41];
    let ares = [&registers[..], &HOST_TIME.to_le_bytes()].concat();
    fixture.write(Some("ares-rtc"), &ares);

    let expanded = registers
        .iter()
        .flat_map(|register| u32::from(*register).to_le_bytes())
        .collect::<Vec<_>>();
    assert_eq!(
        fixture.part("rtc.bin").unwrap(),
        [expanded.as_slice(), &expanded, &HOST_TIME.to_le_bytes()].concat()
    );
    assert_eq!(fixture.read(Some("ares-rtc")), ares);
}

#[tokio::test]
async fn unknown_ares_clock_layouts_round_trip_verbatim() {
    let fixture = Fixture::new("NINTENDO_GB").await;
    let tama = (1..=15).collect::<Vec<u8>>();
    fixture.write(Some("ares-rtc"), &tama);

    assert_eq!(fixture.part("rtc.bin"), None);
    assert_eq!(fixture.read(Some("ares-rtc")), tama);
}

#[tokio::test]
async fn invalid_clock_timestamps_are_not_stored() {
    let fixture = Fixture::new("NINTENDO_GBA").await;
    let unset = [s3511a([0; 7], 0x40, 0), vec![0x00, 0x80]].concat();
    fixture.write(Some("ares-rtc"), &unset);

    assert_eq!(fixture.part("rtc.bin"), None);
    assert_eq!(fixture.part("ares.rtc"), None);
}
