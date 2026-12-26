#[deno_core::op2(fast)]
fn op_emulator_not_installed(#[string] _package: &str) {
    #[cfg(target_os = "android")]
    if let Err(error) = polymer_platform_android::InstalledPackage::notify_missing(_package) {
        tracing::warn!(%error, "could not notify Android of the missing emulator");
    }
}

deno_core::extension!(
    polymer_emulator,
    ops = [op_emulator_not_installed],
    esm_entry_point = "ext:polymer_emulator/00_emulator.js",
    esm = [dir "emulator/js", "00_emulator.js"],
);

pub(crate) fn extension() -> deno_core::Extension {
    polymer_emulator::init()
}
