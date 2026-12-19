#![cfg(target_os = "linux")]
use std::{path::PathBuf, process::Command};

#[test]
#[ignore = "requires the built script hook and a C++ compiler"]
fn scripts_detour_exports_and_patch_vtables() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let hook = root
        .join("../../../target/debug/libpolymer_hook_script.so")
        .canonicalize()
        .unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let guest = temporary.path().join("guest");
    assert!(
        Command::new("c++")
            .args(["-O0", "-rdynamic"])
            .arg(root.join("tests/guest.cpp"))
            .arg("-o")
            .arg(&guest)
            .status()
            .unwrap()
            .success()
    );
    let scripts = temporary.path().join("scripts");
    std::fs::create_dir(&scripts).unwrap();
    std::fs::copy(root.join("tests/script.js"), scripts.join("00.js")).unwrap();
    let output = Command::new(guest)
        .env("LD_PRELOAD", hook)
        .env("POLYMER_HOOK_SCRIPTS", scripts)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "hooked\n");
    assert!(output.status.success());
}
