#![cfg(target_os = "linux")]

use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::{Guest, GuestLaunchRequest, Hooks, NormalizedVolume, ProcessExit};
use polymer_platform_linux::GuestPlatform;
use polymer_protocol::{RenderConfiguration, SurfaceRequest};
use polymer_vfs::{
    FilesystemHost, FilesystemPlan, HostFileFactory, MountedFilesystem, Permissions, Resource,
    ResourceOrigin,
};
use polymer_vfs_fuse::FuseFilesystemHost;
use std::{
    ffi::OsString,
    os::unix::net::UnixStream,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const PROBE: &str = r#"pwd > "$OUT/directory"
printf '%s' "$POLYMER_LAUNCH_TEST" > "$OUT/environment"
printf '%s' "$DISPLAY" > "$OUT/display"
setsid sleep 300 < /dev/null > /dev/null 2>&1 &
echo $! > "$OUT/escaped""#;
const CRASH_REPORT: &str = "POLYMER_LINUX_CRASH_REPORT";
/// The VFS leases each host file to one mount at a time, and every test
/// mounts `/bin/sh`.
static SHELL: Mutex<()> = Mutex::new(());

/// Runs `script` through a FUSE mount of `/bin/sh`, with `OUT` naming `out`.
fn launch(out: &Path, isolate: bool, script: &str) -> (MountedFilesystem, Box<dyn Guest>) {
    let host = FuseFilesystemHost;
    assert!(host.supported(), "/dev/fuse is unavailable");
    let directory = out.join("working directory");
    std::fs::create_dir(&directory).unwrap();
    let mut plan = FilesystemPlan::default();
    plan.mount_file(
        "/sh".parse().unwrap(),
        Arc::new(Resource::new(
            Arc::new(HostFileFactory::new(
                std::fs::canonicalize("/bin/sh").unwrap(),
                false,
            )),
            "rx".parse::<Permissions>().unwrap(),
            ResourceOrigin::HostFile,
        )),
        "rx".parse().unwrap(),
    );
    let filesystem = host
        .mount(host.allocate_endpoint(), Arc::new(plan.seal().unwrap()))
        .unwrap();
    let session = format!(
        "polymer-launch-test-{}-{isolate}",
        out.file_name().unwrap().to_string_lossy()
    );
    let request = GuestLaunchRequest {
        session: session.clone(),
        executable: "/sh".parse().unwrap(),
        arguments: vec!["-c".into(), script.into()],
        environment: vec![
            (
                OsString::from("POLYMER_LAUNCH_TEST"),
                OsString::from("value=with spaces"),
            ),
            (OsString::from("OUT"), out.into()),
        ],
        working_directory: Some(directory),
        artifact_root: out.to_owned(),
        hooks: Hooks {
            graphics: Vec::new(),
            input: Vec::new(),
            scripts: Vec::new(),
        },
        isolate,
        render_configuration: RenderConfiguration {
            surfaces: vec![SurfaceRequest {
                index: 0,
                pattern: None,
                rotation: 0,
            }],
        },
    };
    let guest = GuestPlatform::launch(
        &request,
        &filesystem,
        InputIpcListener::bind(&session).unwrap(),
    )
    .unwrap();
    (filesystem, guest)
}

/// Launches the probe and waits for the shell itself to exit.
fn probe(out: &Path, isolate: bool) -> (MountedFilesystem, Box<dyn Guest>) {
    let (filesystem, guest) = launch(out, isolate, PROBE);
    let exit = guest
        .subscribe_exit()
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!(exit, ProcessExit::Exited { code: 0 });
    (filesystem, guest)
}

fn read(out: &Path, name: &str) -> String {
    std::fs::read_to_string(out.join(name)).unwrap()
}

fn running(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
        .is_ok_and(|stat| !stat.rsplit_once(')').unwrap().1.starts_with(" Z"))
}

#[test]
fn launch_applies_environment_and_terminates_escaped_descendants_on_both_displays() {
    let _shell = SHELL.lock().unwrap_or_else(|poison| poison.into_inner());
    for isolate in [false, true] {
        let out = tempfile::tempdir().unwrap();
        let (_filesystem, mut guest) = probe(out.path(), isolate);
        let directory = out.path().join("working directory");
        assert_eq!(
            read(out.path(), "directory").trim(),
            directory.to_str().unwrap()
        );
        assert_eq!(read(out.path(), "environment"), "value=with spaces");
        let display = read(out.path(), "display");
        assert_eq!(
            display != std::env::var("DISPLAY").unwrap_or_default(),
            isolate,
            "unexpected DISPLAY {display:?}"
        );
        let escaped = read(out.path(), "escaped");
        assert!(running(&escaped));
        guest.terminate_tree_and_wait().unwrap();
        assert!(!running(&escaped));
    }
}

#[test]
fn guests_and_their_display_die_with_polymer() {
    if let Some(out) = std::env::var_os(CRASH_REPORT) {
        let _launched = probe(Path::new(&out), true);
        std::process::abort();
    }
    let _shell = SHELL.lock().unwrap_or_else(|poison| poison.into_inner());
    let out = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "guests_and_their_display_die_with_polymer"])
        .env(CRASH_REPORT, out.path())
        .status()
        .unwrap();
    assert!(!status.success());
    let escaped = read(out.path(), "escaped");
    let display = read(out.path(), "display");
    let socket = format!("/tmp/.X11-unix/X{}", &display[1..]);
    let serving = || UnixStream::connect(&socket).is_ok();
    let deadline = Instant::now() + Duration::from_secs(5);
    while (running(&escaped) || serving()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_file(&socket);
    assert!(!running(&escaped), "the guest outlived Polymer");
    assert!(!serving(), "Xvfb outlived Polymer");
}

