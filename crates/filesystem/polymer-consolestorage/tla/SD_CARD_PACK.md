# Persistent SD pack operations

[SdCardPack.tla](SdCardPack.tla) checks initial installation, binding, unbinding and updating. A card has four representative paths covering replacement, removal, addition and unrelated game data. Each starts missing, original or edited. Initial installation starts empty. File copies can occur in any order.

The operation excludes mounts before checkpointing. Git records the old checkout before the first edit. The worker commits the new card before catalog publication. Recovery uses the committed and published identities to choose between retrying a partial copy, publishing, completing or finishing rollback. A crash after publication must not make a second commit. A failed publication can restore the checkpoint through a compensating commit.

Each run has one operation, up to one crash at any pending boundary, atomic commits and weakly fair worker progress. The model abstracts history as a retained checkpoint and the identity of the latest commit. Dirty-cluster replay is covered in [SdCardWriteback](SD_CARD_WRITEBACK.md). Overlapping add-on provenance, disk failures and multi-volume transactions are outside the bound.

## TLC results

The reference configuration explored 9,116 distinct states.

| Configuration suffix | Expected violation |
| --- | --- |
| SkipCheckpoint | `GameEditsInHistory` |
| DeleteEdit | `UnbindKeepsGameEdits` |
| Mounted, RecoverMount | `PendingUpdatePreventsLaunch` |
| EarlyPublish | `PublishedVariantMatchesCommittedCard` |
| Replay | `PublishedOnce` |

Run from the repository root. The first command should pass and the second should report the indicated violation.

```powershell
$spec = 'crates/filesystem/polymer-consolestorage/tla/MCSdCardPack.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCSdCardPackReplay.cfg
```
