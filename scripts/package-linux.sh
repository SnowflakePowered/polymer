#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

pkgid=$(cargo pkgid -p polymer-gui)
version=${1:-${pkgid##*[#@]}}
hooks=(
    polymer-hook-bluez
    polymer-hook-opengl32
    polymer-hook-script
    polymer-hook-sdl2
    polymer-hook-sdl3
    polymer-hook-vulkan-layer
)

case $(uname -m) in
    x86_64) triple=x86_64-unknown-linux-gnu directory=x86_64 arch=amd64 ;;
    aarch64) triple=aarch64-unknown-linux-gnu directory=arm64 arch=arm64 ;;
    *) echo "unsupported architecture $(uname -m)" >&2; exit 1 ;;
esac

cargo build --release -p polymer-gui -p polymer-watcher --features polymer-gui/static-sdl3
cargo zigbuild --release --target "$triple.2.17" "${hooks[@]/#/--package=}"

output=target/linux-package
stage=$output/stage
rm -rf "$output"
mkdir -p "$stage/$directory"
cp target/release/polymer-gui target/release/polymer-watcher "$stage/"
for hook in "${hooks[@]}"; do
    cp "target/$triple/release/lib${hook//-/_}.so" "$stage/$directory/"
done

for packager in deb rpm; do
    POLYMER_VERSION=$version NFPM_ARCH=$arch nfpm package -f packaging/linux/nfpm.yaml -p "$packager" -t "$output/"
done
