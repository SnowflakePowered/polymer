use polymer_consolestorage::installable::FileTitle;
use polymer_library::keys::KeyStore;
use polymer_pluginhost::digest::PackageBinary;
use polymer_scraping::Package;
use std::fs;

#[tokio::test]
async fn homebrew_identity_tracks_content_and_rejects_out_of_bounds_segments() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("homebrew.nro");
    let copy = root.path().join("renamed.bin");
    let mut bytes = vec![0; 4096];
    bytes[16..20].copy_from_slice(b"NRO0");
    bytes[24..28].copy_from_slice(&4096u32.to_le_bytes());
    bytes[36..40].copy_from_slice(&4096u32.to_le_bytes());
    fs::write(&path, &bytes).unwrap();
    fs::copy(&path, &copy).unwrap();
    let mut original = Package::from_path(&path).unwrap();
    original.prepare_launch().unwrap();
    let key_root = root.path().join("keys");
    let store = KeyStore::open(&key_root).await.unwrap();
    let keys = store.for_platform(&original.platform).unwrap();
    let locate = |path| FileTitle::locate(&original.platform, path, &keys);
    let title = locate(&path).await.unwrap().application.unwrap();
    assert_eq!(title, locate(&copy).await.unwrap().application.unwrap());
    assert_eq!(
        FileTitle::extension(&original.platform, &copy).unwrap(),
        Some("nro")
    );
    let payload = PackageBinary(&path).bytes().unwrap();
    assert_eq!(
        original.binary_digest,
        blake3::hash(&payload).to_hex().as_str()
    );
    bytes[512] = 1;
    fs::write(&copy, &bytes).unwrap();
    assert_ne!(title, locate(&copy).await.unwrap().application.unwrap());
    bytes[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(&path, bytes).unwrap();
    assert!(Package::from_path(&path).is_err());
    assert!(PackageBinary(&path).bytes().is_err());
}
