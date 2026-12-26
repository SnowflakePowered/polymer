use polymer_distribution::{
    Index, PluginListing, PublishedIndex, RepositoryManifest, SignedArchive, TrustedComment,
};
use polymer_library::Directories;
use polymer_pluginhost::{
    loading::PluginRegistry,
    packages::{PackageListing, PackageManager, PackageManagerError, PluginPermission},
    plugin::PluginInstance,
    runtime::{PluginRuntime, PluginRuntimeOptions, ServiceEvent, ServiceEventName},
};
use std::path::Path;

fn signed(pair: &minisign::KeyPair, id: &str, version: &str) -> Vec<u8> {
    signed_with(pair, id, version, "", "export {};")
}

fn signed_with(
    pair: &minisign::KeyPair,
    id: &str,
    version: &str,
    extra: &str,
    main: &str,
) -> Vec<u8> {
    let mut writer = asar::AsarWriter::new();
    let manifest = format!(
        "[plugin]\nid = \"{id}\"\nversion = \"{version}\"\nclass = \"service\"\napi = \"^0.1\"\nmain = \"main.js\"\n{extra}"
    );
    writer.write_file("plugin.toml", manifest, false).unwrap();
    writer.write_file("main.js", main, false).unwrap();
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

async fn install(
    manager: &PackageManager,
    listing: &PluginListing,
    release: usize,
    file: Vec<u8>,
) -> Result<(), PackageManagerError> {
    let release = manager.inspect(listing.clone(), listing.release[release].clone(), file)?;
    manager.install(release).await
}

fn adopt(directories: &Directories, checkout: &Path) -> Index {
    let incoming = Index::read(checkout).unwrap().entries;
    Index::adopt(&directories.plugin_index(), &incoming).unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn local_import_installs_only_the_signed_archive_reviewed_for_permissions() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    let id = "@author/fixture";
    let path = storage.path().join("local.asar");
    let file = signed_with(
        &author,
        id,
        "1.0.0",
        "[plugin.permissions.net]\nallowed-hosts = [\"a.example\"]\n",
        "export {};",
    );
    std::fs::write(&path, file).unwrap();
    let reviewed = manager.prepare_archive(path.clone()).await.unwrap();
    assert_eq!(
        reviewed.new_permissions,
        [PluginPermission::Network("a.example".into())]
    );
    std::fs::write(&path, signed(&keypair(), id, "2.0.0")).unwrap();
    assert!(manager.prepare_archive(path).await.is_err());
    manager.install(reviewed).await.unwrap();
    assert_eq!(
        package(&manager, id).await.unwrap().installed.as_deref(),
        Some("1.0.0")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_plugin_installs_updates_and_unloads_without_a_restart() {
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

    install(&manager, &listing, 0, signed(&author, id, "1.0.0"))
        .await
        .unwrap();
    let first = registry.plugin::<dyn PluginInstance>(id).unwrap();
    assert_eq!(first.version(), "1.0.0");

    install(&manager, &listing, 1, signed(&author, id, "2.0.0"))
        .await
        .unwrap();
    assert_eq!(archives(&directories), ["fixture-2.0.0.asar"]);
    let running = registry.plugin::<dyn PluginInstance>(id).unwrap();
    assert_eq!(running.version(), "2.0.0");
    assert_eq!(first.version(), "1.0.0");

    let restarted = PluginRegistry::new();
    let index = Index::read(&directories.plugin_index()).unwrap();
    assert!(
        restarted
            .discover(&[directories.packages()], &index)
            .is_empty()
    );
    let running = restarted.plugin::<dyn PluginInstance>(id).unwrap();
    assert_eq!(running.version(), "2.0.0");

    manager.remove(id).await.unwrap();
    assert!(archives(&directories).is_empty());
    assert!(registry.plugin::<dyn PluginInstance>(id).is_none());
    assert!(manager.remove(id).await.is_err());
}

#[tokio::test(flavor = "current_thread")]
async fn discovery_and_updates_keep_the_newest_compatible_plugin() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    let index = adopt(
        &directories,
        checkout(&[("polymer/plugins", &author, "official = true")]).path(),
    );
    let root = directories.packages();
    let unpacked = root.join("local");
    std::fs::create_dir_all(&unpacked).unwrap();
    std::fs::write(
        unpacked.join("plugin.toml"),
        "[plugin]\nid = 'fixture'\nversion = '3.0.0'\nclass = 'service'\napi = '^0.1'\nmain = 'missing.js'\ntargets = []",
    )
    .unwrap();
    let first = signed(&author, "fixture", "1.0.0");
    let next = signed_with(
        &author,
        "fixture",
        "2.0.0",
        "targets = ['other-os']",
        "export {};",
    );
    std::fs::write(root.join("first.asar"), &first).unwrap();
    std::fs::write(root.join("next.asar"), &next).unwrap();

    let registry = PluginRegistry::new();
    assert!(registry.discover(&[root], &index).is_empty());
    let manager = PackageManager::new(&directories, registry);
    let active = package(&manager, "fixture").await.unwrap();
    assert_eq!(active.loaded, Some("1.0.0".parse().unwrap()));
    assert_eq!(active.installed, active.loaded);
    let release = listing("fixture", &["2.0.0"]);
    assert!(install(&manager, &release, 0, next).await.is_err());

    let published = PublishedIndex::parse(br#"{"repositories":[{"entry":{}, "manifest":{"plugin":[{
        "id":"fixture", "class":"service", "path":"p", "name":"Fixture", "description":"",
        "targets":[], "release":[{"version":"1.0.0","api":"^0.1","url":"https://example.com/a.asar"}]
    }]}}]}"#).unwrap();
    let listing = published.repositories[0]
        .manifest()
        .unwrap()
        .plugin
        .remove(0);
    assert!(matches!(
        install(&manager, &listing, 0, first).await,
        Err(PackageManagerError::Unavailable(_))
    ));
}

