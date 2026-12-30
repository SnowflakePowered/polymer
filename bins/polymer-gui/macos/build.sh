#!/bin/sh
set -eu

# Builds a signed development GUI bundle using explicit provisioning inputs.
# Usage: build.sh identity host-profile extension-profile [output-directory]
identity=${1:?Provide a signing identity hash}
host_profile=${2:?Provide the host provisioning profile}
extension_profile=${3:?Provide the extension provisioning profile}
script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
workspace_dir=$(CDPATH= cd -- "$script_dir/../../.." && pwd)
extension_dir="$workspace_dir/crates/filesystem/polymer-vfs-fskit/extension"
output_dir=${4:-"$workspace_dir/target/macos/gui"}
mkdir -p "$output_dir"
output_dir=$(CDPATH= cd -- "$output_dir" && pwd)
"$extension_dir/build.sh" "$output_dir"
cargo build --manifest-path "$workspace_dir/Cargo.toml" -p polymer-gui \
    -p polymer-hook-metal -p polymer-hook-appkit -p polymer-hook-sdl3 -p polymer-hook-script


python3 - "$extension_dir" "$output_dir" "$host_profile" "$extension_profile" "$workspace_dir" "$identity" <<'PY'
import hashlib
import json
import os
import pathlib
import plistlib
import shutil
import subprocess
import sys
import tempfile

source, output, host_profile, extension_profile, workspace = map(pathlib.Path, sys.argv[1:6])
identity = sys.argv[6]
app = output / "Polymer.app"
stamps_path = output / "stamps.json"
stamps = json.loads(stamps_path.read_text()) if stamps_path.exists() else {}
fresh = {}
profiles = []
for path, identifier, capability in [
    (host_profile, "gg.polymer", "mount"),
    (extension_profile, "gg.polymer.filesystem", "fsmodule"),
]:
    profile = plistlib.loads(subprocess.check_output(["security", "cms", "-D", "-i", str(path)]))
    team, = profile["TeamIdentifier"]
    entitlements = profile["Entitlements"]
    if (entitlements.get("com.apple.application-identifier") != f"{team}.{identifier}"
            or entitlements.get(f"com.apple.developer.fskit.{capability}") is not True):
        raise SystemExit(f"Profile does not authorize {identifier}'s FSKit entitlement")
    profiles.append((path, team, identifier))
if profiles[0][1] != profiles[1][1]:
    raise SystemExit("Host and extension profiles must use the same team")

entitlements = {}
for name, (profile, team, identifier) in zip(["Host", "Extension"], profiles):
    values = plistlib.loads((source / f"{name}.entitlements").read_bytes())
    values.update({"com.apple.application-identifier": f"{team}.{identifier}",
                   "com.apple.developer.team-identifier": team})
    if name == "Host":
        values.update({"com.apple.security.cs.allow-jit": True,
                       "com.apple.security.cs.allow-unsigned-executable-memory": True})
    entitlements[name] = plistlib.dumps(values)
    (output / f"{name}.entitlements").write_bytes(entitlements[name])


def changed(target, *inputs):
    digest = hashlib.sha256(identity.encode())
    for item in inputs:
        digest.update(item if isinstance(item, bytes) else item.read_bytes())
    key = str(target.relative_to(output))
    fresh[key] = digest.hexdigest()
    return not target.exists() or stamps.get(key) != fresh[key]


def sign(path, *arguments):
    subprocess.check_call(["codesign", "--force", "--sign", identity, "--options", "runtime", *arguments, str(path)])


def replace(target, prepare):
    with tempfile.TemporaryDirectory(dir=output, prefix=".staging-") as staging:
        staged = pathlib.Path(staging) / target.name
        prepare(staged)
        if target.is_dir():
            shutil.rmtree(target)
        os.replace(staged, target)


def prepare_library(library):
    def prepare(path):
        shutil.copy2(library, path)
        sign(path)
    return prepare


def prepare_executable(path):
    shutil.copy2(executable, path)
    subprocess.check_call(["install_name_tool", "-change", sdl, "@executable_path/../Frameworks/libSDL3.dylib", str(path)])


def prepare_extension(path):
    shutil.copytree(built, path)
    shutil.copy2(extension_profile, path / "Contents/embedded.provisionprofile")
    sign(path, "--entitlements", str(output / "Extension.entitlements"))


executable = workspace / "target/debug/polymer-gui"
macos = app / "Contents/MacOS"
frameworks = app / "Contents/Frameworks"
(app / "Contents/Extensions").mkdir(parents=True, exist_ok=True)
macos.mkdir(exist_ok=True)
frameworks.mkdir(exist_ok=True)
# Bundle SDL rather than relying on a Homebrew installation at launch.
loads = subprocess.check_output(["otool", "-L", str(executable)], text=True)
sdl, = [line.strip().split(" (")[0] for line in loads.splitlines() if "libSDL3" in line]
libraries = [(workspace / f"target/debug/libpolymer_hook_{name}.dylib", macos / f"libpolymer_hook_{name}.dylib")
             for name in ["metal", "appkit", "sdl3", "script"]]
libraries.append((pathlib.Path(sdl), frameworks / "libSDL3.dylib"))
for library, target in libraries:
    if changed(target, library):
        replace(target, prepare_library(library))
if changed(macos / "polymer-gui", executable, sdl.encode()):
    replace(macos / "polymer-gui", prepare_executable)
# Guest artifacts resolve beside the host executable. Share the bundled runtime.
if not (macos / "libSDL3.dylib").is_symlink():
    (macos / "libSDL3.dylib").symlink_to("../Frameworks/libSDL3.dylib")
built = output / "PolymerFilesystem.appex"
extension = app / "Contents/Extensions/PolymerFilesystem.appex"
if changed(extension, built / "Contents/MacOS/PolymerFilesystem", built / "Contents/Info.plist",
           extension_profile, entitlements["Extension"]):
    replace(extension, prepare_extension)
icon = workspace / "assets/icons/polymer.icns"
resources = app / "Contents/Resources"
resources.mkdir(exist_ok=True)
if changed(resources / "polymer.icns", icon):
    shutil.copy2(icon, resources / "polymer.icns")
info = plistlib.dumps({
    "CFBundleExecutable": "polymer-gui",
    "CFBundleIconFile": "polymer",
    "CFBundleIdentifier": "gg.polymer",
    "CFBundleName": "Polymer",
    "CFBundlePackageType": "APPL",
    "CFBundleVersion": "1",
    "CFBundleShortVersionString": "0.1.0",
    "LSMinimumSystemVersion": "27.0",
    "NSBluetoothAlwaysUsageDescription": "Polymer connects to game controllers.",
})
if changed(app / "Contents/Info.plist", info):
    (app / "Contents/Info.plist").write_bytes(info)
if changed(app / "Contents/embedded.provisionprofile", host_profile):
    shutil.copy2(host_profile, app / "Contents/embedded.provisionprofile")
if changed(app, json.dumps(fresh, sort_keys=True).encode(), entitlements["Host"]):
    sign(app, "--entitlements", str(output / "Host.entitlements"))
stamps_path.write_text(json.dumps(fresh, sort_keys=True))
PY
