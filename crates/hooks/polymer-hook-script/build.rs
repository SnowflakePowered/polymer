fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rerun-if-changed=src/android/rumble.c");
        cc::Build::new()
            .file("src/android/rumble.c")
            .compile("rumble");
    }
}