#[tokio::test(flavor = "current_thread")]
async fn an_installed_plugin_shows_the_icon_in_its_archive() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    let id = "@author/fixture";
    let meta = "[plugin.meta]\nicon = \"./main.js\"\n";
    let file = signed_with(&author, id, "1.0.0", meta, "icon");
    install(&manager, &listing(id, &["1.0.0"]), 0, file)
        .await
        .unwrap();

    let icon = package(&manager, id).await.unwrap().icon.unwrap();
    assert_eq!(manager.icon(icon).await.unwrap(), b"icon");
}

#[tokio::test(flavor = "current_thread")]
async fn an_update_that_adds_permissions_is_not_installed_unattended() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    let id = "@author/fixture";
    let listing = listing(id, &["1.0.0", "2.0.0"]);
    let prepare = |release: usize, version: &str, permissions: &str| {
        let file = signed_with(&author, id, version, permissions, "export {};");
        manager
            .inspect(listing.clone(), listing.release[release].clone(), file)
            .unwrap()
    };
    let network = |host: &str| PluginPermission::Network(host.to_owned());

    let first = "[plugin.permissions.net]\nallowed-hosts = [\"a.example\"]\n";
    let release = prepare(0, "1.0.0", first);
    assert_eq!(release.new_permissions, [network("a.example")]);
    manager.install(release).await.unwrap();

    assert!(prepare(1, "2.0.0", first).new_permissions.is_empty());
    let wider = "[plugin.permissions.net]\nallowed-hosts = [\"a.example\", \"b.example\"]\ninsecure-hosts = [\"a.example\"]\n[plugin.permissions.ipc]\npipes = [\"pipe-*\"]\n[plugin.credentials]\nuses = [\"account\"]\n[plugin.secrets.key]\nkeyserver = \"https://keys.example/\"\nfields = [\"id\"]\nhosts = [\"b.example\"]\n[[credentials]]\nid = \"own\"\ndisplay = \"Own\"\nlogin = \"https://login.example/\"\norigins = [\"https://login.example\"]\nfields = { username = \"u\" }\n";
    assert_eq!(
        prepare(1, "2.0.0", wider).new_permissions,
        [
            network("b.example"),
            PluginPermission::InsecureNetwork("a.example".to_owned()),
            PluginPermission::Pipe("pipe-*".to_owned()),
            PluginPermission::Credential("account".to_owned()),
            PluginPermission::Credential("own".to_owned()),
            PluginPermission::Login("https://login.example".to_owned()),
            PluginPermission::KeyServer("https://keys.example/".to_owned()),
        ]
    );

    let mut changes = manager.subscribe();
    let held = prepare(1, "2.0.0", wider);
    assert!(!manager.install_unattended(held).await.unwrap());
    assert!(changes.try_recv().is_ok());
    assert_eq!(archives(&directories), ["fixture-1.0.0.asar"]);
    assert_eq!(
        package(&manager, id).await.unwrap().loaded,
        Some("1.0.0".parse().unwrap())
    );

    let unchanged = prepare(1, "2.0.0", first);
    assert!(manager.install_unattended(unchanged).await.unwrap());
    assert_eq!(archives(&directories), ["fixture-2.0.0.asar"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_call_to_an_updated_plugin_runs_the_new_version() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let runtime = PluginRuntime::new(
        PluginRegistry::new(),
        directories,
        PluginRuntimeOptions::default(),
    );
    let handle = runtime.handle();
    let manager = handle.packages();
    let id = "@author/fixture";
    let listing = listing(id, &["1.0.0", "2.0.0"]);

    for (release, version, name) in [(0, "1.0.0", "first"), (1, "2.0.0", "second")] {
        let main = format!("export function {name}() {{ return \"{version}\"; }}");
        let file = signed_with(&author, id, version, "", &main);
        install(&manager, &listing, release, file).await.unwrap();
        assert_eq!(
            handle
                .exports(id)
                .await
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [name]
        );
        assert_eq!(
            handle
                .invoke(id, &[name.to_owned()], Vec::new())
                .await
                .unwrap(),
            version
        );
    }

    manager.remove(id).await.unwrap();
    assert!(handle.exports(id).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_service_is_replaced_by_its_update_without_losing_events() {
    let author = keypair();
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("author/plugins", &author, "scopes = [\"author\"]")]).path(),
    );
    let runtime = PluginRuntime::new(
        PluginRegistry::new(),
        directories,
        PluginRuntimeOptions::default(),
    );
    let handle = runtime.handle();
    let manager = handle.packages();
    let id = "@author/service";
    let listing = listing(id, &["1.0.0", "2.0.0"]);
    let service = "[service]\nevents = [\"launch.ready\"]\n";

    for (release, version) in ["1.0.0", "2.0.0"].into_iter().enumerate() {
        let main = format!(
            r#"
            import {{ pluginStorage }} from "polymer:plugin";
            export const received = () => JSON.parse(pluginStorage.getItem("received") ?? "[]");
            export function onEvent(event) {{
                pluginStorage.setItem("received", JSON.stringify([...received(), `{version}:${{event.launch}}`]));
            }}
            "#
        );
        let file = signed_with(&author, id, version, service, &main);
        install(&manager, &listing, release, file).await.unwrap();
        for launch in 0..3 {
            handle.publish_service_event(ServiceEvent {
                name: ServiceEventName::from_launch("ready").unwrap(),
                launch,
                launchable: None,
                at: 0,
                detail: serde_json::Value::Null,
            });
        }
        let expected = serde_json::json!([0, 1, 2].map(|launch| format!("{version}:{launch}")));
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while handle
                .invoke(id, &["received".to_owned()], Vec::new())
                .await
                .unwrap()
                != expected
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn turning_off_automatic_updates_lasts_across_restarts() {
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
    let listing = listing(id, &["1.0.0"]);
    install(&manager, &listing, 0, signed(&author, id, "1.0.0"))
        .await
        .unwrap();
    assert!(package(&manager, id).await.unwrap().auto_update);

    manager.set_auto_update(id, false).await.unwrap();
    let restarted = PackageManager::new(&directories, registry);
    assert!(!package(&restarted, id).await.unwrap().auto_update);
    restarted.set_auto_update(id, true).await.unwrap();
    assert!(package(&manager, id).await.unwrap().auto_update);
}

#[tokio::test(flavor = "current_thread")]
async fn a_rejected_release_leaves_the_installed_version_in_place() {
    let (official, stranger) = (keypair(), keypair());
    let storage = tempfile::tempdir().unwrap();
    let directories = Directories::rooted(storage.path(), storage.path());
    adopt(
        &directories,
        checkout(&[("polymer/plugins", &official, "official = true")]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    let listing = listing("fixture", &["1.0.0", "2.0.0"]);
    install(&manager, &listing, 0, signed(&official, "fixture", "1.0.0"))
        .await
        .unwrap();

    for file in [
        signed(&stranger, "fixture", "2.0.0"),
        signed(&official, "fixture", "3.0.0"),
        signed(&official, "other", "2.0.0"),
        b"<html>not found</html>".to_vec(),
    ] {
        assert!(install(&manager, &listing, 1, file).await.is_err());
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
    install(
        &PackageManager::new(&directories, PluginRegistry::new()),
        &listing,
        0,
        signed(&revoked, "fixture", "1.0.0"),
    )
    .await
    .unwrap();

    adopt(
        &directories,
        checkout(&[("polymer/plugins", &current, claim)]).path(),
    );
    let manager = PackageManager::new(&directories, PluginRegistry::new());
    assert!(package(&manager, "fixture").await.is_none());
    install(&manager, &listing, 0, signed(&current, "fixture", "1.0.0"))
        .await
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

    assert!(Index::adopt(&directories.plugin_index(), &[]).is_err());
    assert!(
        !Index::read(&directories.plugin_index())
            .unwrap()
            .entries
            .is_empty()
    );
}
