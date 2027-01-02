# SD session write-back and recovery

[SdCardWriteback.tla](SdCardWriteback.tla) checks two mounts, a possible layout change from an intervening pack update, and one crash. Directory, FAT link and two payload sectors arrive in any order. A pair of payload writes may also form one burst. A pass may run between independent writes, but must wait for an active burst to finish. The checkpoint race is checked separately in [CheckpointRace](CHECKPOINT_RACE.md).

The orphan trace writes data before its chain exists. Dropping the apparently unused cluster loses an acknowledged write. Keep it readable in the dirty store. On crash, decode against the original layout before checkout recovery. Preserve incomplete input in a recovery record even if the checkout cannot represent it. A complete final payload must reach history, including through replay. The next mount can legitimately start at the last committed checkpoint.

The model treats a directory without its FAT link as invalid. A complete version is identified by the session number. Partial payload contents are abstracted. An unrelated file represents all untouched paths. Passes are atomic, successful writes are durable, and weak fairness advances the finite session. This checks the protocol, not FAT parsing, crash atomicity of individual sector writes or detection of arbitrary game-level save boundaries.

## TLC results

The reference configuration explored 7,893 distinct states. Both Invalid and DropReplay violate `GuestViewConsistent` when recovery accepts an incomplete close or loses the replay journal.

| Configuration suffix | Expected violation |
| --- | --- |
| Invalid, NoQuiet | `GuestViewConsistent` |
| Orphan, Rewrite, CacheSweep | `NothingDestroyed` |
| Remap | `LayoutStableInSession` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/filesystem/polymer-consolestorage/tla/MCSdCardWriteback.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCSdCardWritebackOrphan.cfg
```
