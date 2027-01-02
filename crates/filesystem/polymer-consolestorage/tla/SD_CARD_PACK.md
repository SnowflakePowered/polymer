# SD card layers and save history

[SdCardPack.tla](SdCardPack.tla) models two paths across a mount, guest writes, interrupted replay and a subsequent change of packs. Each path can come from a lower layer, a saved replacement, or a persistent deletion. The next mount can keep, replace or remove the lower file.

The model checks that a recovered mount presents the guest’s final files, that unchanged lower files follow the next pack, that edits and deletions survive rebinding, and that replay finishes before another mount. A crash can reset replay once. The model assumes atomic file operations and fair recovery. It does not model FAT parsing or write ordering within a file.

TLC explored 42,912 distinct states with the reference configuration. Three injected faults produced counterexamples.

| Configuration | Fault |
|---|---|
| MCSdCardPackReplay.cfg | Copy the complete view into the profile |
| MCSdCardPackDeleteEdit.cfg | Discard deletion markers |
| MCSdCardPackRecoverMount.cfg | Mount during recovery |

Run the reference model with `./scripts/tlc.ps1 -Spec crates/filesystem/polymer-consolestorage/tla/MCSdCardPack.tla`. Add `-Config` and a filename above to reproduce a counterexample. The [writeback model](SD_CARD_WRITEBACK.md) covers raw block recovery. The [session model](SD_CARD_SESSION.md) covers concurrent launches, profile isolation and handle lifetime.
