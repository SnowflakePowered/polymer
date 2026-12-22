use polymer_distribution::{
    Index, PluginListing, RepositoryManifest, SignedArchive, TrustedComment,
};
use polymer_library::Directories;
use polymer_pluginhost::{
    loading::PluginRegistry,
    packages::{PackageListing, PackageManager},
    plugin::PluginInstance,
};
use std::path::Path;

fn signed(pair: &minisign::KeyPair, id: &str, version: &str) -> Vec<u8> {
    let mut writer = asar::AsarWriter::new();
    let manifest = format!(
        "[plugin]\nid = \"{id}\"\nversion = \"{version}\"\nclass = \"service\"\napi = \"^0.1\"\nmain = \"main.js\"\n"
    );
    writer.write_file("plugin.toml", manifest, false).unwrap();
    writer.write_file("main.js", b"export {};", false).unwrap();
    let mut archive = Vec::new();
    writer.finalize(&mut archive).unwrap();
    let comment = TrustedComment {
        id: id.to_owned(),
        version: version.parse().unwrap(),
    };
    let signature = minisign::sign(
        None,
        &pair.sk,
        archive.as_slice(),
        Some(&comment.to_string()),
        None,
    )
    .unwrap()
    .into_string();
    SignedArchive::seal(&archive, &signature)
}

fn listing(id: &str, versions: &[&str]) -> PluginListing {
    let releases = versions
        .iter()
        .map(|version| {
            format!("[[plugin.release]]\nversion = \"{version}\"\napi = \"^0.1\"\nurl = \"https://example.com/a.asar\"\n")
        })
        .collect::<String>();
    RepositoryManifest::parse(&format!(
        "[[plugin]]\nid = \"{id}\"\nclass = \"service\"\npath = \"p\"\nname = \"Fixture\"\ndescription = \"\"\n{releases}"
    ))
    .unwrap()
    .plugin
    .remove(0)
}

fn checkout(entries: &[(&str, &minisign::KeyPair, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (repo, pair, claim) in entries {
        let path = root.path().join("repos").join(format!("{repo}.toml"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let key = pair.pk.to_base64();
        std::fs::write(
            path,
            format!("repo = \"{repo}\"\nkeys = [\"{key}\"]\n{claim}\n"),
        )
        .unwrap();
    }
    root
}

fn keypair() -> minisign::KeyPair {
    minisign::KeyPair::generate_unencrypted_keypair().unwrap()
}

fn archives(directories: &Directories) -> Vec<String> {
    let mut pending = vec![directories.packages()];
    let mut names = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                pending.push(entry.path());
            } else {
                names.push(entry.file_name().into_string().unwrap());
            }
        }
    }
    names
}

async fn package(manager: &PackageManager, id: &str) -> Option<PackageListing> {
    let packages = manager.list().await.unwrap();
    packages.into_iter().find(|package| package.id == id)
}

fn adopt(directories: &Directories, checkout: &Path) -> Index {
    Index::adopt(&directories.plugin_index(), checkout).unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn an_installed_plugin_runs_at_once_and_its_update_replaces_it_after_a_restart() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let registry = PluginRegistry::new();
    let manager = PackageManager::new(&directories, registry.clone());
    let id = "@author/fixture";
    let listing = listing(id, &["1.0.0", "2.0.0"]);

    manager
        .install_release(&listing, &listing.release[0], &signed(&author, id, "1.0.0"))
        .unwrap();
    let running = registry.plugin::<dyn PluginInstance>(id).unwrap();
    assert_eq!(running.version(), "1.0.0");
    assert!(!package(&manager, id).await.unwrap().restart_required());

    manager
        .install_release(&listing, &listing.release[1], &signed(&author, id, "2.0.0"))
        .unwrap();
    assert_eq!(archives(&directories), ["fixture-2.0.0.asar"]);
    assert!(package(&manager, id).await.unwrap().restart_required());

    let restarted = PluginRegistry::new();
    let index = Index::read(&directories.plugin_index()).unwrap();
    assert!(
        restarted
            .discover(&[directories.packages()], &index)
            .is_empty()
    );
    let running = restarted.plugin::<dyn PluginInstance>(id).unwrap();
    assert_eq!(running.version(), "2.0.0");

    let manager = PackageManager::new(&directories, restarted);
    manager.remove(id).await.unwrap();
    assert!(archives(&directories).is_empty());
    assert!(manager.remove(id).await.is_err());
}

#[test]
fn a_rejected_release_leaves_the_installed_version_in_place() {
    let (official, stranger) = (keypair(), keypair());
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("polymer/plugins", &official, "official = true")]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    let listing = listing("fixture", &["1.0.0", "2.0.0"]);
    manager
        .install_release(
            &listing,
            &listing.release[0],
            &signed(&official, "fixture", "1.0.0"),
        )
        .unwrap();

    for file in [
        signed(&stranger, "fixture", "2.0.0"),
        signed(&official, "fixture", "3.0.0"),
        signed(&official, "other", "2.0.0"),
        b"<html>not found</html>".to_vec(),
    ] {
        assert!(
            manager
                .install_release(&listing, &listing.release[1], &file)
                .is_err()
        );
        assert_eq!(archives(&directories), ["fixture-1.0.0.asar"]);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn an_archive_signed_by_a_revoked_key_can_be_installed_again() {
    let (revoked, current) = (keypair(), keypair());
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    let claim = "official = true";
    adopt(
        &directories,
        checkout(&[("polymer/plugins", &revoked, claim)]).path(),
    );
    let listing = listing("fixture", &["1.0.0"]);
    PackageManager::new(&directories, PluginRegistry::new())
        .install_release(
            &listing,
            &listing.release[0],
            &signed(&revoked, "fixture", "1.0.0"),
        )
        .unwrap();

    adopt(
        &directories,
        checkout(&[("polymer/plugins", &current, claim)]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    assert!(package(&manager, "fixture").await.is_none());
    manager
        .install_release(
            &listing,
            &listing.release[0],
            &signed(&current, "fixture", "1.0.0"),
        )
        .unwrap();
    assert!(
        package(&manager, "fixture")
            .await
            .unwrap()
            .installed
            .is_some()
    );
    assert_eq!(archives(&directories), ["fixture-1.0.0.asar"]);
}

#[test]
fn a_delisted_repository_keeps_its_keys_until_another_claims_its_scope() {
    let (official, author, successor) = (keypair(), keypair(), keypair());
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    let polymer = ("polymer/plugins", &official, "official = true");
    let claim = "scopes = [\"author\"]";
    let id = "@author/fixture";
    let file = signed(&author, id, "1.0.0");
    let archive = SignedArchive::split(&file).unwrap();

    let index = adopt(
        &directories,
        checkout(&[polymer, ("author/plugins", &author, claim)]).path(),
    );
    assert!(archive.verify(&index.keys(id)).is_ok());

    let index = adopt(&directories, checkout(&[polymer]).path());
    assert!(archive.verify(&index.keys(id)).is_ok());
    assert!(index.entries.iter().all(|entry| !entry.publishes(id)));

    let index = adopt(
        &directories,
        checkout(&[polymer, ("successor/plugins", &successor, claim)]).path(),
    );
    assert!(archive.verify(&index.keys(id)).is_err());

    assert!(Index::adopt(&directories.plugin_index(), checkout(&[]).path()).is_err());
    assert!(
        !Index::read(&directories.plugin_index())
            .unwrap()
            .entries
            .is_empty()
    );
}
