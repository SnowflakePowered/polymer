#![cfg(target_os = "linux")]

use backhand::{FilesystemCompressor, FilesystemWriter, NodeHeader, compression::Compressor};
use polymer_vfs::{
    AppImageVolumeFactory, FilesystemPlan, OpenOptions, Permissions, PreparedFilesystem, Resource,
    ResourceOrigin, VfsPathBuf, Volume,
};
use std::{os::unix::fs::FileExt, path::Path, str::FromStr, sync::Arc};

const RUNTIME_LEN: u64 = 64;

fn appimage(path: &Path, emulator: &[u8]) {
    let header = NodeHeader::new(0o755, 0, 0, 0);
    let mut writer = FilesystemWriter::default();
    writer.set_compressor(FilesystemCompressor::new(Compressor::Gzip, None).unwrap());
    writer.push_dir_all("usr/bin", header).unwrap();
    writer.push_dir_all("usr/lib", header).unwrap();
    writer
        .push_file(emulator, "usr/bin/emulator", header)
        .unwrap();
    writer
        .push_file(&b"foo"[..], "usr/lib/libfoo.so.1.2", header)
        .unwrap();
    for (link, path) in [
        ("libfoo.so.1.2", "usr/lib/libfoo.so.1"),
        ("usr/bin/emulator", "AppRun"),
        ("usr/lib", "lib"),
        ("AppRun", "chain"),
        ("..", "usr/lib/up"),
        ("../outside", "escape"),
        ("/usr/bin/env", "host"),
    ] {
        writer.push_symlink(link, path, header).unwrap();
    }
    let mut file = std::fs::File::create(path).unwrap();
    writer.write_with_offset(&mut file, RUNTIME_LEN).unwrap();
    let mut runtime = [0_u8; RUNTIME_LEN as usize];
    runtime[..5].copy_from_slice(b"\x7fELF\x02");
    runtime[8..11].copy_from_slice(b"AI\x02");
    runtime[40..48].copy_from_slice(&RUNTIME_LEN.to_le_bytes());
    file.write_all_at(&runtime, 0).unwrap();
}

fn mount(path: &Path) -> PreparedFilesystem {
    let permissions = Permissions::from_str("rx").unwrap();
    let resource: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(AppImageVolumeFactory::new(path.to_owned())),
        permissions,
        ResourceOrigin::Scratch,
    ));
    let mut plan = FilesystemPlan::default();
    plan.mount_tree(VfsPathBuf::new("/App").unwrap(), resource, permissions);
    let filesystem = plan.seal().unwrap();
    filesystem.materialize().unwrap();
    filesystem
}

fn read(filesystem: &PreparedFilesystem, path: &str, offset: u64, len: usize) -> Vec<u8> {
    let file = filesystem
        .open(&VfsPathBuf::new(path).unwrap(), OpenOptions::read_only())
        .unwrap();
    let mut buffer = vec![0; len];
    let read = file.read(offset, &mut buffer).unwrap();
    buffer.truncate(read);
    buffer
}

#[test]
fn links_inside_the_image_resolve_to_their_targets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Emulator.AppImage");
    let emulator = (0..300_000_u32)
        .map(|index| index as u8)
        .collect::<Vec<_>>();
    appimage(&path, &emulator);
    let filesystem = mount(&path);

    for name in ["/App/usr/bin/emulator", "/App/AppRun", "/App/chain"] {
        assert_eq!(read(&filesystem, name, 0, emulator.len() + 1), emulator);
    }
    assert_eq!(
        read(&filesystem, "/App/AppRun", 131_000, 1_000),
        emulator[131_000..132_000]
    );
    assert_eq!(read(&filesystem, "/App/lib/libfoo.so.1", 0, 16), b"foo");
    for name in ["/App/usr/lib/up", "/App/escape", "/App/host"] {
        assert!(
            filesystem
                .metadata(&VfsPathBuf::new(name).unwrap())
                .is_err()
        );
    }
}
