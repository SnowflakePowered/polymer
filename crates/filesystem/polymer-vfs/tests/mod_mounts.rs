use polymer_vfs::{
    FilesystemPlan, ManifestVolume, OpenOptions, OverlayFactory, Permissions, Resource,
    ResourceOrigin, VfsPathBuf, Volume,
};
use std::{fs, sync::Arc};

#[test]
fn read_only_pack_is_traversable_and_the_disc_overlay_keeps_unmodified_files() {
    let base = tempfile::tempdir().unwrap();
    let upper = Arc::new(tempfile::tempdir().unwrap());
    let lower = base.path().join("PS3_GAME/USRDIR");
    fs::create_dir_all(&lower).unwrap();
    for name in ["unchanged", "replace", "remove"] {
        fs::write(lower.join(name), b"base").unwrap()
    }
    fs::create_dir(lower.join("assets")).unwrap();
    fs::write(lower.join("assets/visible"), b"base").unwrap();
    fs::write(lower.join("assets/hidden"), b"base").unwrap();
    fs::create_dir(upper.path().join("USRDIR")).unwrap();
    fs::write(upper.path().join("USRDIR/replace"), b"mod").unwrap();
    let access = Permissions::READ | Permissions::EXECUTE;
    let mut plan = FilesystemPlan::default();
    let layer: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(ManifestVolume::new(upper.clone())),
        access,
        ResourceOrigin::Mod("pack".into()),
    ));
    plan.mount_tree(VfsPathBuf::new("/mods").unwrap(), layer, access);
    let overlay = OverlayFactory {
        base: base.path().to_owned(),
        upper,
        prefix: "PS3_GAME".into(),
        hidden: ["USRDIR/remove".into(), "USRDIR/assets/hidden".into()].into(),
    };
    let game: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(overlay),
        access,
        ResourceOrigin::Overlay,
    ));
    plan.mount_tree(VfsPathBuf::new("/Game").unwrap(), game, access);
    let mounted = plan.seal().unwrap();
    mounted.materialize().unwrap();
    for (path, expected) in [
        ("/mods/USRDIR/replace", "mod"),
        ("/Game/PS3_GAME/USRDIR/replace", "mod"),
        ("/Game/PS3_GAME/USRDIR/unchanged", "base"),
    ] {
        let path = VfsPathBuf::new(path).unwrap();
        let mut bytes = [0; 8];
        let n = mounted
            .open(&path, OpenOptions::read_only())
            .unwrap()
            .read(0, &mut bytes)
            .unwrap();
        assert_eq!(&bytes[..n], expected.as_bytes());
        assert!(
            mounted
                .open(
                    &path,
                    OpenOptions {
                        write: true,
                        ..OpenOptions::read_only()
                    }
                )
                .is_err()
        );
    }
    fs::rename(lower.join("unchanged"), lower.join("retired")).unwrap();
    fs::write(lower.join("unchanged"), b"new").unwrap();
    fs::remove_file(lower.join("retired")).unwrap();
    let mut content = [0; 3];
    mounted
        .open(
            &VfsPathBuf::new("/Game/PS3_GAME/USRDIR/unchanged").unwrap(),
            OpenOptions::read_only(),
        )
        .unwrap()
        .read(0, &mut content)
        .unwrap();
    assert_eq!(content, *b"new");
    let dir = VfsPathBuf::new("/Game/PS3_GAME/USRDIR").unwrap();
    assert_eq!(mounted.read_dir(&dir).unwrap().len(), 3);
    let assets = VfsPathBuf::new("/Game/PS3_GAME/USRDIR/assets").unwrap();
    let entries = mounted.read_dir(&assets).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name.to_string_lossy(), "visible");
    assert!(
        mounted
            .metadata(&VfsPathBuf::new("/Game/PS3_GAME/USRDIR/assets/hidden").unwrap())
            .is_err()
    );
    assert!(
        mounted
            .metadata(&VfsPathBuf::new("/Game/PS3_GAME/USRDIR/remove").unwrap())
            .is_err()
    );
    assert_eq!(fs::read(lower.join("replace")).unwrap(), b"base");
}

#[test]
fn softpatch_merges_with_manifest_siblings_and_hides_patch_input() {
    use polymer_patch::{Format, PatchOverlay};
    use std::io::Cursor;

    for existing in [true, false] {
        let tree = Arc::new(tempfile::tempdir().unwrap());
        let ips = b"PATCH\0\0\x02\0\x04textEOF";
        fs::write(tree.path().join("code.ips"), ips).unwrap();
        if existing {
            fs::create_dir(tree.path().join("exefs")).unwrap();
            fs::write(tree.path().join("exefs/icon.bin"), b"icon").unwrap();
        }
        let overlay =
            PatchOverlay::from_reader(Cursor::new(*b"01234567"), vec![Format::parse(ips).unwrap()])
                .unwrap();
        let volume =
            ManifestVolume::patched(tree.clone(), "code.ips", "exefs/code.bin", overlay).unwrap();
        let access = Permissions::READ | Permissions::EXECUTE;
        let resource: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
            Arc::new(volume),
            access,
            ResourceOrigin::Mod("patched".into()),
        ));
        let mut plan = FilesystemPlan::default();
        plan.mount_tree(VfsPathBuf::new("/mods").unwrap(), resource, access);
        let mounted = plan.seal().unwrap();
        mounted.materialize().unwrap();
        assert_eq!(
            mounted
                .read_dir(&VfsPathBuf::new("/mods").unwrap())
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            mounted
                .read_dir(&VfsPathBuf::new("/mods/exefs").unwrap())
                .unwrap()
                .len(),
            1 + usize::from(existing)
        );
        assert!(
            mounted
                .metadata(&VfsPathBuf::new("/mods/code.ips").unwrap())
                .is_err()
        );
        let path = VfsPathBuf::new("/mods/exefs/code.bin").unwrap();
        let file = mounted.open(&path, OpenOptions::read_only()).unwrap();
        let mut bytes = [0; 5];
        assert_eq!(file.read(4, &mut bytes).unwrap(), 4);
        assert_eq!(&bytes[..4], b"xt67");
        assert_eq!(file.read(1, &mut bytes).unwrap(), 5);
        assert_eq!(&bytes, b"1text");
        assert_eq!(fs::read(tree.path().join("code.ips")).unwrap(), ips);
        assert!(!tree.path().join("exefs/code.bin").exists());
    }
}
