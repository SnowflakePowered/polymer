# Mod store publication and collection

[ModStore.tla](ModStore.tla) checks one content hash with a publisher, a competing deduplicating import, a reader, and a collector. Two decoded images share a filename and patch chain. Their cache slots depend on the decoded input. The reference configuration explored 760 distinct states with TLC.

## What changed in the plan

A collector can scan an unreferenced sealed tree, lose the race to a deduplicating importer that commits a reference, and then remove the tree. The `StaleScan` configuration reproduces this even when readers acquire leases correctly.

Serialize the final eligibility check and marker withdrawal with publication, deduplication and lease acquisition for the hash. Hold that exclusion through the move to trash. The model allows a crash between withdrawal and the move. Recovery clears unmarked data before admitting new operations. A sealed object left by a crash before catalog commit remains available for deduplication or collection.

A reader acquires its lease with the catalog lookup. Splitting the steps permits removal and collection before the lease exists. An implementation that reads optimistically must revalidate when acquiring the lease.

## Reproduce

Run from the repository root. The first command must pass. The second must produce a counterexample.

```powershell
$spec = 'crates/runtime/polymer-library/tla/MCModStore.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCModStoreStaleScan.cfg
```

| Configuration suffix | Expected violation |
| --- | --- |
| StaleScan, IgnoreLease, LateLease, Unsealed, Evict, VolatilePin | `NoLiveObjectDeleted` |
| MarkerFirst | `NoTornPack` |
| Overwrite | `SealedImmutable` |
| Filename | `DistinctInputsNeverAlias` |
| NoRecovery | `StagingEventuallyCleared` |

## Bounds

The marker represents a committed manifest. Data values distinguish absence, published content and an illegal overwrite. The model abstracts a patch file's atomic publication and a cache build into completed objects. A reader stands for a launch or scrape. The model assumes atomic individual filesystem operations and catalog commits. It does not cover disk flush ordering, resumable import jobs or multiple locks. Crash drops volatile leases. One pending SD job retains a durable pin across restart. Losing that pin allows explicit removal of a required input before the job finishes. Weak fairness of publication, sealing, commit, retirement and recovery ensures that staging clears, including by abandoning an interrupted import. This does not guarantee that an import succeeds.

## Recovery across hashes

[PackRecovery.tla](PackRecovery.tla) checks the gap between publishing a tree and committing the catalog row. Two hashes can have independent resumable jobs. A crash drops process-local leases. Recovery retains unmarked data belonging to a durable job until it can be verified and sealed. The reference configuration explored 74 distinct states. The Drop configuration violated Resumable by deleting an unfinished publication. Shared violated Independent by clearing another job’s pin on commit. This complements the single-hash publication and collection races in ModStore.
