# SD card session lifecycle

[SdCardSession.tla](SdCardSession.tla) checks two launches that can overlap. The first uses a named variant profile. The second can select the same card, change the profile, change the variant, or change both. Card identity abstracts the resolved volume UUID. Each launch can write a distinct file, so one launch cannot legitimately overwrite the other’s edit.

## Correspondence with the implementation

| Model | Rust behavior |
|---|---|
| Acquire, Inspect | [CardSession::prepare](../src/savegame/sdcard/session.rs) takes the volume lease and recovers pending work before composing the tree. A competing launch can retry after the lease is released. |
| Publish, Open | The prepared image and snapshot move to the dirty directory before the raw image opens. Launch failure can occur on either side of publication. |
| Write, Close, SyncAndDetach | [MemoryCardSession for CardSession](../src/savegame/sdcard/storage.rs) serializes file operations and finalization. Writes may win the lock before sync. Successful sync closes the shared slot even on launch failure. |
| Apply, Retire | Recovery applies edits before retiring the journal. Failure between these steps can repeat the same edit. |
| Retry, Crash | A transient failure retains ownership for retry. A crash releases the lease and loses process handles. Either contender can replay the pending journal on its next acquisition. |
| ReuseSession | A retained file handle shares the image slot with its original session. A closed slot must never accept another image. |

TLC checked 5,763 distinct states with no invariant violation or liveness failure. All nine alternate configurations produced counterexamples. The reuse trace reproduced a Rust bug in [the SD integration test](../tests/sdcard.rs). Clearing the image to the initial state allowed a later view to reactivate previously closed handles. A terminal closed state keeps those handles detached while allowing recovery to retry.

| Configuration suffix | Expected violation |
|---|---|
| NoLease | Exclusive |
| IgnoreProfile, IgnoreVariant | Isolated |
| SkipRecovery | ReplayFirst |
| KeepHandle, ReuseSession, SkipFailed, Abandon | HandleLifetime |
| DropWrite | Recoverable |

Run from the repository root. The second command intentionally produces a counterexample.

```powershell
$spec = "crates/filesystem/polymer-consolestorage/tla/MCSdCardSession.tla"
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCSdCardSessionReuseSession.cfg
```

## Bounds

The model permits one crash or transient retry across both launches. It assumes eventual progress, successful atomic directory renames, a replayable FAT image and durable acknowledged writes. A crash schedules a recovery attempt even if the user never relaunches the game in the modeled interval. The liveness result depends on that attempt. File contents, partial sector updates, permanent I/O failures, UUID derivation and UI selection are outside this model. See [pack replay](SD_CARD_PACK.md) for edits and deletion markers and [writeback](SD_CARD_WRITEBACK.md) for sector ordering.
