#!/bin/sh
# Builds the Linux hook libraries against an old glibc so they load in Flatpak and AppImage guests.
set -eu
exec cargo zigbuild --target "$(uname -m)-unknown-linux-gnu.2.34" \
    -p polymer-hook-opengl32 -p polymer-hook-vulkan-layer \
    -p polymer-hook-sdl3 -p polymer-hook-script "$@"
