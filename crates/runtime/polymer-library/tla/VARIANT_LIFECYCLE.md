# Variant lifecycle and save identity

[VariantLifecycle.tla](VariantLifecycle.tla) checks a two-disc game with three chains spanning two lineages. They represent different pack versions or options. TLC explored 22,032 distinct states in the reference configuration.

## What changed in the plan

The `ChainOnly` counterexample takes two operations. Create the first chain, then create the second. Their chain hashes differ, so both satisfy the original catalog constraint. Both open the same device volume because the save key excludes versions and options.

Enforce one live root per save key. Keep the per-disc chain constraint for duplicate imports. Update an existing root and its children in place in a single transaction when accepting an update. Reuse its save key. A recreated root opens the same keyed volume even after the original catalog rows disappear.

The model separates first opening a volume from writing it. Restart can happen between them. Even an empty unreferenced volume survives cleanup. The default selection includes an unkeyed volume whose ID sorts after the keyed one.

## Reproduce

Run from the repository root. The first command must pass. The second must produce a counterexample.

```powershell
$spec = 'crates/runtime/polymer-library/tla/MCVariantLifecycle.tla'
./scripts/tlc.ps1 -Spec $spec
./scripts/tlc.ps1 -Spec $spec -Config MCVariantLifecycleChainOnly.cfg
```

| Configuration suffix | Expected violation |
| --- | --- |
| Cascade | `ModsNeverDeletedImplicitly` |
| LoseState | `MovedStateSurvives` |
| ChainOnly | `OneRootPerSaveKey` |
| DeleteFirst, Partial | `NoOrphanVariant` |
| Implicit | `VariantsOnlyDeletedDeliberately` |
| NewId | `VariantIdentitySurvivesReidentification` |
| Oldest | `DefaultNeverKeyed` |
| Stale | `SelectedLaunchableBelongsToBase` |
| Sweep | `SaveVolumesNeverDeletedImplicitly` |
| VersionKey | `UpdateKeepsSaves` |

## Bounds

Catalog transactions are atomic. Deliberate removals and implicit cleanup represent their respective families of callers. Two base IDs model re-identification with a stable save identity. A launchable can move independently of the base. One device represents keyed storage. The model assumes stable lineage derivation and excludes explicit user deletion of volumes. It does not verify SQL execution, digest changes after deletion and re-import, simultaneous unrelated lineages or SD card contents. A mod may be a binding and a defining step. Binding and toggle sets must survive replacement and re-identification. The model abstracts the values of individual options. Those require separate checks.

The staged creation can abort before publication. Implicit removal can leave a live base with no selected file. The LostRecord and PartialCreate configurations violate MovedStateSurvives and NoOrphanVariant respectively. The reference run passed and all 13 negative configurations failed.
