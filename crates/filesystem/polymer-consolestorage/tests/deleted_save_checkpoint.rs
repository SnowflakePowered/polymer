use polymer_consolestorage::impls::ps1::PlaystationMemoryCard;
use polymer_consolestorage::{
    PlatformRepository, SaveRepo, Storage, StorageKind, VersionedStorage,
};
use uuid::Uuid;

const DELETED: &str = "card/BASLUS-00001";
const KEPT: &str = "card/BASLUS-00002";

fn save(fill: u8) -> Vec<u8> {
    let mut payload = vec![fill; 8192];
    payload[..4].copy_from_slice(&[b'S', b'C', 0x11, 1]);
    payload
}

#[tokio::test]
async fn a_deleted_save_does_not_block_checkpoints_of_other_saves() {
    let directory = tempfile::tempdir().unwrap();
    let platform = PlatformRepository::open(directory.path().join("platform"), "SONY_PSX").unwrap();
    let id = Uuid::new_v4();
    let volume = platform.volume(StorageKind::MemoryCard, id);
    let checkout = volume.checkout_path().to_owned();
    let storage = VersionedStorage::new(volume).unwrap();
    let card = PlaystationMemoryCard::new_empty(storage.clone(), id, None)
        .await
        .unwrap();
    card.install_bytes(&save(1), DELETED).unwrap();
    card.install_bytes(&save(2), KEPT).unwrap();
    card.checkpoint_saves().await.unwrap();

    storage.remove(DELETED).unwrap();
    card.install_bytes(&save(3), KEPT).unwrap();
    card.checkpoint_saves().await.unwrap();
    card.checkpoint_saves().await.unwrap();

    drop(card);
    drop(storage);
    let reopened = platform.volume(StorageKind::MemoryCard, id);
    assert!(!reopened.exists(DELETED));
    assert!(!checkout.join(DELETED).exists());
    assert_eq!(std::fs::read(checkout.join(KEPT)).unwrap(), save(3));
}