/// The volume and mute PipeWire reports for every output stream of `pid`.
fn stream_props(pid: u32) -> Vec<(f64, bool)> {
    let dump = Command::new("pw-dump").output().unwrap().stdout;
    let objects: Vec<serde_json::Value> = serde_json::from_slice(&dump).unwrap();
    let client = objects.iter().find_map(|object| {
        let props = &object["info"]["props"];
        (props["pipewire.sec.pid"] == pid).then(|| object["id"].clone())
    });
    objects
        .iter()
        .filter(|object| {
            let props = &object["info"]["props"];
            props["media.class"] == "Stream/Output/Audio"
                && Some(&props["client.id"]) == client.as_ref()
        })
        .filter_map(|object| {
            let props = object["info"]["params"]["Props"].get(0)?;
            Some((props["volume"].as_f64()?, props["mute"].as_bool()?))
        })
        .collect()
}

#[test]
fn volume_and_mute_reach_the_guest_streams() {
    let _shell = SHELL.lock().unwrap_or_else(|poison| poison.into_inner());
    let out = tempfile::tempdir().unwrap();
    let (_filesystem, mut guest) = launch(
        out.path(),
        false,
        "exec pw-cat --playback --raw --format s16 --rate 48000 --channels 2 /dev/zero",
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while guest.audio_state().unwrap().active_sessions == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(guest.audio_state().unwrap().active_sessions, 1);
    guest
        .set_volume(NormalizedVolume::new(0.5).unwrap())
        .unwrap();
    guest.set_muted(true).unwrap();
    let pid = guest.id().0;
    let deadline = Instant::now() + Duration::from_secs(5);
    while stream_props(pid) != [(0.125, true)] && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(stream_props(pid), [(0.125, true)]);
    guest.terminate_tree_and_wait().unwrap();
}

#[test]
fn termination_follows_the_guest_into_a_scope_it_moves_to() {
    let _shell = SHELL.lock().unwrap_or_else(|poison| poison.into_inner());
    let out = tempfile::tempdir().unwrap();
    let (_filesystem, mut guest) = launch(
        out.path(),
        false,
        r#"exec systemd-run --user --scope --quiet --collect --unit="polymer-moved-$$" -- sh -c 'setsid sleep 300 < /dev/null > /dev/null 2>&1 & echo $! > "$OUT/escaped"; exec sleep 300'"#,
    );
    let escaped = out.path().join("escaped");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !escaped.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let escaped = read(out.path(), "escaped");
    assert!(running(&escaped));
    guest.terminate_tree_and_wait().unwrap();
    assert!(!running(&escaped));
}
