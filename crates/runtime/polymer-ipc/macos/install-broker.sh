#!/bin/sh
set -eu

# Development registration; a packaged app must ship/register this helper too.
script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
workspace_dir=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
cargo build --manifest-path "$workspace_dir/Cargo.toml" -p polymer-ipc --bin polymer-ipc-broker
broker_path="$workspace_dir/target/debug/polymer-ipc-broker"
agent_path="$HOME/Library/LaunchAgents/gg.polymer.ipc.plist"
mkdir -p "$(dirname -- "$agent_path")"
python3 - "$broker_path" "$agent_path" <<'PY'
import pathlib
import plistlib
import sys

binary, agent = map(pathlib.Path, sys.argv[1:])
agent.write_bytes(plistlib.dumps({
    "Label": "gg.polymer.ipc",
    "ProgramArguments": [str(binary)],
    "MachServices": {"gg.polymer.ipc": True},
    "ProcessType": "Interactive",
}))
PY
stamp="$workspace_dir/target/macos/broker.stamp"
current=$(cat "$broker_path" "$agent_path" | shasum -a 256)
if launchctl print "gui/$(id -u)/gg.polymer.ipc" >/dev/null 2>&1 && [ "$(cat "$stamp" 2>/dev/null)" = "$current" ]; then
    exit 0
fi
launchctl bootout "gui/$(id -u)/gg.polymer.ipc" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$agent_path"
mkdir -p "$(dirname -- "$stamp")"
printf '%s\n' "$current" > "$stamp"
printf '%s\n' "Registered gg.polymer.ipc from $broker_path"
